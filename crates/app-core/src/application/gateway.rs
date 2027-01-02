use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use app_domain::{AppConfig, AppError, FeedSource, current_year_month};

use crate::http::{NetRuntime, ProxyConfig};
use crate::model::{FeedPage, FeedQuery, WallpaperItem as CoreWallpaperItem};
use crate::provider::bing_archive::extract_ohr_id;
use crate::provider::{
    BingArchiveProvider, BingProvider, KonachanProvider, LocalFolderProvider, PexelsProvider,
    UnsplashProvider, WallhavenProvider, WallpaperProvider,
};

pub(super) fn merge_unique_items(
    iter: impl IntoIterator<Item = CoreWallpaperItem>,
    mut key_fn: impl FnMut(&CoreWallpaperItem) -> String,
) -> Vec<CoreWallpaperItem> {
    let mut seen = HashSet::new();
    let mut merged = Vec::new();
    for item in iter {
        if seen.insert(key_fn(&item)) {
            merged.push(item);
        }
    }
    merged
}

pub trait FeedGateway: Send + Sync + 'static {
    fn fetch(&self, source: FeedSource, query: &FeedQuery) -> Result<FeedPage, AppError>;
    fn set_local_folders(&self, folders: Vec<PathBuf>);
    fn clear_caches(&self);
    fn reload_proxy(&self, proxy: &ProxyConfig) -> Result<(), AppError>;
    fn on_wallpaper_applied(&self, item: &CoreWallpaperItem, config: &AppConfig);
}

pub(super) struct ProviderGateway {
    net: NetRuntime,
    bing: BingProvider,
    bing_archive: BingArchiveProvider,
    wallhaven: WallhavenProvider,
    pexels: PexelsProvider,
    unsplash: UnsplashProvider,
    local: LocalFolderProvider,
    konachan: KonachanProvider,
    tracking_permits: Arc<tokio::sync::Semaphore>,
}

impl ProviderGateway {
    pub(super) fn new(net: NetRuntime, config: &AppConfig) -> Self {
        Self {
            bing: BingProvider::new(net.clone()),
            bing_archive: BingArchiveProvider::new(net.clone()),
            wallhaven: WallhavenProvider::new(net.clone()),
            pexels: PexelsProvider::new(net.clone()),
            unsplash: UnsplashProvider::new(net.clone()),
            konachan: KonachanProvider::new(net.clone()),
            local: LocalFolderProvider::new(config.local_folder_paths.clone()),
            tracking_permits: Arc::new(tokio::sync::Semaphore::new(4)),
            net,
        }
    }
}

impl FeedGateway for ProviderGateway {
    fn fetch(&self, source: FeedSource, query: &FeedQuery) -> Result<FeedPage, AppError> {
        let query = query.clone();
        match source {
            FeedSource::Bing => {
                let official = self.bing.clone();
                let Some((year, month)) = query.archive_year.zip(query.archive_month) else {
                    // Auto-rotation leaves year/month unset: stay strictly on official Bing.
                    return self
                        .net
                        .block_on(async move { official.fetch_featured(&query).await })?;
                };

                let max_ym = current_year_month();
                if (year, month) < max_ym {
                    let archive = self.bing_archive.clone();
                    return self
                        .net
                        .block_on(async move { archive.fetch_featured(&query).await })?;
                }

                // Current month: merge official Bing first for instant freshness, filling the
                // rest of the month from the archive (falling back cleanly if either fails).
                let archive = self.bing_archive.clone();
                let official_for_join = official.clone();
                let mut official_q = query.clone();
                official_q.page = 1;
                official_q.archive_year = None;
                official_q.archive_month = None;
                let (official_res, archive_res, query) = self.net.block_on(async move {
                    let (off, arch) = tokio::join!(
                        official_for_join.fetch_featured(&official_q),
                        archive.fetch_featured(&query)
                    );
                    (off, arch, query)
                })?;
                match (official_res, archive_res) {
                    (Ok(off_page), Ok(arch_page)) => {
                        let merged = merge_unique_items(
                            off_page.items.into_iter().chain(arch_page.items),
                            |item| {
                                extract_ohr_id(&item.full_url)
                                    .unwrap_or(&item.key)
                                    .to_string()
                            },
                        );
                        Ok(FeedPage {
                            items: merged,
                            page: 1,
                            has_more: arch_page.has_more,
                            from_cache: off_page.from_cache && arch_page.from_cache,
                        })
                    }
                    (Ok(off_page), Err(arch_err)) => {
                        tracing::warn!(
                            error = %arch_err,
                            "Bing archive unavailable for current month; falling back to official feed"
                        );
                        let mut p2_q = query;
                        p2_q.page = 2;
                        p2_q.archive_year = None;
                        p2_q.archive_month = None;
                        let (items, p2_from_cache) = if let Ok(Ok(p2)) = self
                            .net
                            .block_on(async move { official.fetch_featured(&p2_q).await })
                        {
                            let merged = merge_unique_items(
                                off_page.items.into_iter().chain(p2.items),
                                |item| item.key.clone(),
                            );
                            (merged, p2.from_cache)
                        } else {
                            (off_page.items, false)
                        };
                        Ok(FeedPage {
                            items,
                            page: 1,
                            has_more: true,
                            from_cache: off_page.from_cache && p2_from_cache,
                        })
                    }
                    (Err(off_err), Ok(arch_page)) => {
                        tracing::warn!(
                            error = %off_err,
                            "official Bing feed unavailable for current month; using archive"
                        );
                        Ok(arch_page)
                    }
                    (Err(off_err), Err(_)) => Err(off_err),
                }
            }
            FeedSource::Wallhaven => {
                let provider = self.wallhaven.clone();
                self.net
                    .block_on(async move { provider.search(&query).await })?
            }
            FeedSource::Pexels => {
                let provider = self.pexels.clone();
                self.net
                    .block_on(async move { provider.fetch_featured(&query).await })?
            }
            FeedSource::Unsplash => {
                let provider = self.unsplash.clone();
                self.net
                    .block_on(async move { provider.fetch_featured(&query).await })?
            }
            FeedSource::Konachan => {
                let provider = self.konachan.clone();
                self.net
                    .block_on(async move { provider.fetch_featured(&query).await })?
            }
            FeedSource::Local => Ok(FeedPage {
                items: self.local.scan(&query),
                page: 1,
                has_more: false,
                from_cache: false,
            }),
        }
    }

    fn set_local_folders(&self, folders: Vec<PathBuf>) {
        self.local.set_folders(folders);
    }

    fn clear_caches(&self) {
        self.bing.clear_cache();
        self.bing_archive.clear_cache();
        self.wallhaven.clear_cache();
        self.pexels.clear_cache();
        self.unsplash.clear_cache();
        self.konachan.clear_cache();
    }

    fn reload_proxy(&self, proxy: &ProxyConfig) -> Result<(), AppError> {
        self.net.reload_proxy(proxy)
    }

    fn on_wallpaper_applied(&self, item: &CoreWallpaperItem, config: &AppConfig) {
        if item.provider_id == "unsplash"
            && let Some(url) = item.download_location.clone()
            && !config.unsplash_access_key.trim().is_empty()
        {
            let provider = self.unsplash.clone();
            let key = config.unsplash_access_key.trim().to_string();
            let permits = self.tracking_permits.clone();
            self.net.handle().spawn(async move {
                let Ok(_permit) = permits.acquire_owned().await else {
                    return;
                };
                if let Err(error) = provider.trigger_download_event(&url, &key).await {
                    tracing::warn!(%error, "failed to report Unsplash download event");
                }
            });
        }
    }
}
