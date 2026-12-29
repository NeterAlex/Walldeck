use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::StatusCode;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue};
use serde::Deserialize;

use crate::CoreError;
use crate::http::NetRuntime;
use crate::model::{DownloadSource, FeedPage, FeedQuery, WallpaperItem, infer_ext_from_url};
use crate::provider::{BoxFuture, WallpaperProvider, encode_query_component};
use crate::rate_limit::{RetryPolicy, TtlCache, parse_retry_after_secs};

const DEFAULT_PEXELS_BASE_URL: &str = "https://api.pexels.com";
const CACHE_TTL: Duration = Duration::from_secs(7 * 60);

#[derive(Debug, Deserialize)]
struct PexelsResponse {
    page: u32,
    #[serde(default)]
    next_page: Option<String>,
    photos: Vec<PexelsPhoto>,
}

#[derive(Debug, Deserialize)]
struct PexelsPhoto {
    id: u64,
    width: u32,
    height: u32,
    #[serde(default)]
    url: String,
    #[serde(default)]
    photographer: String,
    #[serde(default)]
    photographer_url: String,
    #[serde(default)]
    alt: String,
    src: PexelsSrc,
}

#[derive(Debug, Deserialize)]
struct PexelsSrc {
    #[serde(default)]
    original: String,
    #[serde(default)]
    large: String,
    #[serde(default)]
    large2x: String,
}

#[derive(Clone)]
pub struct PexelsProvider {
    net: NetRuntime,
    base_url: String,
    cache: Arc<Mutex<TtlCache<FeedPage>>>,
    retry_policy: RetryPolicy,
}

impl PexelsProvider {
    pub fn new(net: NetRuntime) -> Self {
        Self::with_base_url(net, DEFAULT_PEXELS_BASE_URL, RetryPolicy::default())
    }

    pub fn with_base_url(
        net: NetRuntime,
        base_url: impl Into<String>,
        retry_policy: RetryPolicy,
    ) -> Self {
        Self {
            net,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            cache: Arc::new(Mutex::new(TtlCache::new(16, CACHE_TTL))),
            retry_policy,
        }
    }

    pub fn clear_cache(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    fn require_key(query: &FeedQuery) -> Result<&str, CoreError> {
        query
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .ok_or(CoreError::ApiKeyRequired(
                "请先在设置中填写 Pexels API Key",
            ))
    }

    async fn get_json_with_backoff(
        &self,
        url: &str,
        api_key: &str,
    ) -> Result<PexelsResponse, CoreError> {
        let mut headers = HeaderMap::new();
        let val = HeaderValue::from_str(api_key)
            .map_err(|_| CoreError::ApiKeyRequired("Pexels API Key 格式无效"))?;
        headers.insert(AUTHORIZATION, val);

        for attempt in 0..=self.retry_policy.max_retries {
            let raw = self.net.get_raw(url, Some(headers.clone())).await?;
            if raw.status == StatusCode::TOO_MANY_REQUESTS {
                let retry_after = parse_retry_after_secs(&raw.headers);
                let delay = self.retry_policy.backoff_delay(attempt, retry_after);
                if attempt == self.retry_policy.max_retries {
                    return Err(CoreError::RateLimited {
                        retry_after_secs: delay.as_secs().max(1),
                    });
                }
                tokio::time::sleep(delay).await;
                continue;
            }
            if !raw.status.is_success() {
                let preview =
                    String::from_utf8_lossy(&raw.body[..raw.body.len().min(200)]).into_owned();
                return Err(CoreError::HttpStatus {
                    status: raw.status.as_u16(),
                    message: preview,
                });
            }
            return serde_json::from_slice(&raw.body).map_err(|e| CoreError::Decode(e.to_string()));
        }
        Err(CoreError::RateLimited {
            retry_after_secs: self.retry_policy.base_delay_secs,
        })
    }

    async fn fetch_inner(&self, query: &FeedQuery, force_search: bool) -> Result<FeedPage, CoreError> {
        let api_key = Self::require_key(query)?;
        let cache_key = query.cache_key("pexels");
        if let Some(mut cached) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&cache_key, Instant::now())
        {
            cached.from_cache = true;
            return Ok(cached);
        }

        let effective_kw = if !query.keyword.trim().is_empty() {
            Some(query.keyword.trim().to_string())
        } else {
            query
                .theme_tone
                .map(|t| t.effective_keyword("", "").to_string())
        };

        let needs_search = force_search
            || effective_kw.is_some()
            || query.color.is_some()
            || query.orientation == app_domain::OrientationFilter::Portrait;
        let url = if needs_search {
            let q = effective_kw.unwrap_or_else(|| "wallpaper".to_string());
            let mut u = format!(
                "{}/v1/search?query={}&per_page=24&page={}",
                self.base_url,
                encode_query_component(&q),
                query.page.max(1)
            );
            if let Some(orientation) = query.orientation.api_param() {
                u.push_str(&format!("&orientation={orientation}"));
            }
            if let Some(color) = query.color {
                u.push_str(&format!("&color={}", color.pexels_color()));
            }
            u
        } else {
            format!(
                "{}/v1/curated?per_page=24&page={}",
                self.base_url,
                query.page.max(1)
            )
        };

        let resp = self.get_json_with_backoff(&url, api_key).await?;
        let mut items: Vec<WallpaperItem> = resp
            .photos
            .into_iter()
            .filter(|p| query.orientation.matches_dims(p.width, p.height))
            .filter(|p| {
                (query.min_width == 0 || p.width >= query.min_width)
                    && (query.min_height == 0 || p.height >= query.min_height)
            })
            .map(|p| {
                let thumb = if !p.src.large.is_empty() {
                    p.src.large
                } else {
                    p.src.large2x.clone()
                };
                let full = if !p.src.original.is_empty() {
                    p.src.original
                } else {
                    p.src.large2x
                };
                let ext = infer_ext_from_url(&full).unwrap_or("jpg").to_string();
                let title = if !p.alt.trim().is_empty() {
                    p.alt.trim().to_string()
                } else {
                    format!("Pexels #{}", p.id)
                };
                WallpaperItem {
                    key: format!("pexels:{}", p.id),
                    provider_id: "pexels".to_string(),
                    id: p.id.to_string(),
                    title,
                    width: p.width,
                    height: p.height,
                    thumb_url: thumb,
                    full_url: full,
                    fallback_full_url: None,
                    page_url: p.url,
                    local_path: None,
                    category: Some("Pexels".to_string()),
                    file_ext: ext,
                    author_name: (!p.photographer.trim().is_empty())
                        .then(|| p.photographer.trim().to_string()),
                    author_url: (!p.photographer_url.trim().is_empty())
                        .then(|| p.photographer_url.trim().to_string()),
                    download_location: None,
                }
            })
            .collect();

        // Remove duplicates by key.
        let mut seen = std::collections::HashSet::new();
        items.retain(|i| seen.insert(i.key.clone()));

        let feed = FeedPage {
            items,
            page: resp.page,
            has_more: resp.next_page.is_some(),
            from_cache: false,
        };
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(cache_key, feed.clone(), Instant::now());
        Ok(feed)
    }
}

impl WallpaperProvider for PexelsProvider {
    fn id(&self) -> &'static str {
        "pexels"
    }

    fn name(&self) -> &'static str {
        "Pexels"
    }

    fn fetch_featured(&self, query: &FeedQuery) -> BoxFuture<'_, Result<FeedPage, CoreError>> {
        let q = query.clone();
        Box::pin(async move { self.fetch_inner(&q, false).await })
    }

    fn search(&self, query: &FeedQuery) -> BoxFuture<'_, Result<FeedPage, CoreError>> {
        let q = query.clone();
        Box::pin(async move { self.fetch_inner(&q, true).await })
    }

    fn resolve_download_url(
        &self,
        item: &WallpaperItem,
    ) -> BoxFuture<'_, Result<DownloadSource, CoreError>> {
        let item = item.clone();
        Box::pin(async move {
            Ok(DownloadSource {
                primary_url: item.full_url,
                fallback_url: None,
                local_path: None,
                ext: item.file_ext,
            })
        })
    }
}
