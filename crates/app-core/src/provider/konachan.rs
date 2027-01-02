use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_domain::{KonachanSorting, OrientationFilter};
use serde::Deserialize;

use crate::CoreError;
use crate::http::NetRuntime;
use crate::model::{FeedPage, FeedQuery, WallpaperItem, infer_ext_from_url, normalize_image_ext};
use crate::provider::{
    BoxFuture, WallpaperProvider, encode_query_component, get_cached_feed, put_cached_feed,
};
use crate::rate_limit::{RetryPolicy, TokenBucket, TtlCache};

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

fn has_prefix_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

fn sanitize_user_tags(keyword: &str) -> Vec<String> {
    keyword
        .split_whitespace()
        .filter(|t| {
            let core = t.trim_start_matches(['-', '~']);
            !core.is_empty()
                && t.bytes().all(|b| b.is_ascii_graphic())
                && !has_prefix_ignore_ascii_case(core, "rating:")
                && !has_prefix_ignore_ascii_case(core, "order:")
                && !has_prefix_ignore_ascii_case(core, "width:")
                && !has_prefix_ignore_ascii_case(core, "height:")
                && !has_prefix_ignore_ascii_case(core, "status:")
                && !has_prefix_ignore_ascii_case(core, "is:")
                && !has_prefix_ignore_ascii_case(core, "held:")
                && !has_prefix_ignore_ascii_case(core, "deleted:")
        })
        .take(MAX_USER_TAGS)
        .map(str::to_ascii_lowercase)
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
        crate::lock_unpoisoned(&self.cache).clear();
    }

    pub fn build_posts_url(&self, query: &FeedQuery) -> String {
        let mut tags = vec![
            "rating:safe".to_string(),
            query.konachan_sorting.as_tag().to_string(),
        ];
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

    async fn get_posts_with_backoff(&self, url: &str) -> Result<Vec<KonachanPost>, CoreError> {
        crate::provider::fetch_json_with_backoff(
            &self.net,
            url,
            None,
            Some(&self.bucket),
            self.retry_policy,
        )
        .await
    }

    async fn fetch_inner(&self, query: &FeedQuery) -> Result<FeedPage, CoreError> {
        let use_cache = query.konachan_sorting != KonachanSorting::Random;
        let cache_key = query.cache_key("konachan");
        if use_cache && let Some(cached) = get_cached_feed(&self.cache, &cache_key) {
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
                    && p.status
                        .as_deref()
                        .is_none_or(|s| s.is_empty() || s == "active")
                    && p.width > 0
                    && p.height > 0
            })
            .filter(|p| crate::provider::matches_query_dims(query, p.width, p.height))
            .filter(|p| seen.insert(p.id))
            .filter_map(|p| {
                let raw_full = p.file_url.as_deref().unwrap_or("").trim();
                if raw_full.is_empty() {
                    return None;
                }
                let full_url = normalize_url(raw_full);
                let raw_sample = p.sample_url.as_deref().unwrap_or("").trim();
                let raw_jpeg = p.jpeg_url.as_deref().unwrap_or("").trim();
                let raw_preview = p.preview_url.as_deref().unwrap_or("").trim();
                let jpeg_url = (!raw_jpeg.is_empty()).then(|| normalize_url(raw_jpeg));
                let thumb_url = if !raw_sample.is_empty() {
                    normalize_url(raw_sample)
                } else if let Some(ref jpeg) = jpeg_url {
                    jpeg.clone()
                } else if !raw_preview.is_empty() {
                    normalize_url(raw_preview)
                } else {
                    return None;
                };
                let fallback_full_url = jpeg_url.filter(|u| u != &full_url);
                let ext = p
                    .file_ext
                    .as_deref()
                    .and_then(normalize_image_ext)
                    .or_else(|| infer_ext_from_url(&full_url))
                    .unwrap_or("jpg")
                    .to_string();
                Some(WallpaperItem {
                    key: format!("konachan:{}", p.id),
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
            put_cached_feed(&self.cache, cache_key, &feed);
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
}
