use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::CoreError;
use crate::http::NetRuntime;
use crate::model::{DownloadSource, FeedPage, FeedQuery, WallpaperItem, matches_all_terms};
use crate::provider::{BoxFuture, WallpaperProvider};
use crate::rate_limit::TtlCache;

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

#[derive(Debug, Clone)]
struct BingEntry {
    item: WallpaperItem,
    search_text: String,
}

#[derive(Clone)]
pub struct BingProvider {
    net: NetRuntime,
    base_url: String,
    market: String,
    cache: Arc<Mutex<TtlCache<Vec<BingEntry>>>>,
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

    fn build_entry(&self, img: BingImage) -> BingEntry {
        let base = &self.base_url;
        let urlbase = if img.urlbase.starts_with('/') && !img.urlbase.starts_with("//") {
            img.urlbase.as_str()
        } else {
            ""
        };
        let rel_url = if img.url.starts_with('/') && !img.url.starts_with("//") {
            img.url.as_str()
        } else {
            ""
        };
        let uhd_url = if !urlbase.is_empty() {
            format!("{base}{urlbase}_UHD.jpg&rf=LaDigue_UHD.jpg&pid=hp&w=3840&h=2160")
        } else {
            crate::provider::join_origin_relative(base, rel_url).unwrap_or_default()
        };
        let fallback_url = if urlbase.is_empty() {
            crate::provider::join_origin_relative(base, rel_url).unwrap_or_default()
        } else {
            format!("{base}{urlbase}_1920x1080.jpg")
        };
        let thumb_url = if urlbase.is_empty() {
            fallback_url.clone()
        } else {
            format!("{base}{urlbase}_UHD.jpg&pid=hp&w=640&h=360")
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
        let hsh_prefix: String = img.hsh.chars().take(8).collect();
        let id = format!("{}_{hsh_prefix}", img.startdate);
        BingEntry {
            item: WallpaperItem {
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
                category: Some("Bing".to_string()),
                file_ext: "jpg".to_string(),
                author_name: None,
                author_url: None,
                download_location: None,
            },
            search_text,
        }
    }

    async fn fetch_entries(&self, idx: u32) -> Result<(Vec<BingEntry>, bool), CoreError> {
        let cache_key = format!("idx={idx}");
        if let Some(cached) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&cache_key, Instant::now())
        {
            return Ok((cached, true));
        }

        let url = format!(
            "{}/HPImageArchive.aspx?format=js&idx={idx}&n=8&mkt={}",
            self.base_url, self.market
        );
        let resp: BingArchiveResponse = self.net.get_json(&url, None).await?;
        let mut seen = HashSet::new();
        let entries: Vec<BingEntry> = resp
            .images
            .into_iter()
            .map(|img| self.build_entry(img))
            .filter(|entry| seen.insert(entry.item.key.clone()))
            .collect();

        if !entries.is_empty() {
            self.cache.lock().unwrap_or_else(|e| e.into_inner()).insert(
                cache_key,
                entries.clone(),
                Instant::now(),
            );
        }
        Ok((entries, false))
    }

    async fn fetch_inner(&self, query: &FeedQuery) -> Result<FeedPage, CoreError> {
        let page = query.page.max(1);
        let idx = if page <= 1 { 0 } else { 7 };
        let (entries, from_cache) = self.fetch_entries(idx).await?;
        let items: Vec<WallpaperItem> = entries
            .into_iter()
            .filter(|entry| matches_all_terms(&entry.search_text, &query.keyword))
            .map(|entry| entry.item)
            .collect();

        Ok(FeedPage {
            items,
            page,
            has_more: page == 1,
            from_cache,
        })
    }
}

impl WallpaperProvider for BingProvider {
    fn id(&self) -> &'static str {
        "bing"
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
