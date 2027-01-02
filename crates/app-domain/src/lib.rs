mod config;
mod state;

use std::fs;
use std::path::{Path, PathBuf};

pub use config::{
    AppConfig, KonachanSorting, MAX_ORIGINAL_CACHE_MB, MAX_THUMB_CACHE_MB, MIN_ORIGINAL_CACHE_MB,
    MIN_THUMB_CACHE_MB, MotionMode, ProxyMode, RotationInterval, RotationSource, ThemeMode,
    WallhavenSorting, WallpaperFitMode, WindowBackdropMode, is_valid_wallhaven_bitstring,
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

pub type WallpaperFit = WallpaperFitMode;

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
    Konachan,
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
    fn is_read_only_degraded(&self) -> bool {
        false
    }
}

pub trait StateRepository: Send + Sync + 'static {
    fn load(&self) -> AppState;
    fn save(&self, state: &AppState) -> Result<(), AppError>;
    fn is_read_only_degraded(&self) -> bool {
        false
    }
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
pub const MAX_RECENT_SEARCHES: usize = 8;
const APP_DIR_NAME: &str = "Walldeck";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ResolutionTier {
    Any,
    #[default]
    MatchPrimary,
    Qhd2k,
    Uhd4k,
}

impl ResolutionTier {
    pub const ALL: &'static [Self] = &[Self::Any, Self::MatchPrimary, Self::Qhd2k, Self::Uhd4k];
    pub const COLLECTION_ALL: &'static [Self] = &[Self::Any, Self::Qhd2k, Self::Uhd4k];

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "不限",
            Self::MatchPrimary => "主屏",
            Self::Qhd2k => "2K+",
            Self::Uhd4k => "4K+",
        }
    }

    pub fn min_dims(self, primary: Option<&MonitorInfo>) -> (u32, u32) {
        match self {
            Self::Any => (0, 0),
            Self::MatchPrimary => primary.map_or((0, 0), |m| (m.width, m.height)),
            Self::Qhd2k => (2560, 1440),
            Self::Uhd4k => (3840, 2160),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OrientationFilter {
    #[default]
    Landscape,
    Portrait,
    Any,
}

impl OrientationFilter {
    pub const ALL: &'static [Self] = &[Self::Landscape, Self::Portrait, Self::Any];

    pub fn label(self) -> &'static str {
        match self {
            Self::Landscape => "横屏",
            Self::Portrait => "竖屏",
            Self::Any => "全部",
        }
    }

    pub fn api_param(self) -> Option<&'static str> {
        match self {
            Self::Landscape => Some("landscape"),
            Self::Portrait => Some("portrait"),
            Self::Any => None,
        }
    }

    pub fn matches_dims(self, width: u32, height: u32) -> bool {
        match self {
            Self::Landscape => width >= height,
            Self::Portrait => height > width,
            Self::Any => true,
        }
    }

    pub fn matches_min_dims(
        self,
        width: u32,
        height: u32,
        min_width: u32,
        min_height: u32,
    ) -> bool {
        if min_width == 0 && min_height == 0 {
            return true;
        }
        let (req_long, req_short) = (min_width.max(min_height), min_width.min(min_height));
        match self {
            Self::Landscape => width >= req_long && height >= req_short,
            Self::Portrait => width >= req_short && height >= req_long,
            Self::Any => width.max(height) >= req_long && width.min(height) >= req_short,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AspectFilter {
    Any,
    #[default]
    Primary,
    R16x9,
    R16x10,
    R21x9,
    R32x9,
    R9x16,
}

impl AspectFilter {
    pub const ALL: &'static [Self] = &[
        Self::Primary,
        Self::Any,
        Self::R16x9,
        Self::R16x10,
        Self::R21x9,
        Self::R32x9,
        Self::R9x16,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Primary => "主屏",
            Self::Any => "不限",
            Self::R16x9 => "16:9",
            Self::R16x10 => "16:10",
            Self::R21x9 => "21:9",
            Self::R32x9 => "32:9",
            Self::R9x16 => "9:16",
        }
    }

    pub fn wallhaven_ratio(self, primary: Option<&MonitorInfo>) -> Option<&'static str> {
        match self {
            Self::Any => None,
            Self::Primary => primary.map(MonitorInfo::wallhaven_ratio),
            Self::R16x9 => Some("16x9"),
            Self::R16x10 => Some("16x10"),
            Self::R21x9 => Some("21x9"),
            Self::R32x9 => Some("32x9"),
            Self::R9x16 => Some("9x16"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WallhavenTopRange {
    Day1,
    Day3,
    Week1,
    #[default]
    Month1,
    Month3,
    Month6,
    Year1,
}

impl WallhavenTopRange {
    pub const ALL: &'static [Self] = &[
        Self::Day1,
        Self::Day3,
        Self::Week1,
        Self::Month1,
        Self::Month3,
        Self::Month6,
        Self::Year1,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Day1 => "1天",
            Self::Day3 => "3天",
            Self::Week1 => "1周",
            Self::Month1 => "1月",
            Self::Month3 => "3月",
            Self::Month6 => "6月",
            Self::Year1 => "1年",
        }
    }

    pub fn as_api_param(self) -> &'static str {
        match self {
            Self::Day1 => "1d",
            Self::Day3 => "3d",
            Self::Week1 => "1w",
            Self::Month1 => "1M",
            Self::Month3 => "3M",
            Self::Month6 => "6M",
            Self::Year1 => "1y",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UnsplashOrder {
    #[default]
    Relevant,
    Latest,
}

impl UnsplashOrder {
    pub const ALL: &'static [Self] = &[Self::Relevant, Self::Latest];

    pub fn label(self) -> &'static str {
        match self {
            Self::Relevant => "相关",
            Self::Latest => "最新",
        }
    }

    pub fn as_api_param(self) -> &'static str {
        match self {
            Self::Relevant => "relevant",
            Self::Latest => "latest",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LocalSortMode {
    #[default]
    Newest,
    Name,
    Resolution,
}

impl LocalSortMode {
    pub const ALL: &'static [Self] = &[Self::Newest, Self::Name, Self::Resolution];

    pub fn label(self) -> &'static str {
        match self {
            Self::Newest => "最新",
            Self::Name => "名称",
            Self::Resolution => "分辨率",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CollectionSortMode {
    #[default]
    Recent,
    Resolution,
}

impl CollectionSortMode {
    pub const ALL: &'static [Self] = &[Self::Recent, Self::Resolution];

    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "最近",
            Self::Resolution => "分辨率",
        }
    }
}

macro_rules! define_color_swatches {
    ($( $variant:ident => ($label:expr, $rgba:expr, $wh:expr, $pexels:expr, $unsplash:expr), )+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum ColorSwatch {
            $( $variant, )+
        }

        impl ColorSwatch {
            pub const ALL: &'static [Self] = &[ $( Self::$variant, )+ ];

            pub fn label(self) -> &'static str {
                match self {
                    $( Self::$variant => $label, )+
                }
            }

            pub fn preview_rgba(self) -> u32 {
                match self {
                    $( Self::$variant => $rgba, )+
                }
            }

            pub fn wallhaven_hex(self) -> &'static str {
                match self {
                    $( Self::$variant => $wh, )+
                }
            }

            pub fn pexels_color(self) -> &'static str {
                match self {
                    $( Self::$variant => $pexels, )+
                }
            }

            pub fn unsplash_color(self) -> &'static str {
                match self {
                    $( Self::$variant => $unsplash, )+
                }
            }
        }
    };
}

define_color_swatches! {
    Red    => ("红色", 0xdc2626ff, "cc0000", "red",       "red"),
    Orange => ("橙色", 0xf97316ff, "ff6600", "orange",    "orange"),
    Yellow => ("黄色", 0xeab308ff, "ffcc33", "yellow",    "yellow"),
    Green  => ("绿色", 0x22c55eff, "77cc33", "green",     "green"),
    Teal   => ("青色", 0x14b8a6ff, "66cccc", "turquoise", "teal"),
    Blue   => ("蓝色", 0x2563ebff, "0066cc", "blue",      "blue"),
    Purple => ("紫色", 0x7c3aedff, "663399", "violet",    "purple"),
    Pink   => ("粉色", 0xec4899ff, "ea4c88", "pink",      "magenta"),
    Brown  => ("棕色", 0x92400eff, "996633", "brown",     "orange"),
    Black  => ("黑色", 0x18181bff, "000000", "black",     "black"),
    Gray   => ("灰色", 0x71717aff, "999999", "gray",      "black_and_white"),
    White  => ("白色", 0xf8fafcff, "ffffff", "white",     "white"),
}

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
        .map_or(0, |duration| duration.as_secs())
}

/// Returns the current UTC `(year, month)` (`month` in `1..=12`) without pulling a date crate.
pub fn current_year_month() -> (i32, u32) {
    year_month_from_epoch_secs(now_epoch_secs())
}

/// Converts a Unix timestamp in seconds to UTC `(year, month)` via Howard Hinnant's civil algorithm.
// Values are bounded by civil calendar invariants (era, yoe < 400, month in 1..=12).
#[allow(clippy::cast_possible_truncation)]
fn year_month_from_epoch_secs(secs: u64) -> (i32, u32) {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AspectClass {
    Ratio32x9,
    Ratio21x9,
    Ratio16x9,
    Ratio16x10,
    Ratio3x2,
    Ratio4x3,
    Ratio9x16,
    Custom,
}

impl AspectClass {
    fn from_dims(width: u32, height: u32) -> Self {
        if width == 0 || height == 0 {
            return Self::Ratio16x9;
        }
        let ratio = f64::from(width) / f64::from(height);
        if (ratio - 32.0 / 9.0).abs() < 0.25 {
            Self::Ratio32x9
        } else if (ratio - 21.0 / 9.0).abs() < 0.18 {
            Self::Ratio21x9
        } else if (ratio - 16.0 / 9.0).abs() < 0.08 {
            Self::Ratio16x9
        } else if (ratio - 16.0 / 10.0).abs() < 0.08 {
            Self::Ratio16x10
        } else if (ratio - 3.0 / 2.0).abs() < 0.08 {
            Self::Ratio3x2
        } else if (ratio - 4.0 / 3.0).abs() < 0.08 {
            Self::Ratio4x3
        } else if ratio < 0.9 {
            Self::Ratio9x16
        } else {
            Self::Custom
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Ratio32x9 => "32:9",
            Self::Ratio21x9 => "21:9",
            Self::Ratio16x9 => "16:9",
            Self::Ratio16x10 => "16:10",
            Self::Ratio3x2 => "3:2",
            Self::Ratio4x3 => "4:3",
            Self::Ratio9x16 => "9:16",
            Self::Custom => "custom",
        }
    }

    fn wallhaven_ratio(self) -> &'static str {
        match self {
            Self::Ratio32x9 => "32x9",
            Self::Ratio21x9 => "21x9",
            Self::Ratio16x10 => "16x10",
            Self::Ratio3x2 => "3x2",
            Self::Ratio4x3 => "4x3",
            Self::Ratio9x16 => "9x16",
            Self::Ratio16x9 | Self::Custom => "16x9",
        }
    }
}

pub fn aspect_label_for(width: u32, height: u32) -> &'static str {
    AspectClass::from_dims(width, height).label()
}

pub fn wallhaven_ratio_for(width: u32, height: u32) -> &'static str {
    AspectClass::from_dims(width, height).wallhaven_ratio()
}

pub fn resolution_badge_for(width: u32, height: u32) -> &'static str {
    let (long, short) = (width.max(height), width.min(height));
    if long >= 5120 && short >= 2880 {
        "5K"
    } else if long >= 3840 && short >= 2160 {
        "4K"
    } else if width >= 3440 && height >= 1440 && (f64::from(width) / f64::from(height)) >= 2.2 {
        "UWQHD"
    } else if long >= 2560 && short >= 1440 {
        "2K"
    } else if long >= 1920 && short >= 1080 {
        "1080P"
    } else {
        "HD"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orientation_matches_min_dims_handles_portrait_and_any() {
        assert!(OrientationFilter::Portrait.matches_min_dims(2160, 3840, 3840, 2160));
        assert!(!OrientationFilter::Portrait.matches_min_dims(1080, 1920, 3840, 2160));
        assert!(OrientationFilter::Landscape.matches_min_dims(3840, 2160, 3840, 2160));
        assert!(OrientationFilter::Landscape.matches_min_dims(1920, 1080, 1080, 1920));
        assert!(OrientationFilter::Any.matches_min_dims(2160, 3840, 3840, 2160));
        assert!(OrientationFilter::Any.matches_min_dims(3840, 2160, 3840, 2160));
        assert!(!OrientationFilter::Any.matches_min_dims(2560, 1440, 3840, 2160));
        assert!(OrientationFilter::Portrait.matches_min_dims(800, 1200, 0, 0));
    }

    #[test]
    fn resolution_badge_handles_landscape_portrait_and_ultrawide() {
        assert_eq!(resolution_badge_for(5120, 2880), "5K");
        assert_eq!(resolution_badge_for(2880, 5120), "5K");
        assert_eq!(resolution_badge_for(3840, 2160), "4K");
        assert_eq!(resolution_badge_for(2160, 3840), "4K");
        assert_eq!(resolution_badge_for(3440, 1440), "UWQHD");
        assert_eq!(resolution_badge_for(2560, 1440), "2K");
        assert_eq!(resolution_badge_for(1440, 2560), "2K");
        assert_eq!(resolution_badge_for(1920, 1080), "1080P");
        assert_eq!(resolution_badge_for(1080, 1920), "1080P");
        assert_eq!(resolution_badge_for(5120, 1080), "1080P");
        assert_eq!(resolution_badge_for(1280, 720), "HD");
    }

    #[test]
    fn aspect_and_ratio_helpers_cover_common_monitors() {
        assert_eq!(aspect_label_for(3840, 2160), "16:9");
        assert_eq!(wallhaven_ratio_for(3840, 2160), "16x9");
        assert_eq!(aspect_label_for(3440, 1440), "21:9");
        assert_eq!(wallhaven_ratio_for(3440, 1440), "21x9");
        assert_eq!(aspect_label_for(2560, 1600), "16:10");
        assert_eq!(aspect_label_for(1080, 1920), "9:16");
    }

    #[test]
    fn can_step_prev_matches_step_prev_when_cursor_is_none() {
        let mut state = AppState::default();
        assert!(!state.can_step_prev());
        assert!(state.step_prev().is_none());

        state.history.push_front(HistoryRecord {
            entry: WallpaperEntry {
                key: "bing:1".into(),
                provider_id: "bing".into(),
                id: "1".into(),
                title: "One".into(),
                width: 1920,
                height: 1080,
                thumb_url: String::new(),
                full_url: String::new(),
                page_url: String::new(),
                local_path: None,
                added_at_epoch_secs: 1,
                author_name: None,
                author_url: None,
                download_location: None,
            },
            local_path: PathBuf::from("a.jpg"),
            target_desc: "all".into(),
            applied_at_epoch_secs: 1,
        });
        assert!(state.can_step_prev());
        assert!(state.step_prev().is_some());
    }

    #[test]
    fn year_month_from_epoch_secs_handles_epoch_and_leap_years() {
        assert_eq!(year_month_from_epoch_secs(0), (1970, 1));
        // 2000-02-29 23:59:59 UTC (divisible by 400 -> leap year)
        assert_eq!(year_month_from_epoch_secs(951_868_799), (2000, 2));
        // 2000-03-01 00:00:00 UTC
        assert_eq!(year_month_from_epoch_secs(951_868_800), (2000, 3));
        // 2024-02-29 12:00:00 UTC -> leap year
        assert_eq!(year_month_from_epoch_secs(1_709_208_000), (2024, 2));
        // 2026-12-31 00:00:00 UTC
        assert_eq!(year_month_from_epoch_secs(1_798_675_200), (2026, 12));
        // 2100-02-28 23:59:59 UTC and +1s -> 2100-03-01 (not a leap year)
        assert_eq!(year_month_from_epoch_secs(4_107_542_399), (2100, 2));
        assert_eq!(year_month_from_epoch_secs(4_107_542_400), (2100, 3));
    }

    #[test]
    fn isolates_roaming_and_local_paths() {
        let roaming = PathBuf::from(r"R:\Roaming");
        let local = PathBuf::from(r"L:\Local");
        let paths = AppPaths::from_roots(roaming.clone(), local.clone());
        assert_eq!(
            paths.config_file,
            roaming.join("Walldeck").join("config.toml")
        );
        assert_eq!(
            paths.state_file,
            roaming.join("Walldeck").join("state.json")
        );
        assert_eq!(
            paths.thumbs_dir,
            local.join("Walldeck").join("cache").join("thumbs")
        );
        assert_eq!(
            paths.wallpapers_dir,
            local.join("Walldeck").join("wallpapers")
        );
        assert_eq!(
            paths.downloads_dir,
            local.join("Walldeck").join("downloads")
        );
        assert_eq!(paths.logs_dir, local.join("Walldeck").join("logs"));
    }
}
