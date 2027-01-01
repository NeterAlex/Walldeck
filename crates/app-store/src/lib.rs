mod atomic;
mod config;
mod file_store;
mod logging;
mod state;

pub use app_domain::AppPaths;
pub use config::FileConfigRepository;
pub use logging::init_logging;
pub use state::FileStateRepository;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to initialize logger: {0}")]
    LoggerInit(String),
}
