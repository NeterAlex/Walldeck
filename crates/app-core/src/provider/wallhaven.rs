use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::StatusCode;
use reqwest::header::{HeaderMap, HeaderValue};
use serde::Deserialize;

use crate::http::NetRuntime;
use crate::model::{DownloadSource, FeedPage, FeedQuery, WallpaperItem, infer_ext_from_url};
use crate::provider::{BoxFuture, WallpaperProvider, encode_query_component};
use crate::rate_limit::{RetryPolicy, TokenBucket, TtlCache, parse_retry_after_secs};
use crate::CoreError;

const DEFAULT_WALLHAVEN_BASE_URL: &str = "https://wallhaven.cc";
const CACHE_TTL: Duration = Duration::from_secs(7 * 60);

#[derive(Debug, Deserialize)]
struct WallhavenSearchResponse {
    data: Vec<WallhavenItem>,
    meta: WallhavenMeta,
}

#[derive(Debug, Deserialize)]
struct WallhavenMeta {
    current_page: u32,
    last_page: u32,
}

#[derive(Debug, Deserialize)]
struct WallhavenItem {
    id: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    dimension_x: u32,
    #[serde(default)]
    dimension_y: u32,
    #[serde(default)]
    file_type: String,
    path: String,
    thumbs: WallhavenThumbs,
}

#[derive(Debug, Deserialize)]
struct WallhavenThumbs {
    #[serde(default)]
    large: String,
    #[serde(default)]
    original: String,
}

#[derive(Debug, Deserialize)]
struct CollectionsResponse {
    data: Vec<CollectionInfo>,
}

#[derive(Debug, Deserialize)]
struct CollectionInfo {
    id: u64,
    #[serde(default)]
    count: u64,
}

#[derive(Clone)]
pub struct WallhavenProvider {
    net: NetRuntime,
    base_url: String,
    bucket: Arc<Mutex<TokenBucket>>,
    cache: Arc<Mutex<TtlCache<FeedPage>>>,
    retry_policy: RetryPolicy,
}

impl WallhavenProvider {
    pub fn new(net: NetRuntime) -> Self {
        Self::with_base_url(net, DEFAULT_WALLHAVEN_BASE_URL, RetryPolicy::default())
    }

    pub fn with_base_url(
        net: NetRuntime,
        base_url: impl Into<String>,
        retry_policy: RetryPolicy,
    ) -> Self {
        Self {
            net,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            bucket: Arc::new(Mutex::new(TokenBucket::wallhaven_default(Instant::now()))),
            cache: Arc::new(Mutex::new(TtlCache::new(32, CACHE_TTL))),
            retry_policy,
        }
    }

    pub fn clear_cache(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    pub fn build_search_url(&self, query: &FeedQuery) -> String {
        let has_key = query.api_key.as_deref().is_some_and(|k| !k.trim().is_empty());
        let purity = if has_key {
            query.purity.as_str()
        } else {
            // Strictly SFW when browsing without a BYOK API key.
            "100"
        };
        let categories = if query.categories.len() == 3
            && query
                .categories
                .bytes()
                .all(|byte| byte == b'0' || byte == b'1')
            && query.categories != "000"
        {
            query.categories.as_str()
        } else {
            "111"
        };
        let mut url = format!(
            "{}/api/v1/search?categories={categories}&purity={purity}&sorting={}&page={}",
            self.base_url,
            query.sorting.as_api_param(),
            query.page.max(1)
        );
        if query.min_width > 0 && query.min_height > 0 {
            url.push_str(&format!("&atleast={}x{}", query.min_width, query.min_height));
        }
        if let Some(ratio) = &query.ratio
            && !ratio.trim().is_empty()
        {
            url.push_str(&format!("&ratios={}", encode_query_component(ratio.trim())));
        }
        if let Some(color) = query.color {
            url.push_str(&format!("&colors={}", color.wallhaven_hex()));
        }
        let kw = query.keyword.trim();
        let tone_kw = if kw.is_empty() {
            query.theme_tone.map(|t| t.effective_keyword("", ""))
        } else {
            None
        };
        if !kw.is_empty() {
            url.push_str(&format!("&q={}", encode_query_component(kw)));
        } else if let Some(tk) = tone_kw {
            url.push_str(&format!("&q={}", encode_query_component(tk)));
        }
        if query.sorting == app_domain::WallhavenSorting::Toplist {
            url.push_str(&format!("&topRange={}", query.top_range.as_api_param()));
        }
        url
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

    async fn get_json_with_backoff<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        api_key: Option<&str>,
    ) -> Result<T, CoreError> {
        let mut headers = HeaderMap::new();
        if let Some(key) = api_key
            && !key.trim().is_empty()
            && let Ok(val) = HeaderValue::from_str(key.trim())
        {
            headers.insert("X-API-Key", val);
        }
        let extra = (!headers.is_empty()).then_some(headers);

        for attempt in 0..=self.retry_policy.max_retries {
            self.acquire_token().await;
            let raw = self.net.get_raw(url, extra.clone()).await?;
            if raw.status == StatusCode::TOO_MANY_REQUESTS {
                let retry_after = parse_retry_after_secs(&raw.headers);
                let delay = self.retry_policy.backoff_delay(attempt, retry_after);
                tracing::warn!(
                    attempt,
                    delay_secs = delay.as_secs(),
                    "Wallhaven 429 rate limited; backing off"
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

    async fn fetch_collections(
        &self,
        query: &FeedQuery,
        api_key: &str,
    ) -> Result<FeedPage, CoreError> {
        let username = query.keyword.trim();
        if username.is_empty() {
            return Err(CoreError::Decode(
                "Wallhaven 收藏夹接口需要用户名（/api/v1/collections/{username}/{id}），请在搜索框输入用户名后重试"
                    .to_string(),
            ));
        }
        let col_url = format!(
            "{}/api/v1/collections/{}",
            self.base_url,
            encode_query_component(username)
        );
        let cols: CollectionsResponse = self.get_json_with_backoff(&col_url, Some(api_key)).await?;
        let Some(first) = cols.data.into_iter().find(|c| c.count > 0) else {
            return Ok(FeedPage {
                items: Vec::new(),
                page: query.page.max(1),
                has_more: false,
                from_cache: false,
            });
        };
        let list_url = format!(
            "{}/api/v1/collections/{}/{}?page={}",
            self.base_url,
            encode_query_component(username),
            first.id,
            query.page.max(1)
        );
        let resp: WallhavenSearchResponse =
            self.get_json_with_backoff(&list_url, Some(api_key)).await?;
        Ok(self.map_response(resp, false))
    }

    fn map_response(&self, resp: WallhavenSearchResponse, from_cache: bool) -> FeedPage {
        let items = resp
            .data
            .into_iter()
            .map(|w| {
                let ext = if w.file_type.contains("png") {
                    "png".to_string()
                } else if w.file_type.contains("webp") {
                    "webp".to_string()
                } else {
                    infer_ext_from_url(&w.path).unwrap_or("jpg").to_string()
                };
                let thumb = if !w.thumbs.large.is_empty() {
                    w.thumbs.large
                } else {
                    w.thumbs.original
                };
                WallpaperItem {
                    key: format!("wallhaven:{}", w.id),
                    provider_id: "wallhaven".to_string(),
                    title: format!("Wallhaven #{}", w.id),
                    id: w.id,
                    width: w.dimension_x,
                    height: w.dimension_y,
                    thumb_url: thumb,
                    full_url: w.path,
                    fallback_full_url: None,
                    page_url: w.url,
                    local_path: None,
                    category: (!w.category.is_empty()).then_some(w.category),
                    file_ext: ext,
                    author_name: None,
                    author_url: None,
                    download_location: None,
                }
            })
            .collect();
        FeedPage {
            items,
            page: resp.meta.current_page,
            has_more: resp.meta.current_page < resp.meta.last_page,
            from_cache,
        }
    }

    async fn fetch_inner(&self, query: &FeedQuery) -> Result<FeedPage, CoreError> {
        let cache_key = query.cache_key("wallhaven");
        if let Some(mut cached) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&cache_key, Instant::now())
        {
            cached.from_cache = true;
            return Ok(cached);
        }

        let feed = if query.collections_only {
            let key = query
                .api_key
                .as_deref()
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .ok_or(CoreError::ApiKeyRequired("请先在设置中填写 Wallhaven API Key"))?;
            self.fetch_collections(query, key).await?
        } else {
            let url = self.build_search_url(query);
            let resp: WallhavenSearchResponse = self
                .get_json_with_backoff(&url, query.api_key.as_deref())
                .await?;
            self.map_response(resp, false)
        };

        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(cache_key, feed.clone(), Instant::now());
        Ok(feed)
    }
}

impl WallpaperProvider for WallhavenProvider {
    fn id(&self) -> &'static str {
        "wallhaven"
    }

    fn name(&self) -> &'static str {
        "Wallhaven"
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
                fallback_url: None,
                local_path: None,
                ext: item.file_ext,
            })
        })
    }
}
