use std::fs;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use app_domain::AppError;

use crate::atomic::{atomic_write_with, backup_corrupted_file_checked};

/// Shared file persistence core handling read-only degradation, recovery, and corrupted backups.
#[derive(Debug, Clone)]
pub(crate) struct AtomicFileStore {
    path: PathBuf,
    read_only_degraded: Arc<AtomicBool>,
    file_label: &'static str,
    read_only_msg: &'static str,
}

impl AtomicFileStore {
    pub(crate) fn new(
        path: PathBuf,
        file_label: &'static str,
        read_only_msg: &'static str,
    ) -> Self {
        Self {
            path,
            read_only_degraded: Arc::new(AtomicBool::new(false)),
            file_label,
            read_only_msg,
        }
    }

    pub(crate) fn is_read_only_degraded(&self) -> bool {
        self.read_only_degraded.load(Ordering::Acquire)
    }

    pub(crate) fn load<T: Default, E: std::fmt::Display>(
        &self,
        parse: impl FnOnce(&[u8]) -> Result<T, E>,
        sanitize: impl FnOnce(&mut T),
    ) -> T {
        match fs::read(&self.path) {
            Ok(raw) => match parse(&raw) {
                Ok(mut value) => {
                    self.read_only_degraded.store(false, Ordering::Release);
                    sanitize(&mut value);
                    value
                }
                Err(error) => {
                    tracing::warn!(
                        path = %self.path.display(),
                        file = self.file_label,
                        %error,
                        "invalid file; backing up and using defaults"
                    );
                    if backup_corrupted_file_checked(&self.path) {
                        self.read_only_degraded.store(false, Ordering::Release);
                    }
                    T::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => T::default(),
            Err(error) => {
                self.read_only_degraded.store(true, Ordering::Release);
                tracing::error!(
                    path = %self.path.display(),
                    file = self.file_label,
                    %error,
                    "failed to read file; entering read-only protection mode"
                );
                T::default()
            }
        }
    }

    pub(crate) fn save(
        &self,
        write_fn: impl FnOnce(&mut BufWriter<fs::File>) -> std::io::Result<()>,
    ) -> Result<(), AppError> {
        if self.is_read_only_degraded() {
            return Err(AppError::Store(self.read_only_msg.to_string()));
        }
        atomic_write_with(&self.path, write_fn).map_err(|error| AppError::Store(error.to_string()))
    }
}
