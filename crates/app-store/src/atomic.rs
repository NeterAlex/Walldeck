use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::StoreError;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Atomically writes `bytes` to `path` by writing to a unique sibling temp file,
/// syncing it to disk, and renaming it over the target path.
#[cfg(test)]
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    atomic_write_with(path, |writer| writer.write_all(bytes))
}

/// Atomically writes content produced by `write_fn` to `path` via a unique sibling temp file.
pub(crate) fn atomic_write_with(
    path: &Path,
    write_fn: impl FnOnce(&mut BufWriter<File>) -> std::io::Result<()>,
) -> Result<(), StoreError> {
    let parent = path.parent().ok_or_else(|| StoreError::Io {
        path: path.display().to_string(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidInput, "path has no parent dir"),
    })?;

    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(".{file_name}.tmp.{}.{seq}", std::process::id());
    let tmp_path = parent.join(tmp_name);

    let map_tmp_err = |source| StoreError::Io {
        path: tmp_path.display().to_string(),
        source,
    };
    let write_res = (|| -> Result<(), StoreError> {
        let file = match File::create(&tmp_path) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir_all(parent).map_err(|source| StoreError::Io {
                    path: parent.display().to_string(),
                    source,
                })?;
                File::create(&tmp_path).map_err(map_tmp_err)?
            }
            Err(source) => return Err(map_tmp_err(source)),
        };
        let mut writer = BufWriter::new(file);
        write_fn(&mut writer).map_err(map_tmp_err)?;
        writer.flush().map_err(map_tmp_err)?;
        writer
            .into_inner()
            .map_err(|err| map_tmp_err(err.into_error()))?
            .sync_all()
            .map_err(map_tmp_err)?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    let mut attempt = 0u64;
    loop {
        match fs::rename(&tmp_path, path) {
            Ok(()) => return Ok(()),
            Err(source)
                if attempt < 2 && matches!(source.kind(), std::io::ErrorKind::PermissionDenied) =>
            {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(20 * attempt));
            }
            Err(source) => {
                let _ = fs::remove_file(&tmp_path);
                return Err(StoreError::Io {
                    path: path.display().to_string(),
                    source,
                });
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn unique_temp_path(label: &str) -> std::path::PathBuf {
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("walldeck_{label}_{nanos}_{seq}"))
}

/// Copies a corrupted file aside as `<filename>.bak` (or `<filename>.<epoch>.bak`
/// if a `.bak` already exists) so previous corrupted backups are never lost.
pub fn backup_corrupted_file(path: &Path) {
    let Some(parent) = path.parent() else {
        return;
    };
    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let default_backup = parent.join(format!("{file_name}.bak"));
    let backup = if default_backup.exists() {
        parent.join(format!("{file_name}.{}.bak", app_domain::now_epoch_secs()))
    } else {
        default_backup
    };
    if let Err(err) = fs::rename(path, &backup) {
        tracing::warn!(
            path = %path.display(),
            backup = %backup.display(),
            error = %err,
            "failed to back up corrupted file"
        );
    } else {
        tracing::warn!(
            path = %path.display(),
            backup = %backup.display(),
            "backed up corrupted file and reset to defaults"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let dir = unique_temp_path(&format!("atomic_{label}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn atomic_write_creates_and_overwrites_cleanly() {
        let dir = temp_dir("overwrite");
        let target = dir.join("config.toml");

        atomic_write(&target, b"first = 1\n").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "first = 1\n");

        atomic_write(&target, b"second = 2\n").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "second = 2\n");

        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn backup_corrupted_file_preserves_existing_bak() {
        let dir = temp_dir("bak_collision");
        let target = dir.join("config.toml");
        let first_bak = dir.join("config.toml.bak");
        fs::write(&first_bak, b"original-bak").unwrap();
        fs::write(&target, b"second-corrupt").unwrap();

        backup_corrupted_file(&target);

        assert!(!target.exists());
        assert_eq!(fs::read_to_string(&first_bak).unwrap(), "original-bak");
        let extra_baks: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| {
                n.starts_with("config.toml.") && n.ends_with(".bak") && n != "config.toml.bak"
            })
            .collect();
        assert_eq!(
            extra_baks.len(),
            1,
            "expected timestamped backup: {extra_baks:?}"
        );
        assert_eq!(
            fs::read_to_string(dir.join(&extra_baks[0])).unwrap(),
            "second-corrupt"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_write_cleans_temp_file_on_rename_failure() {
        let dir = temp_dir("rename_fail");
        let target_dir = dir.join("is_a_dir");
        fs::create_dir_all(&target_dir).unwrap();

        assert!(atomic_write(&target_dir, b"data").is_err());

        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");
        assert!(target_dir.is_dir());

        let _ = fs::remove_dir_all(&dir);
    }
}
