pub mod cache;
pub mod http;
pub mod model;
pub mod provider;
pub mod rate_limit;
pub mod scheduler;
pub mod theme_sync;

pub use cache::{CacheStats, DiskCache, EvictionReport, stable_hash_hex};
pub use http::{NetRuntime, ProxyConfig, build_reqwest_client};
pub use model::{DownloadSource, FeedPage, FeedQuery, WallpaperItem};
pub use provider::{
    BingProvider, BoxFuture, LocalFolderProvider, PexelsProvider, UnsplashProvider,
    WallhavenProvider, WallpaperProvider, scan_local_folders,
};
pub use rate_limit::{RetryPolicy, TokenBucket, TtlCache, parse_retry_after_secs};
pub use scheduler::{RotationScheduler, RotationSkipReason, pick_next_candidate};
pub use theme_sync::{
    ThemeTone, luminance_matches_tone, mean_luminance_from_file, pick_candidate_for_tone,
};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("network error: {0}")]
    Network(String),
    #[error("rate limited by server; retry after {retry_after_secs}s")]
    RateLimited { retry_after_secs: u64 },
    #[error("HTTP {status}: {message}")]
    HttpStatus { status: u16, message: String },
    #[error("invalid proxy configuration: {0}")]
    InvalidProxy(String),
    #[error("failed to decode response or image: {0}")]
    Decode(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("store error: {0}")]
    Store(#[from] app_store::StoreError),
    #[error("platform error: {0}")]
    Platform(#[from] app_platform::PlatformError),
    #[error("no matching wallpapers available")]
    EmptyFeed,
    #[error("network runtime stopped")]
    RuntimeStopped,
    #[error("BYOK API key required: {0}")]
    ApiKeyRequired(&'static str),
}

impl CoreError {
    pub fn is_network_or_proxy(&self) -> bool {
        matches!(self, Self::Network(_) | Self::InvalidProxy(_))
    }

    pub fn is_rate_limited(&self) -> bool {
        matches!(self, Self::RateLimited { .. })
    }

    /// Concise, user-facing Chinese error message for non-blocking UI banners.
    pub fn user_message(&self) -> String {
        match self {
            Self::InvalidProxy(msg) => format!("代理配置无效：{msg}"),
            Self::Network(msg) => format!("网络连接失败或代理异常：{msg}"),
            Self::RateLimited { retry_after_secs } => {
                format!("请求过于频繁，服务器限流中（建议 {retry_after_secs} 秒后重试）")
            }
            Self::HttpStatus { status, message } => {
                format!("服务器返回异常 HTTP {status}：{message}")
            }
            Self::Decode(msg) => format!("数据或图片解析失败：{msg}"),
            Self::Io(err) => format!("本地文件读写失败：{err}"),
            Self::Store(err) => format!("存储异常：{err}"),
            Self::Platform(err) => format!("系统接口调用失败：{err}"),
            Self::EmptyFeed => "当前筛选条件下没有找到合适的壁纸".to_string(),
            Self::RuntimeStopped => "后台网络服务已停止".to_string(),
            Self::ApiKeyRequired(msg) => format!("需要配置 API Key：{msg}"),
        }
    }
}
