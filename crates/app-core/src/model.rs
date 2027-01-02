use std::path::PathBuf;

use app_domain::{
    ColorSwatch, KonachanSorting, LocalSortMode, MonitorInfo, OrientationFilter, UnsplashOrder,
    WallhavenSorting, WallhavenTopRange, WallpaperEntry, aspect_label_for, now_epoch_secs,
    resolution_badge_for,
};

use crate::theme_sync::ThemeTone;

/// Case-insensitive Unicode multi-term AND matcher used across local, Bing,
/// favorites, and history filtering.
pub fn matches_all_terms(haystack: &str, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let hay = haystack.to_lowercase();
    q.split_whitespace().all(|term| hay.contains(term))
}

/// Checks that an already-lowercased haystack contains every pre-lowercased term.
pub(crate) fn matches_prepared_terms(haystack_lower: &str, terms: &[&str]) -> bool {
    terms.iter().all(|term| haystack_lower.contains(term))
}

/// Normalizes a supported image extension without heap allocation.
pub(crate) fn normalize_image_ext(ext: &str) -> Option<&'static str> {
    if ext.eq_ignore_ascii_case("png") {
        Some("png")
    } else if ext.eq_ignore_ascii_case("webp") {
        Some("webp")
    } else if ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg") {
        Some("jpg")
    } else {
        None
    }
}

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

    pub fn into_entry(self) -> WallpaperEntry {
        WallpaperEntry {
            key: self.key,
            provider_id: self.provider_id,
            id: self.id,
            title: self.title,
            width: self.width,
            height: self.height,
            thumb_url: self.thumb_url,
            full_url: self.full_url,
            page_url: self.page_url,
            local_path: self.local_path,
            added_at_epoch_secs: now_epoch_secs(),
            author_name: self.author_name,
            author_url: self.author_url,
            download_location: self.download_location,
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
            .and_then(normalize_image_ext)
            .or_else(|| infer_ext_from_url(&entry.full_url))
            .unwrap_or("jpg")
            .to_string();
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
    let base = url.split(['?', '#']).next().unwrap_or(url).as_bytes();
    let has_suffix = |suffix: &[u8]| {
        base.len() >= suffix.len() && base[base.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
    };
    if has_suffix(b".png") {
        Some("png")
    } else if has_suffix(b".webp") {
        Some("webp")
    } else if has_suffix(b".jpeg") || has_suffix(b".jpg") {
        Some("jpg")
    } else {
        None
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct FeedQuery {
    pub keyword: String,
    pub page: u32,
    pub min_width: u32,
    pub min_height: u32,
    pub ratio: Option<String>,
    pub sorting: WallhavenSorting,
    pub konachan_sorting: KonachanSorting,
    pub purity: String,
    pub categories: String,
    pub top_range: WallhavenTopRange,
    pub color: Option<ColorSwatch>,
    pub orientation: OrientationFilter,
    pub unsplash_order: UnsplashOrder,
    pub local_sort: LocalSortMode,
    pub local_folder: Option<PathBuf>,
    pub api_key: Option<String>,
    pub collections_only: bool,
    pub theme_tone: Option<ThemeTone>,
    pub archive_year: Option<i32>,
    pub archive_month: Option<u32>,
}

impl std::fmt::Debug for FeedQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let redacted_key = self
            .api_key
            .as_deref()
            .filter(|k| !k.trim().is_empty())
            .map(|_| "[REDACTED]");
        f.debug_struct("FeedQuery")
            .field("keyword", &self.keyword)
            .field("page", &self.page)
            .field("min_width", &self.min_width)
            .field("min_height", &self.min_height)
            .field("ratio", &self.ratio)
            .field("sorting", &self.sorting)
            .field("konachan_sorting", &self.konachan_sorting)
            .field("purity", &self.purity)
            .field("categories", &self.categories)
            .field("top_range", &self.top_range)
            .field("color", &self.color)
            .field("orientation", &self.orientation)
            .field("unsplash_order", &self.unsplash_order)
            .field("local_sort", &self.local_sort)
            .field("local_folder", &self.local_folder)
            .field("api_key", &redacted_key)
            .field("collections_only", &self.collections_only)
            .field("theme_tone", &self.theme_tone)
            .field("archive_year", &self.archive_year)
            .field("archive_month", &self.archive_month)
            .finish()
    }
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
            konachan_sorting: KonachanSorting::Score,
            purity: "100".to_string(),
            categories: "111".to_string(),
            top_range: WallhavenTopRange::Month1,
            color: None,
            orientation: OrientationFilter::Landscape,
            unsplash_order: UnsplashOrder::Relevant,
            local_sort: LocalSortMode::Newest,
            local_folder: None,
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
        let q = self.keyword.trim().to_lowercase();
        let ratio = self.ratio.as_deref().unwrap_or("");
        let folder = self
            .local_folder
            .as_deref()
            .map(|p| p.to_string_lossy())
            .unwrap_or_default();
        struct OptHex(Option<u64>);
        impl std::fmt::Display for OptHex {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                if let Some(hash) = self.0 {
                    write!(f, "{hash:016x}")
                } else {
                    Ok(())
                }
            }
        }
        let key_field = OptHex(
            self.api_key
                .as_deref()
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .map(crate::cache::stable_hash_u64),
        );
        format!(
            "{}:{}|q={}:{}|p={}|min={}x{}|r={}:{}|s={}|ks={}|pu={}:{}|cat={}:{}|tr={}|c={}|o={}|uo={}|ls={:?}|lf={}:{}|col={}|key={}|tone={:?}|ym={:?}-{:?}",
            provider_id.len(),
            provider_id,
            q.len(),
            q,
            self.page.max(1),
            self.min_width,
            self.min_height,
            ratio.len(),
            ratio,
            self.sorting.as_api_param(),
            self.konachan_sorting.as_tag(),
            self.purity.len(),
            self.purity,
            self.categories.len(),
            self.categories,
            self.top_range.as_api_param(),
            self.color.map(ColorSwatch::wallhaven_hex).unwrap_or(""),
            self.orientation.api_param().unwrap_or("any"),
            self.unsplash_order.as_api_param(),
            self.local_sort,
            folder.len(),
            folder,
            self.collections_only,
            key_field,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_all_terms_supports_unicode_and_multiword() {
        assert!(matches_all_terms("阿尔卑斯雪山与星空之夜", "雪山 星空"));
        assert!(matches_all_terms("Minimal Dark Forest", "forest minimal"));
        assert!(!matches_all_terms("Minimal Dark Forest", "forest ocean"));
        assert!(matches_all_terms("anything", "   "));
    }

    #[test]
    fn cache_key_distinguishes_all_filter_dimensions_and_keys() {
        let base = FeedQuery::default();
        let mut with_cat = base.clone();
        with_cat.categories = "010".into();
        let mut with_color = base.clone();
        with_color.color = Some(ColorSwatch::Blue);
        let mut with_range = base.clone();
        with_range.top_range = WallhavenTopRange::Week1;
        let mut with_ori = base.clone();
        with_ori.orientation = OrientationFilter::Portrait;
        let mut with_order = base.clone();
        with_order.unsplash_order = UnsplashOrder::Latest;
        let mut with_kc = base.clone();
        with_kc.konachan_sorting = KonachanSorting::Newest;
        let mut with_key_a = base.clone();
        with_key_a.api_key = Some("key_alpha".into());
        let mut with_key_b = base.clone();
        with_key_b.api_key = Some("key_beta".into());
        assert_ne!(
            with_key_a.cache_key("wallhaven"),
            with_key_b.cache_key("wallhaven")
        );

        let k_base = base.cache_key("wallhaven");
        for other in [
            with_cat, with_color, with_range, with_ori, with_order, with_kc,
        ] {
            assert_ne!(k_base, other.cache_key("wallhaven"));
        }

        let mut delim = base.clone();
        delim.keyword = "a|p=2".into();
        assert_ne!(k_base, delim.cache_key("wallhaven"));
    }

    #[test]
    fn feed_query_debug_redacts_api_key_and_infer_ext_strips_fragment() {
        let q = FeedQuery {
            api_key: Some("super_secret_token".into()),
            ..FeedQuery::default()
        };
        let rendered = format!("{q:?}");
        assert!(!rendered.contains("super_secret_token"));
        assert!(rendered.contains("[REDACTED]"));
        assert_eq!(
            infer_ext_from_url("https://example.com/a.webp?w=100#top"),
            Some("webp")
        );
        assert_eq!(
            infer_ext_from_url("https://example.com/a.PNG#frag"),
            Some("png")
        );
    }
}
