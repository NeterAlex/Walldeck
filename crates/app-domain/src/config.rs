use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const MIN_THUMB_CACHE_MB: u64 = 50;
pub const MAX_THUMB_CACHE_MB: u64 = 2048;
pub const MIN_ORIGINAL_CACHE_MB: u64 = 100;
pub const MAX_ORIGINAL_CACHE_MB: u64 = 10240;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RotationInterval {
    Min15,
    Min30,
    #[default]
    Hour1,
    Hour4,
    Daily,
}

impl RotationInterval {
    pub const ALL: &'static [Self] = &[
        Self::Min15,
        Self::Min30,
        Self::Hour1,
        Self::Hour4,
        Self::Daily,
    ];

    pub fn as_duration(self) -> Duration {
        match self {
            Self::Min15 => Duration::from_secs(15 * 60),
            Self::Min30 => Duration::from_secs(30 * 60),
            Self::Hour1 => Duration::from_secs(60 * 60),
            Self::Hour4 => Duration::from_secs(4 * 60 * 60),
            Self::Daily => Duration::from_secs(24 * 60 * 60),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Min15 => "15 分钟",
            Self::Min30 => "30 分钟",
            Self::Hour1 => "1 小时",
            Self::Hour4 => "4 小时",
            Self::Daily => "每日",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RotationSource {
    #[default]
    Bing,
    Wallhaven,
    Pexels,
    Unsplash,
    Konachan,
    Favorites,
    Local,
}

impl RotationSource {
    pub const ALL: &'static [Self] = &[
        Self::Bing,
        Self::Wallhaven,
        Self::Pexels,
        Self::Unsplash,
        Self::Konachan,
        Self::Favorites,
        Self::Local,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Bing => "Bing",
            Self::Wallhaven => "Wallhaven 热门",
            Self::Pexels => "Pexels",
            Self::Unsplash => "Unsplash",
            Self::Konachan => "二次元 (Konachan)",
            Self::Favorites => "我的收藏",
            Self::Local => "本地目录",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperFitMode {
    #[default]
    Fill,
    Fit,
    Center,
    Span,
}

impl WallpaperFitMode {
    pub const ALL: &'static [Self] = &[Self::Fill, Self::Fit, Self::Center, Self::Span];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fill => "填充",
            Self::Fit => "适应",
            Self::Center => "居中",
            Self::Span => "跨屏拼接",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProxyMode {
    #[default]
    System,
    Direct,
    Custom,
}

impl ProxyMode {
    pub const ALL: &'static [Self] = &[Self::System, Self::Direct, Self::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "跟随系统代理",
            Self::Direct => "直连（不使用代理）",
            Self::Custom => "自定义代理",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub const ALL: &'static [Self] = &[Self::System, Self::Light, Self::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "跟随系统",
            Self::Light => "浅色",
            Self::Dark => "深色",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WindowBackdropMode {
    #[default]
    None,
    Mica,
    MicaAlt,
    Acrylic,
}

impl WindowBackdropMode {
    pub const ALL: &'static [Self] = &[Self::None, Self::Mica, Self::MicaAlt, Self::Acrylic];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "纯色（默认）",
            Self::Mica => "Mica 云母",
            Self::MicaAlt => "Mica Alt",
            Self::Acrylic => "Acrylic 亚克力",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WallhavenSorting {
    #[default]
    Toplist,
    Hot,
    DateAdded,
    Random,
}

impl WallhavenSorting {
    pub const ALL: &'static [Self] = &[Self::Toplist, Self::Hot, Self::DateAdded, Self::Random];

    pub fn as_api_param(self) -> &'static str {
        match self {
            Self::Toplist => "toplist",
            Self::Hot => "hot",
            Self::DateAdded => "date_added",
            Self::Random => "random",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Toplist => "排行榜",
            Self::Hot => "热门",
            Self::DateAdded => "最新",
            Self::Random => "随机",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum KonachanSorting {
    #[default]
    Score,
    Newest,
    Random,
}

impl KonachanSorting {
    pub const ALL: &'static [Self] = &[Self::Score, Self::Newest, Self::Random];

    pub fn as_tag(self) -> &'static str {
        match self {
            Self::Score => "order:score",
            Self::Newest => "order:id_desc",
            Self::Random => "order:random",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Score => "高分",
            Self::Newest => "最新",
            Self::Random => "随机",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub rotation_enabled: bool,
    pub rotation_interval: RotationInterval,
    pub rotation_source: RotationSource,
    pub skip_fullscreen: bool,
    pub default_fit: WallpaperFitMode,
    pub thumb_cache_limit_mb: u64,
    pub original_cache_limit_mb: u64,
    pub proxy_mode: ProxyMode,
    pub custom_proxy_url: String,
    pub wallhaven_api_key: String,
    pub wallhaven_sorting: WallhavenSorting,
    pub wallhaven_purity: String,
    pub konachan_sorting: KonachanSorting,
    pub pexels_api_key: String,
    pub unsplash_access_key: String,
    pub local_folder_paths: Vec<PathBuf>,
    pub theme_mode: ThemeMode,
    pub backdrop_mode: WindowBackdropMode,
    pub sync_wallpaper_with_theme: bool,
    pub sync_lock_screen_with_rotation: bool,
    pub global_hotkeys_enabled: bool,
    pub light_wallpaper_keyword: String,
    pub dark_wallpaper_keyword: String,
    pub autostart: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            rotation_enabled: true,
            rotation_interval: RotationInterval::Hour1,
            rotation_source: RotationSource::Bing,
            skip_fullscreen: true,
            default_fit: WallpaperFitMode::Fill,
            thumb_cache_limit_mb: 200,
            original_cache_limit_mb: 1024,
            proxy_mode: ProxyMode::System,
            custom_proxy_url: String::new(),
            wallhaven_api_key: String::new(),
            wallhaven_sorting: WallhavenSorting::Toplist,
            wallhaven_purity: "100".to_string(),
            konachan_sorting: KonachanSorting::Score,
            pexels_api_key: String::new(),
            unsplash_access_key: String::new(),
            local_folder_paths: Vec::new(),
            theme_mode: ThemeMode::System,
            backdrop_mode: WindowBackdropMode::None,
            sync_wallpaper_with_theme: false,
            sync_lock_screen_with_rotation: false,
            global_hotkeys_enabled: false,
            light_wallpaper_keyword: String::new(),
            dark_wallpaper_keyword: String::new(),
            autostart: false,
        }
    }
}

impl AppConfig {
    pub fn sanitize(&mut self) {
        self.thumb_cache_limit_mb = self
            .thumb_cache_limit_mb
            .clamp(MIN_THUMB_CACHE_MB, MAX_THUMB_CACHE_MB);
        self.original_cache_limit_mb = self
            .original_cache_limit_mb
            .clamp(MIN_ORIGINAL_CACHE_MB, MAX_ORIGINAL_CACHE_MB);
        self.custom_proxy_url = self.custom_proxy_url.trim().to_string();
        self.wallhaven_api_key = self.wallhaven_api_key.trim().to_string();
        self.pexels_api_key = self.pexels_api_key.trim().to_string();
        self.unsplash_access_key = self.unsplash_access_key.trim().to_string();
        self.light_wallpaper_keyword = self.light_wallpaper_keyword.trim().to_string();
        self.dark_wallpaper_keyword = self.dark_wallpaper_keyword.trim().to_string();
        let valid_purity = self.wallhaven_purity.len() == 3
            && self
                .wallhaven_purity
                .bytes()
                .all(|byte| byte == b'0' || byte == b'1')
            && self.wallhaven_purity != "000";
        if !valid_purity || self.wallhaven_api_key.is_empty() {
            self.wallhaven_purity = "100".to_string();
        }
    }
}
