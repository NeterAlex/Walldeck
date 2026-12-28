use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use tracing::Level;
use tracing_subscriber::fmt::MakeWriter;

use crate::StoreError;

pub const DEFAULT_MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
pub const DEFAULT_MAX_LOG_FILES: usize = 5;
const LOG_BASE_NAME: &str = "walldeck";

static LOGGER_INIT: OnceLock<()> = OnceLock::new();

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
        self.file.take();
        // Remove oldest file if max_files >= 1.
        let oldest = log_file_path(&self.dir, self.max_files - 1);
        if oldest.exists() {
            let _ = fs::remove_file(&oldest);
        }
        // Shift walldeck.(n-1).log -> walldeck.n.log.
        if self.max_files > 1 {
            for idx in (0..self.max_files - 1).rev() {
                let src = log_file_path(&self.dir, idx);
                let dst = log_file_path(&self.dir, idx + 1);
                if src.exists() {
                    let _ = fs::rename(&src, &dst);
                }
            }
        }
        let active = log_file_path(&self.dir, 0);
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(active)?;
        self.file = Some(file);
        self.current_len = 0;
        Ok(())
    }
}

impl Write for SizeRotatingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let incoming = buf.len() as u64;
        if guard.current_len > 0 && guard.current_len + incoming > guard.max_bytes {
            guard.rotate()?;
        }
        if let Some(file) = guard.file.as_mut() {
            file.write_all(buf)?;
            guard.current_len += incoming;
        }
        Ok(buf.len())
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
/// Safe to call multiple times; subsequent calls are no-ops.
pub fn init_logging(logs_dir: &Path) -> Result<(), StoreError> {
    if LOGGER_INIT.get().is_some() {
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
    let _ = LOGGER_INIT.set(());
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

        let files: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert!(files.len() <= 3, "expected <= 3 files, got {}", files.len());
        for entry in files {
            let len = entry.metadata().unwrap().len();
            assert!(len <= 1024, "log file exceeded cap: {len}");
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
