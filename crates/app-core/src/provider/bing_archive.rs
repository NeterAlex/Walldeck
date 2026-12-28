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

/// Monthly Bing historical wallpaper archive backed by `Zhu-junwei/bing-wallpaper-archive`
/// with automatic jsDelivr mirror fallback and bounded in-memory caching.
#[derive(Clone)]
pub struct BingArchiveProvider {
    net: NetRuntime,
    primary_base_url: String,
    fallback_base_url: Option<String>,
    cache: Arc<Mutex<TtlCache<Vec<WallpaperItem>>>>,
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

    fn build_item(img: ArchiveImage) -> WallpaperItem {
        let raw_url = if img.url.starts_with("http://") || img.url.starts_with("https://") {
            img.url
        } else {
            format!("{BING_ORIGIN}{}", img.url)
        };
        let has_uhd = !img.urlbase.is_empty() && img.enddate.as_str() >= UHD_START_ENDDATE;
        let (width, height, thumb_url, full_url, fallback_full_url) = if has_uhd {
            (
                3840,
                2160,
                format!("{BING_ORIGIN}{}_UHD.jpg&pid=hp&w=640&h=360", img.urlbase),
                format!(
                    "{BING_ORIGIN}{}_UHD.jpg&rf=LaDigue_UHD.jpg&pid=hp&w=3840&h=2160",
                    img.urlbase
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
                .unwrap_or("Bing 往期壁纸")
                .trim()
                .to_string()
        };

        let tail = img
            .urlbase
            .rsplit("OHR.")
            .next()
            .filter(|s| !s.is_empty() && s.len() < img.urlbase.len())
            .unwrap_or(&img.enddate);
        let sanitized_tail: String = tail
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(40)
            .collect();
        let id = format!("{}_{}", img.enddate, sanitized_tail);

        WallpaperItem {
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
            category: Some("Bing 往期".to_string()),
            file_ext: "jpg".to_string(),
            author_name: None,
            author_url: None,
            download_location: None,
        }
    }

    async fn fetch_month(&self, year: i32, month: u32) -> Result<(Vec<WallpaperItem>, bool), CoreError> {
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
        let mut items: Vec<WallpaperItem> = resp
            .images
            .into_iter()
            .map(Self::build_item)
            .filter(|item| seen.insert(item.key.clone()))
            .collect();
        // Ensure newest-first ordering inside each month even if upstream order changes.
        items.sort_by(|a, b| b.id.cmp(&a.id));

        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(month_key, items.clone(), Instant::now());
        Ok((items, false))
    }

    async fn fetch_inner(&self, query: &FeedQuery) -> Result<FeedPage, CoreError> {
        let max_ym = current_year_month();
        let requested = match (query.archive_year, query.archive_month) {
            (Some(y), Some(m)) => clamp_year_month(y, m, max_ym),
            _ => max_ym,
        };
        let (all_items, from_cache) = self.fetch_month(requested.0, requested.1).await?;
        let kw = query.keyword.trim().to_ascii_lowercase();
        let items: Vec<WallpaperItem> = if kw.is_empty() {
            all_items
        } else {
            all_items
                .into_iter()
                .filter(|item| item.title.to_ascii_lowercase().contains(&kw))
                .collect()
        };
        Ok(FeedPage {
            items,
            page: 1,
            has_more: requested > BING_ARCHIVE_MIN_YM,
            from_cache,
        })
    }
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
        "Bing 往期"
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
