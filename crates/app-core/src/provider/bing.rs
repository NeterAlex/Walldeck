use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::http::NetRuntime;
use crate::model::{DownloadSource, FeedPage, FeedQuery, WallpaperItem};
use crate::provider::{BoxFuture, WallpaperProvider};
use crate::rate_limit::TtlCache;
use crate::CoreError;

const DEFAULT_BING_BASE_URL: &str = "https://www.bing.com";
const CACHE_TTL: Duration = Duration::from_secs(7 * 60);

#[derive(Debug, Deserialize)]
struct BingArchiveResponse {
    images: Vec<BingImage>,
}

#[derive(Debug, Deserialize)]
struct BingImage {
    startdate: String,
    hsh: String,
    url: String,
    urlbase: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    copyright: String,
    #[serde(default)]
    copyrightlink: String,
}

#[derive(Clone)]
pub struct BingProvider {
    net: NetRuntime,
    base_url: String,
    market: String,
    cache: Arc<Mutex<TtlCache<FeedPage>>>,
}

impl BingProvider {
    pub fn new(net: NetRuntime) -> Self {
        Self::with_base_url(net, DEFAULT_BING_BASE_URL, "zh-CN")
    }

    pub fn with_base_url(
        net: NetRuntime,
        base_url: impl Into<String>,
        market: impl Into<String>,
    ) -> Self {
        Self {
            net,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            market: market.into(),
            cache: Arc::new(Mutex::new(TtlCache::new(16, CACHE_TTL))),
        }
    }

    pub fn clear_cache(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    fn build_item(&self, img: BingImage) -> WallpaperItem {
        let base = &self.base_url;
        let uhd_url = format!(
            "{base}{}_UHD.jpg&rf=LaDigue_UHD.jpg&pid=hp&w=3840&h=2160",
            img.urlbase
        );
        let fallback_url = if img.urlbase.is_empty() {
            format!("{base}{}", img.url)
        } else {
            format!("{base}{}_1920x1080.jpg", img.urlbase)
        };
        let thumb_url = if img.urlbase.is_empty() {
            fallback_url.clone()
        } else {
            format!("{base}{}_UHD.jpg&pid=hp&w=640&h=360", img.urlbase)
        };
        let title = if !img.title.trim().is_empty() {
            img.title.trim().to_string()
        } else {
            img.copyright
                .split('(')
                .next()
                .unwrap_or("Bing 每日壁纸")
                .trim()
                .to_string()
        };
        let id = format!("{}_{}", img.startdate, &img.hsh[..img.hsh.len().min(8)]);
        WallpaperItem {
            key: format!("bing:{id}"),
            provider_id: "bing".to_string(),
            id,
            title,
            width: 3840,
            height: 2160,
            thumb_url,
            full_url: uhd_url,
            fallback_full_url: Some(fallback_url),
            page_url: img.copyrightlink,
            local_path: None,
            category: Some("Bing 每日".to_string()),
            file_ext: "jpg".to_string(),
            author_name: None,
            author_url: None,
            download_location: None,
        }
    }

    async fn fetch_inner(&self, query: &FeedQuery) -> Result<FeedPage, CoreError> {
        let page = query.page.max(1);
        let cache_key = query.cache_key("bing");
        if let Some(mut cached) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&cache_key, Instant::now())
        {
            cached.from_cache = true;
            return Ok(cached);
        }

        let idx = if page <= 1 { 0 } else { 7 };
        let url = format!(
            "{}/HPImageArchive.aspx?format=js&idx={idx}&n=8&mkt={}",
            self.base_url, self.market
        );
        let resp: BingArchiveResponse = self.net.get_json(&url, None).await?;
        let kw = query.keyword.trim().to_ascii_lowercase();
        let mut items: Vec<WallpaperItem> = resp
            .images
            .into_iter()
            .map(|img| self.build_item(img))
            .filter(|item| kw.is_empty() || item.title.to_ascii_lowercase().contains(&kw))
            .collect();

        // Deduplicate by key while preserving order.
        let mut seen = std::collections::HashSet::new();
        items.retain(|i| seen.insert(i.key.clone()));

        let feed = FeedPage {
            items,
            page,
            has_more: page == 1,
            from_cache: false,
        };
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(cache_key, feed.clone(), Instant::now());
        Ok(feed)
    }
}

impl WallpaperProvider for BingProvider {
    fn id(&self) -> &'static str {
        "bing"
    }

    fn name(&self) -> &'static str {
        "Bing 每日"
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
