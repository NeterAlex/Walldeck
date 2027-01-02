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
            Self::Min15 => Duration::from_mins(15),
            Self::Min30 => Duration::from_mins(30),
            Self::Hour1 => Duration::from_hours(1),
            Self::Hour4 => Duration::from_hours(4),
            Self::Daily => Duration::from_hours(24),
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

    pub fn feed_source(self) -> Option<crate::FeedSource> {
        match self {
            Self::Bing => Some(crate::FeedSource::Bing),
            Self::Wallhaven => Some(crate::FeedSource::Wallhaven),
            Self::Pexels => Some(crate::FeedSource::Pexels),
            Self::Unsplash => Some(crate::FeedSource::Unsplash),
            Self::Konachan => Some(crate::FeedSource::Konachan),
            Self::Local => Some(crate::FeedSource::Local),
            Self::Favorites => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bing => "Bing",
            Self::Wallhaven => "Wallhaven 热门",
            Self::Pexels => "Pexels",
            Self::Unsplash => "Unsplash",
            Self::Konachan => "Konachan",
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProxyMode {
    #[default]
    System,
    Direct,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MotionMode {
    #[default]
    System,
    On,
    Reduced,
}

impl MotionMode {
    pub const ALL: &'static [Self] = &[Self::System, Self::On, Self::Reduced];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "跟随系统",
            Self::On => "开启",
            Self::Reduced => "减弱",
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

/// Validates a 3-bit Wallhaven mask (`categories` or `purity`) containing only `'0'`/`'1'` and not `"000"`.
pub fn is_valid_wallhaven_bitstring(value: &str) -> bool {
    value.len() == 3 && value.bytes().all(|byte| byte == b'0' || byte == b'1') && value != "000"
}

fn redact_secret(value: &str) -> &'static str {
    if value.trim().is_empty() {
        ""
    } else {
        "[REDACTED]"
    }
}

fn redact_proxy_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some((scheme, rest)) = trimmed.split_once("://") {
        let auth_end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
        let (authority, suffix) = rest.split_at(auth_end);
        if let Some((_userinfo, host)) = authority.rsplit_once('@') {
            return format!("{scheme}://[REDACTED]@{host}{suffix}");
        }
    }
    trimmed.to_string()
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    pub motion_mode: MotionMode,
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
            motion_mode: MotionMode::System,
            sync_wallpaper_with_theme: false,
            sync_lock_screen_with_rotation: false,
            global_hotkeys_enabled: false,
            light_wallpaper_keyword: String::new(),
            dark_wallpaper_keyword: String::new(),
            autostart: false,
        }
    }
}

fn trim_in_place(s: &mut String) {
    let trimmed_end = s.trim_end().len();
    if trimmed_end < s.len() {
        s.truncate(trimmed_end);
    }
    let leading = s.len() - s.trim_start().len();
    if leading > 0 {
        s.drain(..leading);
    }
}

fn is_trimmed(s: &str) -> bool {
    s.trim().len() == s.len()
}

impl AppConfig {
    pub fn thumb_cache_limit_bytes(&self) -> u64 {
        self.thumb_cache_limit_mb.saturating_mul(1024 * 1024)
    }

    pub fn original_cache_limit_bytes(&self) -> u64 {
        self.original_cache_limit_mb.saturating_mul(1024 * 1024)
    }

    fn trimmed_fields(&self) -> [&str; 6] {
        [
            &self.custom_proxy_url,
            &self.wallhaven_api_key,
            &self.pexels_api_key,
            &self.unsplash_access_key,
            &self.light_wallpaper_keyword,
            &self.dark_wallpaper_keyword,
        ]
    }

    fn trimmed_fields_mut(&mut self) -> [&mut String; 6] {
        [
            &mut self.custom_proxy_url,
            &mut self.wallhaven_api_key,
            &mut self.pexels_api_key,
            &mut self.unsplash_access_key,
            &mut self.light_wallpaper_keyword,
            &mut self.dark_wallpaper_keyword,
        ]
    }

    fn has_invalid_purity(&self) -> bool {
        (self.wallhaven_api_key.trim().is_empty()
            || !is_valid_wallhaven_bitstring(&self.wallhaven_purity))
            && self.wallhaven_purity != "100"
    }

    /// Returns true if calling `sanitize()` would modify any field.
    pub fn needs_sanitize(&self) -> bool {
        let thumb_oob =
            !(MIN_THUMB_CACHE_MB..=MAX_THUMB_CACHE_MB).contains(&self.thumb_cache_limit_mb);
        let original_oob = !(MIN_ORIGINAL_CACHE_MB..=MAX_ORIGINAL_CACHE_MB)
            .contains(&self.original_cache_limit_mb);
        let untrimmed = self.trimmed_fields().into_iter().any(|s| !is_trimmed(s));
        thumb_oob || original_oob || untrimmed || self.has_invalid_purity()
    }

    pub fn sanitize(&mut self) {
        self.thumb_cache_limit_mb = self
            .thumb_cache_limit_mb
            .clamp(MIN_THUMB_CACHE_MB, MAX_THUMB_CACHE_MB);
        self.original_cache_limit_mb = self
            .original_cache_limit_mb
            .clamp(MIN_ORIGINAL_CACHE_MB, MAX_ORIGINAL_CACHE_MB);
        for field in self.trimmed_fields_mut() {
            trim_in_place(field);
        }
        if self.has_invalid_purity() {
            self.wallhaven_purity.clear();
            self.wallhaven_purity.push_str("100");
        }
    }
}

impl std::fmt::Debug for AppConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppConfig")
            .field("rotation_enabled", &self.rotation_enabled)
            .field("rotation_interval", &self.rotation_interval)
            .field("rotation_source", &self.rotation_source)
            .field("skip_fullscreen", &self.skip_fullscreen)
            .field("default_fit", &self.default_fit)
            .field("thumb_cache_limit_mb", &self.thumb_cache_limit_mb)
            .field("original_cache_limit_mb", &self.original_cache_limit_mb)
            .field("proxy_mode", &self.proxy_mode)
            .field(
                "custom_proxy_url",
                &redact_proxy_url(&self.custom_proxy_url),
            )
            .field("wallhaven_api_key", &redact_secret(&self.wallhaven_api_key))
            .field("wallhaven_sorting", &self.wallhaven_sorting)
            .field("wallhaven_purity", &self.wallhaven_purity)
            .field("konachan_sorting", &self.konachan_sorting)
            .field("pexels_api_key", &redact_secret(&self.pexels_api_key))
            .field(
                "unsplash_access_key",
                &redact_secret(&self.unsplash_access_key),
            )
            .field("local_folder_paths", &self.local_folder_paths)
            .field("theme_mode", &self.theme_mode)
            .field("backdrop_mode", &self.backdrop_mode)
            .field("motion_mode", &self.motion_mode)
            .field("sync_wallpaper_with_theme", &self.sync_wallpaper_with_theme)
            .field(
                "sync_lock_screen_with_rotation",
                &self.sync_lock_screen_with_rotation,
            )
            .field("global_hotkeys_enabled", &self.global_hotkeys_enabled)
            .field("light_wallpaper_keyword", &self.light_wallpaper_keyword)
            .field("dark_wallpaper_keyword", &self.dark_wallpaper_keyword)
            .field("autostart", &self.autostart)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_redacts_api_keys_and_proxy_credentials() {
        let cfg = AppConfig {
            custom_proxy_url: "http://alice:s3cr3t@127.0.0.1:7890".into(),
            wallhaven_api_key: "wh_secret_123".into(),
            pexels_api_key: "px_secret_456".into(),
            unsplash_access_key: "us_secret_789".into(),
            ..AppConfig::default()
        };
        let rendered = format!("{cfg:?}");
        assert!(!rendered.contains("s3cr3t"));
        assert!(!rendered.contains("wh_secret_123"));
        assert!(!rendered.contains("px_secret_456"));
        assert!(!rendered.contains("us_secret_789"));
        assert!(rendered.contains("http://[REDACTED]@127.0.0.1:7890"));
        assert!(rendered.contains("[REDACTED]"));
    }

    #[test]
    fn validates_wallhaven_bitstring() {
        assert!(is_valid_wallhaven_bitstring("100"));
        assert!(is_valid_wallhaven_bitstring("111"));
        assert!(!is_valid_wallhaven_bitstring("000"));
        assert!(!is_valid_wallhaven_bitstring("10"));
        assert!(!is_valid_wallhaven_bitstring("100&sorting=random"));
    }

    #[test]
    fn sanitize_trims_clamps_and_resets_invalid_purity() {
        let mut cfg = AppConfig {
            thumb_cache_limit_mb: 1,
            original_cache_limit_mb: u64::MAX,
            custom_proxy_url: "  http://127.0.0.1:8080  ".into(),
            wallhaven_api_key: "  wh-key  ".into(),
            pexels_api_key: "  px-key ".into(),
            unsplash_access_key: "\tus-key\n".into(),
            light_wallpaper_keyword: " sky ".into(),
            dark_wallpaper_keyword: " night ".into(),
            wallhaven_purity: "110".into(),
            ..AppConfig::default()
        };
        cfg.sanitize();
        assert_eq!(cfg.thumb_cache_limit_mb, MIN_THUMB_CACHE_MB);
        assert_eq!(cfg.original_cache_limit_mb, MAX_ORIGINAL_CACHE_MB);
        assert_eq!(cfg.custom_proxy_url, "http://127.0.0.1:8080");
        assert_eq!(cfg.wallhaven_api_key, "wh-key");
        assert_eq!(cfg.pexels_api_key, "px-key");
        assert_eq!(cfg.unsplash_access_key, "us-key");
        assert_eq!(cfg.light_wallpaper_keyword, "sky");
        assert_eq!(cfg.dark_wallpaper_keyword, "night");
        assert_eq!(cfg.wallhaven_purity, "110");

        cfg.wallhaven_purity = "000".into();
        cfg.sanitize();
        assert_eq!(cfg.wallhaven_purity, "100");

        cfg.wallhaven_purity = "111".into();
        cfg.wallhaven_api_key.clear();
        cfg.sanitize();
        assert_eq!(cfg.wallhaven_purity, "100");

        cfg.thumb_cache_limit_mb = u64::MAX;
        assert_eq!(cfg.thumb_cache_limit_bytes(), u64::MAX);
    }

    #[test]
    fn redact_proxy_url_ignores_at_sign_outside_authority() {
        assert_eq!(
            redact_proxy_url("http://127.0.0.1:8080/path?user=@alice#frag"),
            "http://127.0.0.1:8080/path?user=@alice#frag"
        );
        assert_eq!(
            redact_proxy_url("http://bob:pw@127.0.0.1:8080/path?user=@alice"),
            "http://[REDACTED]@127.0.0.1:8080/path?user=@alice"
        );
    }

    #[test]
    fn needs_sanitize_matches_sanitize_for_all_dirty_fields() {
        assert!(!AppConfig::default().needs_sanitize());

        let cases = [
            AppConfig {
                thumb_cache_limit_mb: 1,
                ..AppConfig::default()
            },
            AppConfig {
                original_cache_limit_mb: MAX_ORIGINAL_CACHE_MB + 1,
                ..AppConfig::default()
            },
            AppConfig {
                custom_proxy_url: " http://127.0.0.1:7890".into(),
                ..AppConfig::default()
            },
            AppConfig {
                wallhaven_api_key: " key ".into(),
                ..AppConfig::default()
            },
            AppConfig {
                pexels_api_key: "key ".into(),
                ..AppConfig::default()
            },
            AppConfig {
                unsplash_access_key: "\tkey".into(),
                ..AppConfig::default()
            },
            AppConfig {
                light_wallpaper_keyword: " sky".into(),
                ..AppConfig::default()
            },
            AppConfig {
                dark_wallpaper_keyword: "night ".into(),
                ..AppConfig::default()
            },
            AppConfig {
                wallhaven_api_key: "   ".into(),
                wallhaven_purity: "110".into(),
                ..AppConfig::default()
            },
        ];
        for mut cfg in cases {
            assert!(cfg.needs_sanitize(), "expected needs_sanitize for {cfg:?}");
            cfg.sanitize();
            assert!(
                !cfg.needs_sanitize(),
                "expected clean after sanitize for {cfg:?}"
            );
        }
    }

    #[test]
    fn motion_mode_defaults_to_system_and_labels_are_non_empty() {
        assert_eq!(AppConfig::default().motion_mode, MotionMode::System);
        assert_eq!(
            MotionMode::ALL,
            &[MotionMode::System, MotionMode::On, MotionMode::Reduced]
        );
        for mode in MotionMode::ALL {
            assert!(!mode.label().is_empty());
        }
    }
}
