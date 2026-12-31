use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_domain::current_year_month;
use serde::Deserialize;

use crate::CoreError;
use crate::http::NetRuntime;
use crate::model::{DownloadSource, FeedPage, FeedQuery, WallpaperItem, matches_all_terms};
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
        let safe_base = if trimmed_base.starts_with('/') && !trimmed_base.starts_with("//") {
            trimmed_base
        } else {
            ""
        };
        let raw_url = if trimmed_url.starts_with("https://") {
            trimmed_url.to_string()
        } else if let Some(joined) = crate::provider::join_origin_relative(BING_ORIGIN, trimmed_url)
        {
            joined
        } else if !safe_base.is_empty() {
            format!("{BING_ORIGIN}{safe_base}_1920x1080.jpg")
        } else {
            return None;
        };
        let valid_enddate =
            img.enddate.len() == 8 && img.enddate.bytes().all(|b| b.is_ascii_digit());
        let has_uhd =
            !safe_base.is_empty() && valid_enddate && img.enddate.as_str() >= UHD_START_ENDDATE;
        let (width, height, thumb_url, full_url, fallback_full_url) = if has_uhd {
            (
                3840,
                2160,
                format!("{BING_ORIGIN}{safe_base}_UHD.jpg&pid=hp&w=640&h=360"),
                format!("{BING_ORIGIN}{safe_base}_UHD.jpg&rf=LaDigue_UHD.jpg&pid=hp&w=3840&h=2160"),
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

        let tail = extract_ohr_id(safe_base).unwrap_or(&img.enddate);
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
            self.cache.lock().unwrap_or_else(|e| e.into_inner()).insert(
                month_key,
                entries.clone(),
                Instant::now(),
            );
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
        let items: Vec<WallpaperItem> = entries
            .into_iter()
            .filter(|entry| matches_all_terms(&entry.search_text, &query.keyword))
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

pub fn extract_ohr_id(url: &str) -> Option<&str> {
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

pub fn shift_year_month(
    year: i32,
    month: u32,
    delta_months: i32,
    max_ym: (i32, u32),
) -> (i32, u32) {
    let total = year
        .saturating_mul(12)
        .saturating_add(month.clamp(1, 12) as i32 - 1)
        .saturating_add(delta_months);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_ohr_id_and_clamps_dates_safely() {
        assert_eq!(
            extract_ohr_id("/th?id=OHR.AlpineGlow_ZH-CN1234_UHD.jpg&rf=1"),
            Some("AlpineGlow_ZH-CN1234")
        );
        assert_eq!(extract_ohr_id("/no-marker.jpg"), None);
        assert_eq!(clamp_year_month(2015, 1, (2026, 12)), BING_ARCHIVE_MIN_YM);
        assert_eq!(clamp_year_month(2030, 13, (2026, 12)), (2026, 12));
        assert_eq!(shift_year_month(i32::MAX, 12, 100, (2026, 12)), (2026, 12));
        assert_eq!(
            shift_year_month(i32::MIN, 1, -100, (2026, 12)),
            BING_ARCHIVE_MIN_YM
        );
    }

    #[test]
    fn build_entry_rejects_protocol_relative_or_non_https_urls() {
        let bad = ArchiveImage {
            enddate: "20240101".into(),
            url: "http://evil.example/a.jpg".into(),
            urlbase: "//evil.example/x".into(),
            title: "bad".into(),
            copyright: String::new(),
            copyrightlink: String::new(),
        };
        assert!(BingArchiveProvider::build_entry(bad).is_none());

        let good = ArchiveImage {
            enddate: "20240101".into(),
            url: "/th?id=OHR.Good_1920x1080.jpg".into(),
            urlbase: "/th?id=OHR.Good".into(),
            title: "Good".into(),
            copyright: String::new(),
            copyrightlink: String::new(),
        };
        let entry = BingArchiveProvider::build_entry(good).unwrap();
        assert_eq!(entry.item.width, 3840);
        assert!(entry.item.full_url.starts_with("https://www.bing.com/"));
    }
}
