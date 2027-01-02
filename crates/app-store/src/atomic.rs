use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::StoreError;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
const MAX_TMP_ATTEMPTS: usize = 16;
const MAX_BACKUP_SEQ: usize = 64;

/// Atomically writes `bytes` to `path` by writing to a unique sibling temp file,
/// syncing it to disk, and renaming it over the target path.
#[cfg(test)]
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    use std::io::Write as _;
    atomic_write_with(path, |writer| writer.write_all(bytes))
}

fn resolve_parent_dir(path: &Path) -> Option<&Path> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => Some(parent),
        Some(_) => Some(Path::new(".")),
        None => None,
    }
}

fn open_unique_temp_file(
    parent: &Path,
    file_name: &str,
    seq_counter: &AtomicU64,
) -> Result<(File, PathBuf), StoreError> {
    let mut created_dir = false;
    for _ in 0..MAX_TMP_ATTEMPTS {
        let seq = seq_counter.fetch_add(1, Ordering::Relaxed);
        let tmp_path = parent.join(format!(".{file_name}.tmp.{}.{seq}", std::process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
        {
            Ok(file) => return Ok((file, tmp_path)),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) if err.kind() == ErrorKind::NotFound && !created_dir => {
                fs::create_dir_all(parent).map_err(|source| StoreError::Io {
                    path: parent.display().to_string(),
                    source,
                })?;
                created_dir = true;
            }
            Err(source) => {
                return Err(StoreError::Io {
                    path: tmp_path.display().to_string(),
                    source,
                });
            }
        }
    }
    Err(StoreError::Io {
        path: parent.display().to_string(),
        source: std::io::Error::new(
            ErrorKind::AlreadyExists,
            "exhausted unique temp file candidates",
        ),
    })
}

/// Atomically writes content produced by `write_fn` to `path` via a unique sibling temp file.
pub(crate) fn atomic_write_with(
    path: &Path,
    write_fn: impl FnOnce(&mut BufWriter<File>) -> std::io::Result<()>,
) -> Result<(), StoreError> {
    let parent = resolve_parent_dir(path).ok_or_else(|| StoreError::Io {
        path: path.display().to_string(),
        source: std::io::Error::new(ErrorKind::InvalidInput, "path has no parent dir"),
    })?;

    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy())
        .unwrap_or_else(|| std::borrow::Cow::Borrowed("file"));
    let (file, tmp_path) = open_unique_temp_file(parent, &file_name, &TMP_SEQ)?;

    let map_tmp_err = |source| StoreError::Io {
        path: tmp_path.display().to_string(),
        source,
    };
    let write_res = (|| -> Result<(), StoreError> {
        let mut writer = BufWriter::new(file);
        write_fn(&mut writer).map_err(map_tmp_err)?;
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
            Err(source) if attempt < 2 && source.kind() == ErrorKind::PermissionDenied => {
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
pub(crate) struct TestDir(pub(crate) PathBuf);

#[cfg(test)]
impl TestDir {
    pub(crate) fn new(label: &str) -> Self {
        let dir = unique_temp_path(label);
        fs::create_dir_all(&dir).expect("create test temp dir");
        Self(dir)
    }

    pub(crate) fn reserved(label: &str) -> Self {
        Self(unique_temp_path(label))
    }
}

#[cfg(test)]
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
fn unique_temp_path(label: &str) -> PathBuf {
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock before UNIX_EPOCH")
        .as_nanos();
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("walldeck_{label}_{nanos}_{seq}"))
}

fn backup_candidate_path(parent: &Path, file_name: &OsStr, epoch: u64, seq: usize) -> PathBuf {
    let mut name = OsString::from(file_name);
    if seq == 0 {
        name.push(".bak");
    } else if seq == 1 {
        name.push(format!(".{epoch}.bak"));
    } else {
        name.push(format!(".{epoch}.{}.bak", seq - 1));
    }
    parent.join(name)
}

/// Moves a corrupted file aside as `<filename>.bak` (or `<filename>.<epoch>[.<seq>].bak`
/// if a backup already exists) without overwriting previous backups or losing non-UTF-8 names.
/// Returns `true` when the corrupted file was moved aside successfully.
///
/// Assumes single-writer access to the target directory (`hard_link` + `remove_file` and the
/// `ErrorKind::Unsupported` `rename` fallback are not cross-process atomic).
pub(crate) fn backup_corrupted_file_checked(path: &Path) -> bool {
    let Some(parent) = resolve_parent_dir(path) else {
        return false;
    };
    let file_name = path.file_name().unwrap_or_else(|| OsStr::new("file"));
    let epoch = app_domain::now_epoch_secs();

    for seq in 0..=MAX_BACKUP_SEQ {
        let backup = backup_candidate_path(parent, file_name, epoch, seq);
        match fs::hard_link(path, &backup) {
            Ok(()) => {
                if let Err(err) = fs::remove_file(path) {
                    let _ = fs::remove_file(&backup);
                    tracing::warn!(
                        path = %path.display(),
                        backup = %backup.display(),
                        error = %err,
                        "linked corrupted backup but failed to remove original file; removed orphan backup"
                    );
                    return false;
                }
                tracing::warn!(
                    path = %path.display(),
                    backup = %backup.display(),
                    "backed up corrupted file and reset to defaults"
                );
                return true;
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) if err.kind() == ErrorKind::Unsupported => {
                match fs::symlink_metadata(&backup) {
                    Ok(_) => continue,
                    Err(meta_err) if meta_err.kind() == ErrorKind::NotFound => {
                        return match fs::rename(path, &backup) {
                            Ok(()) => {
                                tracing::warn!(
                                    path = %path.display(),
                                    backup = %backup.display(),
                                    "backed up corrupted file and reset to defaults"
                                );
                                true
                            }
                            Err(ren_err) => {
                                tracing::warn!(
                                    path = %path.display(),
                                    backup = %backup.display(),
                                    error = %ren_err,
                                    "failed to back up corrupted file"
                                );
                                false
                            }
                        };
                    }
                    Err(meta_err) => {
                        tracing::warn!(
                            path = %path.display(),
                            backup = %backup.display(),
                            error = %meta_err,
                            "failed to inspect backup candidate path"
                        );
                        return false;
                    }
                }
            }
            Err(err) => {
                tracing::warn!(
                    path = %path.display(),
                    backup = %backup.display(),
                    error = %err,
                    "failed to back up corrupted file"
                );
                return false;
            }
        }
    }
    tracing::warn!(
        path = %path.display(),
        "exhausted backup candidate names for corrupted file"
    );
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> TestDir {
        TestDir::new(&format!("atomic_{label}"))
    }

    #[test]
    fn atomic_write_creates_and_overwrites_cleanly() {
        let dir = temp_dir("overwrite");
        let target = dir.0.join("config.toml");

        atomic_write(&target, b"first = 1\n").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "first = 1\n");

        atomic_write(&target, b"second = 2\n").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "second = 2\n");

        let leftovers: Vec<_> = fs::read_dir(&dir.0)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");
    }

    #[test]
    fn backup_corrupted_file_preserves_existing_bak() {
        let dir = temp_dir("bak_collision");
        let target = dir.0.join("config.toml");
        let first_bak = dir.0.join("config.toml.bak");
        fs::write(&first_bak, b"original-bak").unwrap();
        fs::write(&target, b"second-corrupt").unwrap();

        assert!(backup_corrupted_file_checked(&target));

        assert!(!target.exists());
        assert_eq!(fs::read_to_string(&first_bak).unwrap(), "original-bak");
        let extra_baks: Vec<_> = fs::read_dir(&dir.0)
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
            fs::read_to_string(dir.0.join(&extra_baks[0])).unwrap(),
            "second-corrupt"
        );
    }

    #[test]
    fn atomic_write_cleans_temp_file_on_rename_failure() {
        let dir = temp_dir("rename_fail");
        let target_dir = dir.0.join("is_a_dir");
        fs::create_dir_all(&target_dir).unwrap();

        assert!(atomic_write(&target_dir, b"data").is_err());

        let leftovers: Vec<_> = fs::read_dir(&dir.0)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");
        assert!(target_dir.is_dir());
    }

    #[test]
    fn resolve_parent_dir_handles_bare_filename() {
        assert_eq!(
            resolve_parent_dir(Path::new("config.toml")),
            Some(Path::new("."))
        );
        assert_eq!(
            resolve_parent_dir(Path::new("dir/config.toml")),
            Some(Path::new("dir"))
        );
    }

    #[test]
    fn open_unique_temp_file_skips_existing_candidate() {
        let dir = temp_dir("tmp_exists");
        let seq = AtomicU64::new(0);
        let collided = dir
            .0
            .join(format!(".cfg.toml.tmp.{}.0", std::process::id()));
        fs::write(&collided, b"occupied").unwrap();

        let (file, tmp_path) = open_unique_temp_file(&dir.0, "cfg.toml", &seq).unwrap();
        drop(file);
        assert_ne!(tmp_path, collided);
        assert_eq!(fs::read_to_string(&collided).unwrap(), "occupied");
        assert!(tmp_path.exists());
    }

    #[test]
    fn backup_corrupted_file_handles_same_second_collisions() {
        let dir = temp_dir("bak_same_sec");
        let target = dir.0.join("state.json");
        fs::write(&target, b"bad-1").unwrap();
        assert!(backup_corrupted_file_checked(&target));
        fs::write(&target, b"bad-2").unwrap();
        assert!(backup_corrupted_file_checked(&target));
        fs::write(&target, b"bad-3").unwrap();
        assert!(backup_corrupted_file_checked(&target));

        let mut contents: Vec<String> = fs::read_dir(&dir.0)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| fs::read_to_string(e.path()).unwrap())
            .collect();
        contents.sort();
        assert_eq!(contents, vec!["bad-1", "bad-2", "bad-3"]);
    }

    #[cfg(unix)]
    #[test]
    fn backup_corrupted_file_preserves_non_utf8_filename() {
        use std::os::unix::ffi::OsStrExt as _;

        let dir = temp_dir("bak_non_utf8");
        let raw_name = OsStr::from_bytes(b"bad-\xff.toml");
        let target = dir.0.join(raw_name);
        fs::write(&target, b"corrupt").unwrap();

        assert!(backup_corrupted_file_checked(&target));
        assert!(!target.exists());
        let expected = dir.0.join(OsStr::from_bytes(b"bad-\xff.toml.bak"));
        assert_eq!(fs::read_to_string(&expected).unwrap(), "corrupt");
    }
}
