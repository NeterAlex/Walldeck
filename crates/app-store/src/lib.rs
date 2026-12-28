pub mod atomic;
pub mod config;
pub mod logging;
pub mod paths;
pub mod state;

pub use app_domain::{
    AppConfig, MAX_ORIGINAL_CACHE_MB, MAX_THUMB_CACHE_MB, MIN_ORIGINAL_CACHE_MB,
    MIN_THUMB_CACHE_MB, ProxyMode, RotationInterval, RotationSource, ThemeMode, WallhavenSorting,
    WallpaperFitMode, WindowBackdropMode, now_epoch_secs,
};
pub use app_domain::{AppState, HistoryRecord, MAX_HISTORY_LEN, WallpaperEntry};
pub use config::{ConfigFileExt, FileConfigRepository};
pub use logging::{DEFAULT_MAX_LOG_BYTES, DEFAULT_MAX_LOG_FILES, init_logging, open_logs_dir};
pub use paths::AppPaths;
pub use state::{FileStateRepository, StateFileExt};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("missing environment variable: {0}")]
    MissingEnvVar(&'static str),
    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("TOML serialization error: {0}")]
    TomlSerialize(#[from] toml::ser::Error),
    #[error("JSON serialization error: {0}")]
    JsonSerialize(#[from] serde_json::Error),
    #[error("failed to initialize logger: {0}")]
    LoggerInit(String),
}
