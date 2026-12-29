mod config;
mod state;

use std::fs;
use std::path::{Path, PathBuf};

pub use config::{
    AppConfig, MAX_ORIGINAL_CACHE_MB, MAX_THUMB_CACHE_MB, MIN_ORIGINAL_CACHE_MB,
    MIN_THUMB_CACHE_MB, ProxyMode, RotationInterval, RotationSource, ThemeMode, WallhavenSorting,
    WallpaperFitMode, WindowBackdropMode,
};
pub use state::{AppState, HistoryRecord, WallpaperEntry};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorInfo {
    pub id: String,
    pub index: usize,
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
    pub is_primary: bool,
}

impl MonitorInfo {
    pub fn aspect_label(&self) -> &'static str {
        aspect_label_for(self.width, self.height)
    }

    pub fn wallhaven_ratio(&self) -> &'static str {
        wallhaven_ratio_for(self.width, self.height)
    }

    pub fn resolution_badge(&self) -> &'static str {
        resolution_badge_for(self.width, self.height)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorProbeReport {
    pub raw_device_path_count: u32,
    pub filtered_ghost_count: u32,
    pub active_monitors: Vec<MonitorInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WallpaperTarget {
    All,
    Monitor(String),
    Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LockScreenOutcome {
    pub disabled_spotlight: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallpaperFit {
    Fill,
    Fit,
    Center,
    Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeTone {
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FeedSource {
    Bing,
    Wallhaven,
    Pexels,
    Unsplash,
    Local,
}

impl ThemeTone {
    pub fn from_is_light(is_light: bool) -> Self {
        if is_light { Self::Light } else { Self::Dark }
    }

    pub fn effective_keyword<'a>(&self, light_keyword: &'a str, dark_keyword: &'a str) -> &'a str {
        match self {
            Self::Light => light_keyword,
            Self::Dark => dark_keyword,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProxyConfig {
    pub mode: ProxyMode,
    pub custom_url: String,
}

impl ProxyConfig {
    pub fn from_store(mode: ProxyMode, custom_url: &str) -> Self {
        Self {
            mode,
            custom_url: custom_url.trim().to_string(),
        }
    }
}

#[derive(Debug, Error)]
pub enum AppError {
    #[error("missing environment variable: {0}")]
    MissingEnvironment(&'static str),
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
    Store(String),
    #[error("lock screen personalization is blocked by Windows policy")]
    LockScreenPolicyBlocked,
    #[error("lock screen update timed out")]
    LockScreenTimeout,
    #[error("lock screen API is not supported: {0}")]
    LockScreenUnsupported(String),
    #[error("platform error: {0}")]
    Platform(String),
    #[error("no matching wallpapers available")]
    EmptyFeed,
    #[error("rotation skipped while fullscreen content is active")]
    FullscreenBusy,
    #[error("network runtime stopped")]
    RuntimeStopped,
    #[error("BYOK API key required: {0}")]
    ApiKeyRequired(&'static str),
}

impl AppError {
    pub fn is_network_or_proxy(&self) -> bool {
        matches!(self, Self::Network(_) | Self::InvalidProxy(_))
    }

    pub fn is_rate_limited(&self) -> bool {
        matches!(self, Self::RateLimited { .. })
    }

    pub fn user_message(&self) -> String {
        match self {
            Self::MissingEnvironment(variable) => format!("缺少环境变量：{variable}"),
            Self::InvalidProxy(message) => format!("代理配置无效：{message}"),
            Self::Network(message) => format!("网络连接失败或代理异常：{message}"),
            Self::RateLimited { retry_after_secs } => {
                format!("请求过于频繁，服务器限流中（建议 {retry_after_secs} 秒后重试）")
            }
            Self::HttpStatus { status, message } => {
                format!("服务器返回异常 HTTP {status}：{message}")
            }
            Self::Decode(message) => format!("数据或图片解析失败：{message}"),
            Self::Io(error) => format!("本地文件读写失败：{error}"),
            Self::Store(error) => format!("存储异常：{error}"),
            Self::LockScreenPolicyBlocked => "系统策略已锁定锁屏壁纸设置，无法修改".to_string(),
            Self::LockScreenTimeout => "设置锁屏壁纸超时，请稍后重试".to_string(),
            Self::LockScreenUnsupported(message) => {
                format!("当前环境不支持设置锁屏壁纸：{message}")
            }
            Self::Platform(message) => format!("系统接口调用失败：{message}"),
            Self::EmptyFeed => "当前筛选条件下没有找到合适的壁纸".to_string(),
            Self::FullscreenBusy => "全屏应用运行中，已暂缓自动轮换".to_string(),
            Self::RuntimeStopped => "后台网络服务已停止".to_string(),
            Self::ApiKeyRequired(message) => format!("需要配置 API Key：{message}"),
        }
    }
}

impl AppPaths {
    pub fn from_env() -> Result<Self, AppError> {
        let roaming_root = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .ok_or(AppError::MissingEnvironment("APPDATA"))?;
        let local_root = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or(AppError::MissingEnvironment("LOCALAPPDATA"))?;
        Ok(Self::from_roots(roaming_root, local_root))
    }
}

pub trait ConfigRepository: Send + Sync + 'static {
    fn load(&self) -> AppConfig;
    fn save(&self, config: &AppConfig) -> Result<(), AppError>;
}

pub trait StateRepository: Send + Sync + 'static {
    fn load(&self) -> AppState;
    fn save(&self, state: &AppState) -> Result<(), AppError>;
}

pub trait WallpaperPlatform: Send + Sync + 'static {
    fn list_monitors(&self) -> Result<Vec<MonitorInfo>, AppError>;
    fn is_user_busy_fullscreen(&self) -> Result<bool, AppError>;
    fn apply_wallpaper(
        &self,
        target: WallpaperTarget,
        path: &Path,
        fit: WallpaperFit,
    ) -> Result<(), AppError>;
    fn apply_lock_screen(&self, path: &Path) -> Result<LockScreenOutcome, AppError>;
}

pub trait SystemActions: Send + Sync + 'static {
    fn apply_autostart(&self, enabled: bool) -> Result<(), AppError>;
    fn open_logs_dir(&self, logs_dir: &Path) -> Result<(), AppError>;
    fn open_dir(&self, dir: &Path) -> Result<(), AppError>;
    fn reveal_file(&self, path: &Path) -> Result<(), AppError>;
    fn open_external_url(&self, url: &str) -> Result<(), AppError>;
    fn pick_folder(&self, owner_hwnd: Option<isize>) -> Result<Option<PathBuf>, AppError>;
}

pub const MAX_HISTORY_LEN: usize = 50;
pub const APP_DIR_NAME: &str = "Walldeck";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub roaming_dir: PathBuf,
    pub local_dir: PathBuf,
    pub config_file: PathBuf,
    pub state_file: PathBuf,
    pub thumbs_dir: PathBuf,
    pub wallpapers_dir: PathBuf,
    pub lockscreen_dir: PathBuf,
    pub downloads_dir: PathBuf,
    pub logs_dir: PathBuf,
}

impl AppPaths {
    pub fn from_roots(roaming_root: PathBuf, local_root: PathBuf) -> Self {
        let roaming_dir = roaming_root.join(APP_DIR_NAME);
        let local_dir = local_root.join(APP_DIR_NAME);
        let cache_dir = local_dir.join("cache");
        Self {
            config_file: roaming_dir.join("config.toml"),
            state_file: roaming_dir.join("state.json"),
            thumbs_dir: cache_dir.join("thumbs"),
            wallpapers_dir: local_dir.join("wallpapers"),
            lockscreen_dir: local_dir.join("lockscreen"),
            downloads_dir: local_dir.join("downloads"),
            logs_dir: local_dir.join("logs"),
            roaming_dir,
            local_dir,
        }
    }

    pub fn ensure_dirs(&self) -> Result<(), AppError> {
        for directory in [
            &self.roaming_dir,
            &self.local_dir,
            &self.thumbs_dir,
            &self.wallpapers_dir,
            &self.lockscreen_dir,
            &self.downloads_dir,
            &self.logs_dir,
        ] {
            fs::create_dir_all(directory)?;
        }
        Ok(())
    }
}

pub fn now_epoch_secs() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// Returns the current UTC `(year, month)` (`month` in `1..=12`) without pulling a date crate.
pub fn current_year_month() -> (i32, u32) {
    year_month_from_epoch_secs(now_epoch_secs())
}

/// Converts a Unix timestamp in seconds to UTC `(year, month)` via Howard Hinnant's civil algorithm.
pub fn year_month_from_epoch_secs(secs: u64) -> (i32, u32) {
    let days = (secs / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe as i32 + (era as i32) * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    if month <= 2 {
        year += 1;
    }
    (year, month)
}

pub fn aspect_label_for(width: u32, height: u32) -> &'static str {
    if width == 0 || height == 0 {
        return "16:9";
    }
    let ratio = width as f64 / height as f64;
    if (ratio - 32.0 / 9.0).abs() < 0.25 {
        "32:9"
    } else if (ratio - 21.0 / 9.0).abs() < 0.18 {
        "21:9"
    } else if (ratio - 16.0 / 9.0).abs() < 0.08 {
        "16:9"
    } else if (ratio - 16.0 / 10.0).abs() < 0.08 {
        "16:10"
    } else if (ratio - 3.0 / 2.0).abs() < 0.08 {
        "3:2"
    } else if (ratio - 4.0 / 3.0).abs() < 0.08 {
        "4:3"
    } else if ratio < 0.9 {
        "9:16"
    } else {
        "custom"
    }
}

pub fn wallhaven_ratio_for(width: u32, height: u32) -> &'static str {
    match aspect_label_for(width, height) {
        "32:9" => "32x9",
        "21:9" => "21x9",
        "16:10" => "16x10",
        "3:2" => "3x2",
        "4:3" => "4x3",
        "9:16" => "9x16",
        _ => "16x9",
    }
}

pub fn resolution_badge_for(width: u32, height: u32) -> &'static str {
    if width >= 5120 || height >= 2880 {
        "5K"
    } else if width >= 3840 || height >= 2160 {
        "4K"
    } else if width >= 3440 && height >= 1440 && (width as f64 / height as f64) >= 2.2 {
        "UWQHD"
    } else if width >= 2560 || height >= 1440 {
        "2K"
    } else if width >= 1920 || height >= 1080 {
        "1080P"
    } else {
        "HD"
    }
}
