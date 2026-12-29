use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_domain::{KonachanSorting, OrientationFilter};
use reqwest::StatusCode;
use serde::Deserialize;

use crate::CoreError;
use crate::http::NetRuntime;
use crate::model::{DownloadSource, FeedPage, FeedQuery, WallpaperItem, infer_ext_from_url};
use crate::provider::{BoxFuture, WallpaperProvider, encode_query_component};
use crate::rate_limit::{RetryPolicy, TokenBucket, TtlCache, parse_retry_after_secs};

const DEFAULT_KONACHAN_BASE_URL: &str = "https://konachan.net";
const CACHE_TTL: Duration = Duration::from_secs(7 * 60);
const PAGE_LIMIT: usize = 40;
const MAX_USER_TAGS: usize = 2;

#[derive(Debug, Deserialize)]
struct KonachanPost {
    id: u64,
    #[serde(default)]
    tags: Option<String>,
    #[serde(default)]
    file_ext: Option<String>,
    #[serde(default)]
    file_url: Option<String>,
    #[serde(default)]
    preview_url: Option<String>,
    #[serde(default)]
    sample_url: Option<String>,
    #[serde(default)]
    jpeg_url: Option<String>,
    #[serde(default)]
    rating: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    is_held: bool,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
}

fn normalize_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else {
        trimmed.to_string()
    }
}

fn sanitize_user_tags(keyword: &str) -> Vec<String> {
    keyword
        .split_whitespace()
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| {
            let core = t.trim_start_matches(['-', '~']);
            !core.is_empty()
                && t.bytes().all(|b| b.is_ascii_graphic())
                && !core.starts_with("rating:")
                && !core.starts_with("order:")
                && !core.starts_with("width:")
                && !core.starts_with("height:")
                && !core.starts_with("status:")
                && !core.starts_with("is:")
                && !core.starts_with("held:")
                && !core.starts_with("deleted:")
        })
        .take(MAX_USER_TAGS)
        .collect()
}

fn format_title(id: u64, tags: &str) -> String {
    let summary: Vec<String> = tags
        .split_whitespace()
        .filter(|t| {
            !t.is_empty()
                && !matches!(
                    *t,
                    "highres" | "absurdres" | "tagme" | "third-party_edit" | "watermark"
                )
        })
        .take(3)
        .map(|t| t.replace('_', " "))
        .collect();
    if summary.is_empty() {
        format!("Konachan #{id}")
    } else {
        summary.join(" · ")
    }
}

/// Strictly SFW anime wallpaper provider backed by `konachan.net` (Moebooru JSON API).
#[derive(Clone)]
pub struct KonachanProvider {
    net: NetRuntime,
    base_url: String,
    bucket: Arc<Mutex<TokenBucket>>,
    cache: Arc<Mutex<TtlCache<FeedPage>>>,
    retry_policy: RetryPolicy,
}

impl KonachanProvider {
    pub fn new(net: NetRuntime) -> Self {
        Self::with_base_url(net, DEFAULT_KONACHAN_BASE_URL, RetryPolicy::default())
    }

    pub fn with_base_url(
        net: NetRuntime,
        base_url: impl Into<String>,
        retry_policy: RetryPolicy,
    ) -> Self {
        Self {
            net,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            // Polite pacing: burst 2, refill 1 req/sec (60 req/min).
            bucket: Arc::new(Mutex::new(TokenBucket::new(2, 60, Instant::now()))),
            cache: Arc::new(Mutex::new(TtlCache::new(32, CACHE_TTL))),
            retry_policy,
        }
    }

    pub fn clear_cache(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    pub fn build_posts_url(&self, query: &FeedQuery) -> String {
        let mut tags = vec!["rating:safe".to_string(), query.konachan_sorting.as_tag().to_string()];
        let user_tags = sanitize_user_tags(&query.keyword);
        if user_tags.is_empty()
            && query.min_width > 0
            && query.min_height > 0
            && query.orientation != OrientationFilter::Any
        {
            let (long, short) = (
                query.min_width.max(query.min_height),
                query.min_width.min(query.min_height),
            );
            let (req_w, req_h) = match query.orientation {
                OrientationFilter::Portrait => (short, long),
                OrientationFilter::Landscape | OrientationFilter::Any => (long, short),
            };
            tags.push(format!("width:>={req_w}"));
            tags.push(format!("height:>={req_h}"));
        } else {
            tags.extend(user_tags);
        }
        let encoded_tags = encode_query_component(&tags.join(" "));
        format!(
            "{}/post.json?limit={PAGE_LIMIT}&page={}&tags={encoded_tags}",
            self.base_url,
            query.page.max(1)
        )
    }

    async fn acquire_token(&self) {
        let wait = self
            .bucket
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .try_acquire(Instant::now());
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
            let _ = self
                .bucket
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .try_acquire(Instant::now());
        }
    }

    async fn get_posts_with_backoff(&self, url: &str) -> Result<Vec<KonachanPost>, CoreError> {
        for attempt in 0..=self.retry_policy.max_retries {
            self.acquire_token().await;
            let raw = self.net.get_raw(url, None).await?;
            if raw.status == StatusCode::TOO_MANY_REQUESTS {
                let retry_after = parse_retry_after_secs(&raw.headers);
                let delay = self.retry_policy.backoff_delay(attempt, retry_after);
                tracing::warn!(
                    attempt,
                    delay_secs = delay.as_secs(),
                    "Konachan 429 rate limited; backing off"
                );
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

    async fn fetch_inner(&self, query: &FeedQuery) -> Result<FeedPage, CoreError> {
        let use_cache = query.konachan_sorting != KonachanSorting::Random;
        let cache_key = query.cache_key("konachan");
        if use_cache
            && let Some(mut cached) = self
                .cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&cache_key, Instant::now())
        {
            cached.from_cache = true;
            return Ok(cached);
        }

        let url = self.build_posts_url(query);
        let posts = self.get_posts_with_backoff(&url).await?;
        let raw_len = posts.len();
        let mut seen = HashSet::new();
        let items: Vec<WallpaperItem> = posts
            .into_iter()
            .filter(|p| {
                p.rating.as_deref() == Some("s")
                    && !p.is_held
                    && p.status.as_deref().is_none_or(|s| s.is_empty() || s == "active")
                    && p.width > 0
                    && p.height > 0
            })
            .filter(|p| query.orientation.matches_dims(p.width, p.height))
            .filter(|p| {
                query
                    .orientation
                    .matches_min_dims(p.width, p.height, query.min_width, query.min_height)
            })
            .filter_map(|p| {
                let full_url = normalize_url(p.file_url.as_deref().unwrap_or(""));
                if full_url.is_empty() {
                    return None;
                }
                let jpeg_url = normalize_url(p.jpeg_url.as_deref().unwrap_or(""));
                let sample_url = normalize_url(p.sample_url.as_deref().unwrap_or(""));
                let preview_url = normalize_url(p.preview_url.as_deref().unwrap_or(""));
                let thumb_url = if !sample_url.is_empty() {
                    sample_url
                } else if !jpeg_url.is_empty() {
                    jpeg_url.clone()
                } else {
                    preview_url
                };
                if thumb_url.is_empty() {
                    return None;
                }
                let fallback_full_url =
                    (!jpeg_url.is_empty() && jpeg_url != full_url).then_some(jpeg_url);
                let ext = match p
                    .file_ext
                    .as_deref()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "png" => "png",
                    "webp" => "webp",
                    "jpg" | "jpeg" => "jpg",
                    _ => infer_ext_from_url(&full_url).unwrap_or("jpg"),
                }
                .to_string();
                let key = format!("konachan:{}", p.id);
                if !seen.insert(key.clone()) {
                    return None;
                }
                Some(WallpaperItem {
                    key,
                    provider_id: "konachan".to_string(),
                    id: p.id.to_string(),
                    title: format_title(p.id, p.tags.as_deref().unwrap_or("")),
                    width: p.width,
                    height: p.height,
                    thumb_url,
                    full_url,
                    fallback_full_url,
                    page_url: format!("{}/post/show/{}", self.base_url, p.id),
                    local_path: None,
                    category: Some("Konachan".to_string()),
                    file_ext: ext,
                    author_name: None,
                    author_url: None,
                    download_location: None,
                })
            })
            .collect();

        let feed = FeedPage {
            items,
            page: query.page.max(1),
            has_more: raw_len >= PAGE_LIMIT,
            from_cache: false,
        };
        if use_cache {
            self.cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(cache_key, feed.clone(), Instant::now());
        }
        Ok(feed)
    }
}

impl WallpaperProvider for KonachanProvider {
    fn id(&self) -> &'static str {
        "konachan"
    }

    fn name(&self) -> &'static str {
        "Konachan"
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
                ext: item.file_ext,
            })
        })
    }
}
