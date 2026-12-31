use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tracing::Level;
use tracing_subscriber::fmt::MakeWriter;

use crate::StoreError;

pub const DEFAULT_MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
pub const DEFAULT_MAX_LOG_FILES: usize = 5;
const LOG_BASE_NAME: &str = "walldeck";

static LOGGER_INIT: Mutex<bool> = Mutex::new(false);

#[derive(Clone)]
pub struct SizeRotatingWriter {
    inner: Arc<Mutex<RotatingInner>>,
}

struct RotatingInner {
    dir: PathBuf,
    max_bytes: u64,
    max_files: usize,
    file: Option<File>,
    current_len: u64,
}

impl SizeRotatingWriter {
    pub fn new(dir: PathBuf, max_bytes: u64, max_files: usize) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        let active_path = log_file_path(&dir, 0);
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&active_path)?;
        let current_len = file.metadata()?.len();
        Ok(Self {
            inner: Arc::new(Mutex::new(RotatingInner {
                dir,
                max_bytes: max_bytes.max(1024),
                max_files: max_files.max(1),
                file: Some(file),
                current_len,
            })),
        })
    }
}

fn log_file_path(dir: &Path, index: usize) -> PathBuf {
    if index == 0 {
        dir.join(format!("{LOG_BASE_NAME}.log"))
    } else {
        dir.join(format!("{LOG_BASE_NAME}.{index}.log"))
    }
}

impl RotatingInner {
    fn rotate(&mut self) -> io::Result<()> {
        let active = log_file_path(&self.dir, 0);
        // Drop current handle before renaming on Windows; if anything fails before
        // we reopen, try to restore append access so logging never dies permanently.
        self.file.take();

        let oldest = log_file_path(&self.dir, self.max_files - 1);
        if oldest.exists()
            && let Err(err) = fs::remove_file(&oldest)
        {
            self.reopen_append(&active);
            return Err(err);
        }
        // Shift walldeck.(max_files-2).log -> walldeck.(max_files-1).log down to walldeck.log -> walldeck.1.log.
        if self.max_files > 1 {
            for idx in (0..self.max_files - 1).rev() {
                let src = log_file_path(&self.dir, idx);
                let dst = log_file_path(&self.dir, idx + 1);
                if src.exists()
                    && let Err(err) = fs::rename(&src, &dst)
                {
                    self.reopen_append(&active);
                    return Err(err);
                }
            }
        }
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&active)?;
        self.file = Some(file);
        self.current_len = 0;
        Ok(())
    }

    fn reopen_append(&mut self, active: &Path) {
        if let Ok(file) = OpenOptions::new().create(true).append(true).open(active) {
            self.current_len = file.metadata().map(|m| m.len()).unwrap_or(self.current_len);
            self.file = Some(file);
        }
    }
}

impl Write for SizeRotatingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let incoming = buf.len() as u64;
        if guard.current_len > 0
            && guard.current_len.saturating_add(incoming) > guard.max_bytes
            && let Err(err) = guard.rotate()
        {
            // Keep writing to the active file if rotation failed temporarily (e.g. log viewer open).
            if guard.file.is_none() {
                let active = log_file_path(&guard.dir, 0);
                guard.reopen_append(&active);
            }
            if guard.file.is_none() {
                return Err(err);
            }
        }
        if let Some(file) = guard.file.as_mut() {
            file.write_all(buf)?;
            guard.current_len = guard.current_len.saturating_add(incoming);
            Ok(buf.len())
        } else {
            Err(io::Error::other("log file handle unavailable"))
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(file) = guard.file.as_mut() {
            file.flush()?;
        }
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for SizeRotatingWriter {
    type Writer = Self;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// Initializes process-wide tracing to a size- and count-capped rolling log file.
/// Safe to call multiple times concurrently; retries if a previous attempt failed.
pub fn init_logging(logs_dir: &Path) -> Result<(), StoreError> {
    let mut initialized = LOGGER_INIT.lock().unwrap_or_else(|e| e.into_inner());
    if *initialized {
        return Ok(());
    }
    let writer = SizeRotatingWriter::new(
        logs_dir.to_path_buf(),
        DEFAULT_MAX_LOG_BYTES,
        DEFAULT_MAX_LOG_FILES,
    )
    .map_err(|source| StoreError::Io {
        path: logs_dir.display().to_string(),
        source,
    })?;

    let max_level = if cfg!(debug_assertions) {
        Level::DEBUG
    } else {
        Level::INFO
    };

    let subscriber = tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_target(true)
        .with_max_level(max_level)
        .finish();

    tracing::subscriber::set_global_default(subscriber)
        .map_err(|e| StoreError::LoggerInit(e.to_string()))?;
    *initialized = true;
    Ok(())
}

/// Opens the log directory in Windows File Explorer.
pub fn open_logs_dir(logs_dir: &Path) -> Result<(), StoreError> {
    fs::create_dir_all(logs_dir).map_err(|source| StoreError::Io {
        path: logs_dir.display().to_string(),
        source,
    })?;
    std::process::Command::new("explorer.exe")
        .arg(logs_dir)
        .spawn()
        .map_err(|source| StoreError::Io {
            path: logs_dir.display().to_string(),
            source,
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn size_rotating_writer_caps_file_count_and_size() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("walldeck_log_{nanos}"));
        let mut writer = SizeRotatingWriter::new(dir.clone(), 1024, 3).unwrap();
        let chunk = vec![b'A'; 400];
        for _ in 0..20 {
            writer.write_all(&chunk).unwrap();
        }
        writer.flush().unwrap();

        let files: Vec<_> = fs::read_dir(&dir).unwrap().filter_map(Result::ok).collect();
        assert!(files.len() <= 3, "expected <= 3 files, got {}", files.len());
        for entry in files {
            let len = entry.metadata().unwrap().len();
            assert!(len <= 1024, "log file exceeded cap: {len}");
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn init_logging_failure_does_not_latch_and_missing_handle_errors() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let file_not_dir = std::env::temp_dir().join(format!("walldeck_log_file_{nanos}"));
        fs::write(&file_not_dir, b"not a directory").unwrap();

        assert!(init_logging(&file_not_dir).is_err());
        assert!(
            !*LOGGER_INIT.lock().unwrap_or_else(|e| e.into_inner()),
            "failed init_logging must not latch initialized=true"
        );

        let mut writer = SizeRotatingWriter {
            inner: Arc::new(Mutex::new(RotatingInner {
                dir: file_not_dir.clone(),
                max_bytes: 1024,
                max_files: 3,
                file: None,
                current_len: 0,
            })),
        };
        assert!(writer.write_all(b"dropped").is_err());

        let _ = fs::remove_file(&file_not_dir);
    }
}
