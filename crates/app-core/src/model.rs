use std::path::PathBuf;

use app_domain::{
    MonitorInfo, WallhavenSorting, WallpaperEntry, aspect_label_for, now_epoch_secs,
    resolution_badge_for,
};

use crate::theme_sync::ThemeTone;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallpaperItem {
    /// Globally unique identifier in `<provider_id>:<id>` format.
    pub key: String,
    pub provider_id: String,
    pub id: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub thumb_url: String,
    pub full_url: String,
    pub fallback_full_url: Option<String>,
    pub page_url: String,
    pub local_path: Option<PathBuf>,
    pub category: Option<String>,
    pub file_ext: String,
    pub author_name: Option<String>,
    pub author_url: Option<String>,
    pub download_location: Option<String>,
}

impl WallpaperItem {
    pub fn resolution_badge(&self) -> &'static str {
        resolution_badge_for(self.width, self.height)
    }

    pub fn aspect_label(&self) -> &'static str {
        aspect_label_for(self.width, self.height)
    }

    pub fn dimensions_label(&self) -> String {
        if self.width > 0 && self.height > 0 {
            format!("{} × {}", self.width, self.height)
        } else {
            "未知尺寸".to_string()
        }
    }

    pub fn to_entry(&self) -> WallpaperEntry {
        WallpaperEntry {
            key: self.key.clone(),
            provider_id: self.provider_id.clone(),
            id: self.id.clone(),
            title: self.title.clone(),
            width: self.width,
            height: self.height,
            thumb_url: self.thumb_url.clone(),
            full_url: self.full_url.clone(),
            page_url: self.page_url.clone(),
            local_path: self.local_path.clone(),
            added_at_epoch_secs: now_epoch_secs(),
            author_name: self.author_name.clone(),
            author_url: self.author_url.clone(),
            download_location: self.download_location.clone(),
        }
    }

    pub fn from_entry(entry: &WallpaperEntry) -> Self {
        let ext = entry
            .local_path
            .as_deref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .or_else(|| infer_ext_from_url(&entry.full_url))
            .unwrap_or("jpg")
            .to_ascii_lowercase();
        Self {
            key: entry.key.clone(),
            provider_id: entry.provider_id.clone(),
            id: entry.id.clone(),
            title: entry.title.clone(),
            width: entry.width,
            height: entry.height,
            thumb_url: entry.thumb_url.clone(),
            full_url: entry.full_url.clone(),
            fallback_full_url: None,
            page_url: entry.page_url.clone(),
            local_path: entry.local_path.clone(),
            category: None,
            file_ext: ext,
            author_name: entry.author_name.clone(),
            author_url: entry.author_url.clone(),
            download_location: entry.download_location.clone(),
        }
    }
}

pub fn infer_ext_from_url(url: &str) -> Option<&'static str> {
    let base = url.split('?').next().unwrap_or(url);
    let lower = base.to_ascii_lowercase();
    if lower.ends_with(".png") {
        Some("png")
    } else if lower.ends_with(".webp") {
        Some("webp")
    } else if lower.ends_with(".jpeg") || lower.ends_with(".jpg") {
        Some("jpg")
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedQuery {
    pub keyword: String,
    pub page: u32,
    pub min_width: u32,
    pub min_height: u32,
    pub ratio: Option<String>,
    pub sorting: WallhavenSorting,
    pub purity: String,
    pub api_key: Option<String>,
    pub collections_only: bool,
    pub theme_tone: Option<ThemeTone>,
    pub archive_year: Option<i32>,
    pub archive_month: Option<u32>,
}

impl Default for FeedQuery {
    fn default() -> Self {
        Self {
            keyword: String::new(),
            page: 1,
            min_width: 0,
            min_height: 0,
            ratio: None,
            sorting: WallhavenSorting::Toplist,
            purity: "100".to_string(),
            api_key: None,
            collections_only: false,
            theme_tone: None,
            archive_year: None,
            archive_month: None,
        }
    }
}

impl FeedQuery {
    pub fn for_monitor(monitor: &MonitorInfo) -> Self {
        Self {
            min_width: monitor.width,
            min_height: monitor.height,
            ratio: Some(monitor.wallhaven_ratio().to_string()),
            ..Self::default()
        }
    }

    pub fn cache_key(&self, provider_id: &str) -> String {
        format!(
            "{provider_id}|q={}|p={}|min={}x{}|r={}|s={}|pu={}|col={}|key={}|tone={:?}|ym={:?}-{:?}",
            self.keyword.trim().to_ascii_lowercase(),
            self.page.max(1),
            self.min_width,
            self.min_height,
            self.ratio.as_deref().unwrap_or(""),
            self.sorting.as_api_param(),
            self.purity,
            self.collections_only,
            self.api_key.as_deref().is_some_and(|k| !k.is_empty()),
            self.theme_tone,
            self.archive_year,
            self.archive_month,
        )
    }
}

#[derive(Debug, Clone)]
pub struct FeedPage {
    pub items: Vec<WallpaperItem>,
    pub page: u32,
    pub has_more: bool,
    pub from_cache: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadSource {
    pub primary_url: String,
    pub fallback_url: Option<String>,
    pub local_path: Option<PathBuf>,
    pub ext: String,
}
