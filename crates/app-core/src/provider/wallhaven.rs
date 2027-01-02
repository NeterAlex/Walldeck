use std::fmt::Write as _;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::header::HeaderName;
use serde::Deserialize;

use crate::CoreError;
use crate::http::NetRuntime;
use crate::model::{FeedPage, FeedQuery, WallpaperItem, infer_ext_from_url};
use crate::provider::{
    BoxFuture, WallpaperProvider, encode_query_component, get_cached_feed, put_cached_feed,
    require_api_key, sensitive_header,
};
use crate::rate_limit::{RetryPolicy, TokenBucket, TtlCache};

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
        crate::lock_unpoisoned(&self.cache).clear();
    }

    pub fn build_search_url(&self, query: &FeedQuery) -> String {
        let has_key = query
            .api_key
            .as_deref()
            .is_some_and(|k| !k.trim().is_empty());
        let purity = if has_key && app_domain::is_valid_wallhaven_bitstring(&query.purity) {
            query.purity.as_str()
        } else {
            // Strictly SFW when browsing without a BYOK API key or on invalid purity input.
            "100"
        };
        let categories = if app_domain::is_valid_wallhaven_bitstring(&query.categories) {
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
            let _ = write!(url, "&atleast={}x{}", query.min_width, query.min_height);
        }
        if let Some(ratio) = &query.ratio
            && !ratio.trim().is_empty()
        {
            let _ = write!(url, "&ratios={}", encode_query_component(ratio.trim()));
        }
        if let Some(color) = query.color {
            let _ = write!(url, "&colors={}", color.wallhaven_hex());
        }
        let kw = query.keyword.trim();
        let tone_kw = if kw.is_empty() {
            query
                .theme_tone
                .map(|t| crate::theme_sync::effective_theme_keyword(t, "", ""))
        } else {
            None
        };
        if !kw.is_empty() {
            let _ = write!(url, "&q={}", encode_query_component(kw));
        } else if let Some(tk) = tone_kw {
            let _ = write!(url, "&q={}", encode_query_component(tk));
        }
        if query.sorting == app_domain::WallhavenSorting::Toplist {
            let _ = write!(url, "&topRange={}", query.top_range.as_api_param());
        }
        url
    }

    async fn get_json_with_backoff<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        api_key: Option<&str>,
    ) -> Result<T, CoreError> {
        let extra = match api_key.map(str::trim).filter(|k| !k.is_empty()) {
            Some(key) => Some(sensitive_header(
                HeaderName::from_static("x-api-key"),
                key,
                "Wallhaven API Key 格式无效",
            )?),
            None => None,
        };
        crate::provider::fetch_json_with_backoff(
            &self.net,
            url,
            extra,
            Some(&self.bucket),
            self.retry_policy,
        )
        .await
    }

    async fn fetch_collections(
        &self,
        query: &FeedQuery,
        api_key: &str,
    ) -> Result<FeedPage, CoreError> {
        let Some(encoded_user) = crate::provider::encode_path_segment(&query.keyword) else {
            return Err(CoreError::Decode(
                "Wallhaven 收藏夹接口需要有效的用户名（/api/v1/collections/{username}/{id}），请在搜索框输入用户名后重试"
                    .to_string(),
            ));
        };
        let col_url = format!("{}/api/v1/collections/{encoded_user}", self.base_url);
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
            "{}/api/v1/collections/{encoded_user}/{}?page={}",
            self.base_url,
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
        if let Some(cached) = get_cached_feed(&self.cache, &cache_key) {
            return Ok(cached);
        }

        let feed = if query.collections_only {
            let key = require_api_key(query, "请先在设置中填写 Wallhaven API Key")?;
            self.fetch_collections(query, key).await?
        } else {
            let url = self.build_search_url(query);
            let resp: WallhavenSearchResponse = self
                .get_json_with_backoff(&url, query.api_key.as_deref())
                .await?;
            self.map_response(resp, false)
        };

        put_cached_feed(&self.cache, cache_key, &feed);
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
}
