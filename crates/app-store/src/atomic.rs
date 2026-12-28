use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::StoreError;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Atomically writes `bytes` to `path` by writing to a unique sibling temp file,
/// syncing it to disk, and renaming it over the target path.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let parent = path.parent().ok_or_else(|| StoreError::Io {
        path: path.display().to_string(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidInput, "path has no parent dir"),
    })?;
    fs::create_dir_all(parent).map_err(|source| StoreError::Io {
        path: parent.display().to_string(),
        source,
    })?;

    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(".{file_name}.tmp.{}.{seq}", std::process::id());
    let tmp_path = parent.join(tmp_name);

    let write_res = (|| -> Result<(), StoreError> {
        let mut file = File::create(&tmp_path).map_err(|source| StoreError::Io {
            path: tmp_path.display().to_string(),
            source,
        })?;
        file.write_all(bytes).map_err(|source| StoreError::Io {
            path: tmp_path.display().to_string(),
            source,
        })?;
        file.flush().map_err(|source| StoreError::Io {
            path: tmp_path.display().to_string(),
            source,
        })?;
        file.sync_all().map_err(|source| StoreError::Io {
            path: tmp_path.display().to_string(),
            source,
        })?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(source) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(StoreError::Io {
            path: path.display().to_string(),
            source,
        });
    }

    Ok(())
}

/// Copies a corrupted file aside as `<filename>.bak` so the user can inspect it later.
pub fn backup_corrupted_file(path: &Path) {
    let Some(parent) = path.parent() else {
        return;
    };
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let backup = parent.join(format!("{file_name}.bak"));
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
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("walldeck_atomic_{label}_{nanos}"));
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
}
