use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::StatusCode;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue};
use serde::Deserialize;

use crate::CoreError;
use crate::http::NetRuntime;
use crate::model::{DownloadSource, FeedPage, FeedQuery, WallpaperItem};
use crate::provider::{BoxFuture, WallpaperProvider, encode_query_component};
use crate::rate_limit::{RetryPolicy, TtlCache, parse_retry_after_secs};

const DEFAULT_UNSPLASH_BASE_URL: &str = "https://api.unsplash.com";
const CACHE_TTL: Duration = Duration::from_secs(7 * 60);
const UTM_QUERY: &str = "utm_source=walldeck&utm_medium=referral";

#[derive(Debug, Deserialize)]
struct UnsplashSearchResponse {
    total_pages: u32,
    results: Vec<UnsplashPhoto>,
}

#[derive(Debug, Deserialize)]
struct UnsplashPhoto {
    id: String,
    width: u32,
    height: u32,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    alt_description: Option<String>,
    urls: UnsplashUrls,
    links: UnsplashLinks,
    user: UnsplashUser,
}

#[derive(Debug, Deserialize)]
struct UnsplashUrls {
    #[serde(default)]
    raw: String,
    #[serde(default)]
    full: String,
    #[serde(default)]
    regular: String,
    #[serde(default)]
    small: String,
}

#[derive(Debug, Deserialize)]
struct UnsplashLinks {
    #[serde(default)]
    html: String,
    #[serde(default)]
    download_location: String,
}

#[derive(Debug, Deserialize)]
struct UnsplashUser {
    #[serde(default)]
    name: String,
    links: UnsplashUserLinks,
}

#[derive(Debug, Deserialize)]
struct UnsplashUserLinks {
    #[serde(default)]
    html: String,
}

fn with_unsplash_utm(url: &str) -> String {
    if url.is_empty() || url.contains("utm_source=") {
        return url.to_string();
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}{UTM_QUERY}")
}

#[derive(Clone)]
pub struct UnsplashProvider {
    net: NetRuntime,
    base_url: String,
    cache: Arc<Mutex<TtlCache<FeedPage>>>,
    retry_policy: RetryPolicy,
}

impl UnsplashProvider {
    pub fn new(net: NetRuntime) -> Self {
        Self::with_base_url(net, DEFAULT_UNSPLASH_BASE_URL, RetryPolicy::default())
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
                "请先在设置中填写 Unsplash Access Key",
            ))
    }

    fn auth_headers(api_key: &str) -> Result<HeaderMap, CoreError> {
        let mut headers = HeaderMap::new();
        let val = HeaderValue::from_str(&format!("Client-ID {api_key}"))
            .map_err(|_| CoreError::ApiKeyRequired("Unsplash Access Key 格式无效"))?;
        headers.insert(AUTHORIZATION, val);
        Ok(headers)
    }

    async fn get_bytes_with_backoff(&self, url: &str, api_key: &str) -> Result<Vec<u8>, CoreError> {
        let headers = Self::auth_headers(api_key)?;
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
            return Ok(raw.body);
        }
        Err(CoreError::RateLimited {
            retry_after_secs: self.retry_policy.base_delay_secs,
        })
    }

    /// Triggers Unsplash's mandatory download-tracking endpoint (`links.download_location`)
    /// per API guidelines when a wallpaper is actually downloaded/applied.
    pub async fn trigger_download_event(
        &self,
        download_location: &str,
        api_key: &str,
    ) -> Result<(), CoreError> {
        let url = download_location.trim();
        let key = api_key.trim();
        if url.is_empty() || key.is_empty() {
            return Ok(());
        }
        let headers = Self::auth_headers(key)?;
        let raw = self.net.get_raw(url, Some(headers)).await?;
        if !raw.status.is_success() {
            tracing::warn!(
                status = raw.status.as_u16(),
                url = %url,
                "Unsplash download event tracking returned non-success status"
            );
        } else {
            tracing::debug!(url = %url, "Unsplash download event reported");
        }
        Ok(())
    }

    fn map_photos(photos: Vec<UnsplashPhoto>, query: &FeedQuery) -> Vec<WallpaperItem> {
        photos
            .into_iter()
            .filter(|p| query.orientation.matches_dims(p.width, p.height))
            .filter(|p| {
                (query.min_width == 0 || p.width >= query.min_width)
                    && (query.min_height == 0 || p.height >= query.min_height)
            })
            .map(|p| {
                let title = p
                    .description
                    .or(p.alt_description)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("Unsplash #{}", p.id));
                let thumb = if !p.urls.regular.is_empty() {
                    p.urls.regular
                } else {
                    p.urls.small
                };
                let full = if !p.urls.full.is_empty() {
                    p.urls.full
                } else {
                    p.urls.raw
                };
                WallpaperItem {
                    key: format!("unsplash:{}", p.id),
                    provider_id: "unsplash".to_string(),
                    id: p.id,
                    title,
                    width: p.width,
                    height: p.height,
                    thumb_url: thumb,
                    full_url: full,
                    fallback_full_url: None,
                    page_url: with_unsplash_utm(&p.links.html),
                    local_path: None,
                    category: Some("Unsplash".to_string()),
                    file_ext: "jpg".to_string(),
                    author_name: (!p.user.name.trim().is_empty())
                        .then(|| p.user.name.trim().to_string()),
                    author_url: (!p.user.links.html.trim().is_empty())
                        .then(|| with_unsplash_utm(&p.user.links.html)),
                    download_location: (!p.links.download_location.trim().is_empty())
                        .then(|| p.links.download_location.trim().to_string()),
                }
            })
            .collect()
    }

    async fn fetch_inner(&self, query: &FeedQuery, force_search: bool) -> Result<FeedPage, CoreError> {
        let api_key = Self::require_key(query)?;
        let cache_key = query.cache_key("unsplash");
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

        let page = query.page.max(1);
        let needs_search = force_search
            || effective_kw.is_some()
            || query.color.is_some()
            || query.orientation == app_domain::OrientationFilter::Portrait;
        let feed = if needs_search {
            let q = effective_kw.unwrap_or_else(|| "wallpaper".to_string());
            let mut url = format!(
                "{}/search/photos?query={}&per_page=24&page={page}&order_by={}",
                self.base_url,
                encode_query_component(&q),
                query.unsplash_order.as_api_param()
            );
            if let Some(orientation) = query.orientation.api_param() {
                url.push_str(&format!("&orientation={orientation}"));
            }
            if let Some(color) = query.color {
                url.push_str(&format!("&color={}", color.unsplash_color()));
            }
            let bytes = self.get_bytes_with_backoff(&url, api_key).await?;
            let resp: UnsplashSearchResponse =
                serde_json::from_slice(&bytes).map_err(|e| CoreError::Decode(e.to_string()))?;
            let items = Self::map_photos(resp.results, query);
            FeedPage {
                items,
                page,
                has_more: page < resp.total_pages,
                from_cache: false,
            }
        } else {
            let order = match query.unsplash_order {
                app_domain::UnsplashOrder::Latest => "latest",
                app_domain::UnsplashOrder::Relevant => "popular",
            };
            let url = format!("{}/photos?per_page=24&page={page}&order_by={order}", self.base_url);
            let bytes = self.get_bytes_with_backoff(&url, api_key).await?;
            let photos: Vec<UnsplashPhoto> =
                serde_json::from_slice(&bytes).map_err(|e| CoreError::Decode(e.to_string()))?;
            let has_more = !photos.is_empty();
            let items = Self::map_photos(photos, query);
            FeedPage {
                items,
                page,
                has_more,
                from_cache: false,
            }
        };

        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(cache_key, feed.clone(), Instant::now());
        Ok(feed)
    }
}

impl WallpaperProvider for UnsplashProvider {
    fn id(&self) -> &'static str {
        "unsplash"
    }

    fn name(&self) -> &'static str {
        "Unsplash"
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
