use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_domain::current_year_month;
use serde::Deserialize;

use crate::CoreError;
use crate::http::NetRuntime;
use crate::model::{DownloadSource, FeedPage, FeedQuery, WallpaperItem};
use crate::provider::{BoxFuture, WallpaperProvider};
use crate::rate_limit::TtlCache;

const PRIMARY_ARCHIVE_BASE_URL: &str =
    "https://raw.githubusercontent.com/Zhu-junwei/bing-wallpaper-archive/master";
const FALLBACK_ARCHIVE_BASE_URL: &str =
    "https://cdn.jsdelivr.net/gh/Zhu-junwei/bing-wallpaper-archive@master";
const BING_ORIGIN: &str = "https://www.bing.com";
const CACHE_TTL: Duration = Duration::from_secs(30 * 60);
const CACHE_CAPACITY: usize = 12;

/// Earliest month available in `Zhu-junwei/bing-wallpaper-archive`.
pub const BING_ARCHIVE_MIN_YM: (i32, u32) = (2016, 3);
/// Verified cutoff where Bing started serving `_UHD.jpg` (3840x2160) on `www.bing.com`.
const UHD_START_ENDDATE: &str = "20190516";

#[derive(Debug, Deserialize)]
struct ArchiveResponse {
    #[serde(default)]
    images: Vec<ArchiveImage>,
}

#[derive(Debug, Deserialize)]
struct ArchiveImage {
    #[serde(default)]
    enddate: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    urlbase: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    copyright: String,
    #[serde(default)]
    copyrightlink: String,
}

#[derive(Debug, Clone)]
struct ArchiveEntry {
    item: WallpaperItem,
    search_text: String,
}

/// Monthly Bing historical wallpaper archive backed by `Zhu-junwei/bing-wallpaper-archive`
/// with automatic jsDelivr mirror fallback and bounded in-memory caching.
#[derive(Clone)]
pub struct BingArchiveProvider {
    net: NetRuntime,
    primary_base_url: String,
    fallback_base_url: Option<String>,
    cache: Arc<Mutex<TtlCache<Vec<ArchiveEntry>>>>,
}

impl BingArchiveProvider {
    pub fn new(net: NetRuntime) -> Self {
        Self {
            net,
            primary_base_url: PRIMARY_ARCHIVE_BASE_URL.to_string(),
            fallback_base_url: Some(FALLBACK_ARCHIVE_BASE_URL.to_string()),
            cache: Arc::new(Mutex::new(TtlCache::new(CACHE_CAPACITY, CACHE_TTL))),
        }
    }

    pub fn clear_cache(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    fn build_entry(img: ArchiveImage) -> Option<ArchiveEntry> {
        let trimmed_url = img.url.trim();
        let trimmed_base = img.urlbase.trim();
        if trimmed_url.is_empty() && trimmed_base.is_empty() {
            return None;
        }
        let raw_url = if trimmed_url.starts_with("http://") || trimmed_url.starts_with("https://") {
            trimmed_url.to_string()
        } else if !trimmed_url.is_empty() {
            format!("{BING_ORIGIN}{trimmed_url}")
        } else {
            format!("{BING_ORIGIN}{trimmed_base}_1920x1080.jpg")
        };
        let has_uhd = !trimmed_base.is_empty() && img.enddate.as_str() >= UHD_START_ENDDATE;
        let (width, height, thumb_url, full_url, fallback_full_url) = if has_uhd {
            (
                3840,
                2160,
                format!("{BING_ORIGIN}{trimmed_base}_UHD.jpg&pid=hp&w=640&h=360"),
                format!(
                    "{BING_ORIGIN}{trimmed_base}_UHD.jpg&rf=LaDigue_UHD.jpg&pid=hp&w=3840&h=2160"
                ),
                Some(raw_url),
            )
        } else {
            (1920, 1080, raw_url.clone(), raw_url, None)
        };

        let title = if !img.title.trim().is_empty() {
            img.title.trim().to_string()
        } else {
            img.copyright
                .split('(')
                .next()
                .unwrap_or("Bing 壁纸")
                .trim()
                .to_string()
        };
        let search_text = format!("{title} {}", img.copyright).to_lowercase();

        let tail = trimmed_base
            .rsplit("OHR.")
            .next()
            .filter(|s| !s.is_empty() && s.len() < trimmed_base.len())
            .unwrap_or(&img.enddate);
        let sanitized_tail: String = tail
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(40)
            .collect();
        let id = format!("{}_{}", img.enddate, sanitized_tail);

        Some(ArchiveEntry {
            item: WallpaperItem {
                key: format!("bing-archive:{id}"),
                provider_id: "bing-archive".to_string(),
                id,
                title,
                width,
                height,
                thumb_url,
                full_url,
                fallback_full_url,
                page_url: img.copyrightlink,
                local_path: None,
                category: Some("Bing".to_string()),
                file_ext: "jpg".to_string(),
                author_name: None,
                author_url: None,
                download_location: None,
            },
            search_text,
        })
    }

    async fn fetch_month(
        &self,
        year: i32,
        month: u32,
    ) -> Result<(Vec<ArchiveEntry>, bool), CoreError> {
        let month_key = format!("{year:04}-{month:02}");
        if let Some(cached) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&month_key, Instant::now())
        {
            return Ok((cached, true));
        }

        let primary_url = format!("{}/{year:04}/{month:02}/all.json", self.primary_base_url);
        let resp: ArchiveResponse = match self.net.get_json(&primary_url, None).await {
            Ok(data) => data,
            Err(primary_err) => {
                if let Some(fallback_base) = &self.fallback_base_url {
                    let fallback_url = format!("{fallback_base}/{year:04}/{month:02}/all.json");
                    tracing::warn!(
                        error = %primary_err,
                        year,
                        month,
                        "primary Bing archive source failed; retrying jsDelivr mirror"
                    );
                    self.net.get_json(&fallback_url, None).await?
                } else {
                    return Err(primary_err);
                }
            }
        };

        let mut seen = HashSet::new();
        let mut entries: Vec<ArchiveEntry> = resp
            .images
            .into_iter()
            .filter_map(Self::build_entry)
            .filter(|entry| seen.insert(entry.item.key.clone()))
            .collect();
        // Ensure newest-first ordering inside each month even if upstream order changes.
        entries.sort_by(|a, b| b.item.id.cmp(&a.item.id));

        if !entries.is_empty() {
            self.cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(month_key, entries.clone(), Instant::now());
        }
        Ok((entries, false))
    }

    async fn fetch_inner(&self, query: &FeedQuery) -> Result<FeedPage, CoreError> {
        let max_ym = current_year_month();
        let requested = match (query.archive_year, query.archive_month) {
            (Some(y), Some(m)) => clamp_year_month(y, m, max_ym),
            _ => max_ym,
        };
        let (entries, from_cache) = self.fetch_month(requested.0, requested.1).await?;
        let kw = query.keyword.trim().to_lowercase();
        let items: Vec<WallpaperItem> = entries
            .into_iter()
            .filter(|entry| kw.is_empty() || entry.search_text.contains(&kw))
            .map(|entry| entry.item)
            .collect();
        Ok(FeedPage {
            items,
            page: 1,
            has_more: requested > BING_ARCHIVE_MIN_YM,
            from_cache,
        })
    }
}

pub(crate) fn extract_ohr_id(url: &str) -> Option<&str> {
    let after = url.split("OHR.").nth(1)?;
    let end = ["_UHD", "_1920x1080", "_1366x768", ".jpg", "&"]
        .into_iter()
        .filter_map(|delim| after.find(delim))
        .min()
        .unwrap_or(after.len());
    (end > 0).then_some(&after[..end])
}

pub fn clamp_year_month(year: i32, month: u32, max_ym: (i32, u32)) -> (i32, u32) {
    let m = month.clamp(1, 12);
    if (year, m) < BING_ARCHIVE_MIN_YM {
        BING_ARCHIVE_MIN_YM
    } else if (year, m) > max_ym {
        max_ym
    } else {
        (year, m)
    }
}

pub fn shift_year_month(year: i32, month: u32, delta_months: i32, max_ym: (i32, u32)) -> (i32, u32) {
    let total = year * 12 + (month.clamp(1, 12) as i32 - 1) + delta_months;
    let y = total.div_euclid(12);
    let m = (total.rem_euclid(12) + 1) as u32;
    clamp_year_month(y, m, max_ym)
}

impl WallpaperProvider for BingArchiveProvider {
    fn id(&self) -> &'static str {
        "bing-archive"
    }

    fn name(&self) -> &'static str {
        "Bing"
    }

    fn fetch_featured(&self, query: &FeedQuery) -> BoxFuture<'_, Result<FeedPage, CoreError>> {
        let q = query.clone();
        Box::pin(async move { self.fetch_inner(&q).await })
    }

    fn search(&self, query: &FeedQuery) -> BoxFuture<'_, Result<FeedPage, CoreError>> {
        let q = query.clone();
        Box::pin(async move { self.fetch_inner(&q).await })
    }

    fn resolve_download_url(
        &self,
        item: &WallpaperItem,
    ) -> BoxFuture<'_, Result<DownloadSource, CoreError>> {
        let item = item.clone();
        Box::pin(async move {
            Ok(DownloadSource {
                primary_url: item.full_url,
                fallback_url: item.fallback_full_url,
                local_path: None,
                ext: "jpg".to_string(),
            })
        })
    }
}
