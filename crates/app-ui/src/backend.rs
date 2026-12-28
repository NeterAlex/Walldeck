use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use app_core::{
    BingProvider, CacheStats, CoreError, DiskCache, EvictionReport, FeedPage, FeedQuery,
    LocalFolderProvider, NetRuntime, PexelsProvider, ProxyConfig, UnsplashProvider,
    WallhavenProvider, WallpaperItem, WallpaperProvider, mean_luminance_from_file,
};
use app_platform::{
    DesktopWallpaperClient, MonitorInfo, WallpaperFit, WallpaperTarget, open_url_in_browser,
    set_autostart,
};
use app_store::{AppConfig, WallpaperFitMode};

pub fn fit_mode_to_platform(fit: WallpaperFitMode) -> WallpaperFit {
    match fit {
        WallpaperFitMode::Fill => WallpaperFit::Fill,
        WallpaperFitMode::Fit => WallpaperFit::Fit,
        WallpaperFitMode::Center => WallpaperFit::Center,
        WallpaperFitMode::Span => WallpaperFit::Span,
    }
}

/// Abstraction over platform + network + disk operations so headless UI tests
/// can run deterministically without Win32 COM or live HTTP access.
pub trait AppBackend: Send + Sync + 'static {
    fn list_monitors(&self) -> Vec<MonitorInfo>;
    fn is_user_busy_fullscreen(&self) -> bool;
    fn fetch_bing(&self, query: &FeedQuery) -> Result<FeedPage, CoreError>;
    fn fetch_wallhaven(&self, query: &FeedQuery) -> Result<FeedPage, CoreError>;
    fn fetch_pexels(&self, query: &FeedQuery) -> Result<FeedPage, CoreError>;
    fn fetch_unsplash(&self, query: &FeedQuery) -> Result<FeedPage, CoreError>;
    fn fetch_local(&self, query: &FeedQuery) -> Result<FeedPage, CoreError>;
    fn set_local_folders(&self, folders: Vec<PathBuf>);
    fn ensure_thumbnail(&self, item: &WallpaperItem, limit_bytes: u64) -> Result<PathBuf, CoreError>;
    fn ensure_original(
        &self,
        item: &WallpaperItem,
        limit_bytes: u64,
        protected: &HashSet<PathBuf>,
    ) -> Result<PathBuf, CoreError>;
    fn apply_wallpaper(
        &self,
        target: WallpaperTarget,
        path: &Path,
        fit: WallpaperFitMode,
    ) -> Result<(), CoreError>;
    /// Hook executed after a wallpaper is applied (e.g. Unsplash download tracking).
    fn on_wallpaper_applied(&self, item: &WallpaperItem, config: &AppConfig);
    /// Fast Rec. 709 luminance probe (`0.0..=1.0`) for theme-linked wallpaper selection.
    fn probe_luminance(&self, item: &WallpaperItem, thumb_limit_bytes: u64) -> Option<f32>;
    fn cache_stats(&self, protected: &HashSet<PathBuf>) -> CacheStats;
    fn clear_cache(&self, protected: &HashSet<PathBuf>) -> (EvictionReport, EvictionReport);
    fn reload_proxy(&self, config: &AppConfig) -> Result<(), CoreError>;
    fn clear_feed_caches(&self);
    fn apply_autostart(&self, enabled: bool) -> Result<(), CoreError>;
    fn open_logs_dir(&self, logs_dir: &Path) -> Result<(), CoreError>;
    fn open_external_url(&self, url: &str) -> Result<(), CoreError>;
}

pub struct ProductionBackend {
    wallpaper: DesktopWallpaperClient,
    net: NetRuntime,
    bing: BingProvider,
    wallhaven: WallhavenProvider,
    pexels: PexelsProvider,
    unsplash: UnsplashProvider,
    local: LocalFolderProvider,
    disk_cache: DiskCache,
    monitors_cache: Mutex<Vec<MonitorInfo>>,
}

impl ProductionBackend {
    pub fn new(
        wallpaper: DesktopWallpaperClient,
        net: NetRuntime,
        disk_cache: DiskCache,
        initial_config: &AppConfig,
    ) -> Self {
        let monitors = wallpaper.list_active_monitors().unwrap_or_else(|err| {
            tracing::warn!(error = %err, "failed to enumerate monitors at startup");
            Vec::new()
        });
        let bing = BingProvider::new(net.clone());
        let wallhaven = WallhavenProvider::new(net.clone());
        let pexels = PexelsProvider::new(net.clone());
        let unsplash = UnsplashProvider::new(net.clone());
        let local = LocalFolderProvider::new(initial_config.local_folder_paths.clone());
        Self {
            wallpaper,
            net,
            bing,
            wallhaven,
            pexels,
            unsplash,
            local,
            disk_cache,
            monitors_cache: Mutex::new(monitors),
        }
    }

    pub fn refresh_monitors(&self) -> Vec<MonitorInfo> {
        match self.wallpaper.list_active_monitors() {
            Ok(list) => {
                *self.monitors_cache.lock().unwrap_or_else(|e| e.into_inner()) = list.clone();
                list
            }
            Err(err) => {
                tracing::warn!(error = %err, "failed to refresh monitors");
                self.monitors_cache
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone()
            }
        }
    }
}

impl AppBackend for ProductionBackend {
    fn list_monitors(&self) -> Vec<MonitorInfo> {
        self.refresh_monitors()
    }

    fn is_user_busy_fullscreen(&self) -> bool {
        self.wallpaper.is_user_busy_fullscreen().unwrap_or(false)
    }

    fn fetch_bing(&self, query: &FeedQuery) -> Result<FeedPage, CoreError> {
        let p = self.bing.clone();
        let q = query.clone();
        self.net.block_on(async move { p.fetch_featured(&q).await })?
    }

    fn fetch_wallhaven(&self, query: &FeedQuery) -> Result<FeedPage, CoreError> {
        let p = self.wallhaven.clone();
        let q = query.clone();
        self.net.block_on(async move { p.search(&q).await })?
    }

    fn fetch_pexels(&self, query: &FeedQuery) -> Result<FeedPage, CoreError> {
        let p = self.pexels.clone();
        let q = query.clone();
        self.net.block_on(async move { p.fetch_featured(&q).await })?
    }

    fn fetch_unsplash(&self, query: &FeedQuery) -> Result<FeedPage, CoreError> {
        let p = self.unsplash.clone();
        let q = query.clone();
        self.net.block_on(async move { p.fetch_featured(&q).await })?
    }

    fn fetch_local(&self, query: &FeedQuery) -> Result<FeedPage, CoreError> {
        let items = self.local.scan(query);
        Ok(FeedPage {
            items,
            page: 1,
            has_more: false,
            from_cache: false,
        })
    }

    fn set_local_folders(&self, folders: Vec<PathBuf>) {
        self.local.set_folders(folders);
    }

    fn ensure_thumbnail(&self, item: &WallpaperItem, limit_bytes: u64) -> Result<PathBuf, CoreError> {
        self.disk_cache
            .ensure_thumbnail(&self.net, item, limit_bytes)
    }

    fn ensure_original(
        &self,
        item: &WallpaperItem,
        limit_bytes: u64,
        protected: &HashSet<PathBuf>,
    ) -> Result<PathBuf, CoreError> {
        self.disk_cache
            .ensure_original(&self.net, item, limit_bytes, protected)
    }

    fn apply_wallpaper(
        &self,
        target: WallpaperTarget,
        path: &Path,
        fit: WallpaperFitMode,
    ) -> Result<(), CoreError> {
        self.wallpaper
            .set_wallpaper(target, path, fit_mode_to_platform(fit))?;
        Ok(())
    }

    fn on_wallpaper_applied(&self, item: &WallpaperItem, config: &AppConfig) {
        if item.provider_id == "unsplash"
            && let Some(url) = item.download_location.clone()
            && !config.unsplash_access_key.trim().is_empty()
        {
            let provider = self.unsplash.clone();
            let key = config.unsplash_access_key.trim().to_string();
            // Fire-and-log on the dedicated Tokio thread so UI never blocks.
            self.net.handle().spawn(async move {
                if let Err(err) = provider.trigger_download_event(&url, &key).await {
                    tracing::warn!(error = %err, "failed to report Unsplash download event");
                }
            });
        }
    }

    fn probe_luminance(&self, item: &WallpaperItem, thumb_limit_bytes: u64) -> Option<f32> {
        let thumb_path = self.ensure_thumbnail(item, thumb_limit_bytes).ok()?;
        mean_luminance_from_file(&thumb_path)
    }

    fn cache_stats(&self, protected: &HashSet<PathBuf>) -> CacheStats {
        self.disk_cache.stats(protected)
    }

    fn clear_cache(&self, protected: &HashSet<PathBuf>) -> (EvictionReport, EvictionReport) {
        (
            self.disk_cache.clear_thumbs(),
            self.disk_cache.clear_unprotected_originals(protected),
        )
    }

    fn reload_proxy(&self, config: &AppConfig) -> Result<(), CoreError> {
        let proxy = ProxyConfig::from_store(config.proxy_mode, &config.custom_proxy_url);
        self.net.reload_proxy(&proxy)?;
        self.clear_feed_caches();
        Ok(())
    }

    fn clear_feed_caches(&self) {
        self.bing.clear_cache();
        self.wallhaven.clear_cache();
        self.pexels.clear_cache();
        self.unsplash.clear_cache();
    }

    fn apply_autostart(&self, enabled: bool) -> Result<(), CoreError> {
        let exe = std::env::current_exe()?;
        set_autostart(enabled, &exe)?;
        Ok(())
    }

    fn open_logs_dir(&self, logs_dir: &Path) -> Result<(), CoreError> {
        app_store::open_logs_dir(logs_dir)?;
        Ok(())
    }

    fn open_external_url(&self, url: &str) -> Result<(), CoreError> {
        open_url_in_browser(url)?;
        Ok(())
    }
}

pub type SharedBackend = Arc<dyn AppBackend>;
