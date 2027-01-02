use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use app_domain::{
    AppConfig, AppError, AppPaths, AppState, ConfigRepository, FeedSource, HistoryRecord,
    LockScreenOutcome, MonitorInfo, RotationSource, StateRepository, SystemActions, ThemeTone,
    WallpaperEntry, WallpaperFitMode, WallpaperPlatform, WallpaperTarget, current_year_month,
    now_epoch_secs,
};

use crate::cache::{
    CacheStats, DiskCache, EvictionReport, cleanup_old_lock_screen_files, stage_lock_screen_image,
};
use crate::http::{NetRuntime, ProxyConfig};
use crate::model::{FeedPage, FeedQuery, WallpaperItem as CoreWallpaperItem};
use crate::provider::bing_archive::extract_ohr_id;
use crate::provider::{
    BingArchiveProvider, BingProvider, KonachanProvider, LocalFolderProvider, PexelsProvider,
    UnsplashProvider, WallhavenProvider, WallpaperProvider,
};
use crate::{
    RotationScheduler, lock_unpoisoned, mean_luminance_from_file, pick_candidate_for_tone,
    pick_next_candidate,
};

fn merge_unique_items(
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

#[derive(Debug, Clone)]
pub struct ServiceSnapshot {
    pub paths: AppPaths,
    pub config: AppConfig,
    pub state: AppState,
    pub monitors: Vec<MonitorInfo>,
    pub scheduler: RotationScheduler,
    pub rotation_cursor: usize,
}

/// Lightweight snapshot containing only the fields rendered by the system tray menu.
#[derive(Debug, Clone)]
pub struct TraySummary {
    pub paused: bool,
    pub current_title: Option<String>,
    pub current_favorited: bool,
    pub has_prev: bool,
    pub has_current: bool,
    pub hotkeys_enabled: bool,
}

#[derive(Debug, Clone)]
pub struct RotationRequest {
    pub source: RotationSource,
    pub query: FeedQuery,
    pub favorites: Vec<CoreWallpaperItem>,
    pub blacklist: HashSet<String>,
    pub current_key: Option<String>,
    pub cursor: usize,
    pub skip_fullscreen: bool,
    pub sync_lock_screen_with_rotation: bool,
    pub fit: WallpaperFitMode,
    pub original_limit: u64,
    pub thumb_limit: u64,
}

pub trait FeedGateway: Send + Sync + 'static {
    fn fetch(&self, source: FeedSource, query: &FeedQuery) -> Result<FeedPage, AppError>;
    fn set_local_folders(&self, folders: Vec<PathBuf>);
    fn clear_caches(&self);
    fn reload_proxy(&self, proxy: &ProxyConfig) -> Result<(), AppError>;
    fn on_wallpaper_applied(&self, item: &CoreWallpaperItem, config: &AppConfig);
}

struct ProviderGateway {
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
    fn new(net: NetRuntime, config: &AppConfig) -> Self {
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

#[derive(Debug, Clone, Default)]
pub struct GalleryStateFlags {
    pub rev: u64,
    pub favorite_keys: HashSet<String>,
    pub blacklist_keys: HashSet<String>,
    pub current_key: Option<String>,
    pub lock_screen_key: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SidebarSummary {
    pub favorites_count: usize,
    pub history_count: usize,
    pub current_key: Option<String>,
    pub current_provider_id: Option<String>,
    pub current_source_link: Option<String>,
    pub lock_screen_title: Option<String>,
    pub rotation_enabled: bool,
    pub rotation_interval: app_domain::RotationInterval,
    pub rotation_paused: bool,
}

pub struct LockScreenBusyGuard(Arc<AtomicBool>);

impl Drop for LockScreenBusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct ServiceState {
    snapshot: ServiceSnapshot,
    state_rev: u64,
    config_rev: u64,
    scheduler_rev: u64,
}

pub struct ApplicationService {
    state: Mutex<ServiceState>,
    config_persistence: Mutex<()>,
    state_persistence: Mutex<()>,
    lock_screen_mu: Mutex<()>,
    lock_screen_busy: Arc<AtomicBool>,
    rotation_mu: Mutex<()>,
    config_repository: Arc<dyn ConfigRepository>,
    state_repository: Arc<dyn StateRepository>,
    platform: Arc<dyn WallpaperPlatform>,
    system_actions: Arc<dyn SystemActions>,
    feeds: Arc<dyn FeedGateway>,
    disk_cache: DiskCache,
    net: NetRuntime,
}

impl Drop for ApplicationService {
    fn drop(&mut self) {
        self.net.shutdown();
    }
}

impl ApplicationService {
    fn load_runtime_parts(
        config_repository: &Arc<dyn ConfigRepository>,
        state_repository: &Arc<dyn StateRepository>,
        platform: &Arc<dyn WallpaperPlatform>,
    ) -> Result<(AppConfig, AppState, Vec<MonitorInfo>, RotationScheduler), AppError> {
        let mut config = config_repository.load();
        config.sanitize();
        let state = state_repository.load();
        let monitors = platform.list_monitors()?;
        let scheduler = RotationScheduler::new(
            config.rotation_enabled,
            config.rotation_interval.as_duration(),
            Instant::now(),
        );
        Ok((config, state, monitors, scheduler))
    }

    pub fn new(
        paths: AppPaths,
        config_repository: Arc<dyn ConfigRepository>,
        state_repository: Arc<dyn StateRepository>,
        platform: Arc<dyn WallpaperPlatform>,
        system_actions: Arc<dyn SystemActions>,
        net: NetRuntime,
        disk_cache: DiskCache,
    ) -> Result<Self, AppError> {
        let (config, state, monitors, scheduler) =
            Self::load_runtime_parts(&config_repository, &state_repository, &platform)?;
        let feeds = Arc::new(ProviderGateway::new(net.clone(), &config));
        Ok(Self::from_parts(
            paths,
            config_repository,
            state_repository,
            platform,
            system_actions,
            feeds,
            net,
            disk_cache,
            config,
            state,
            monitors,
            scheduler,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_feed_gateway(
        paths: AppPaths,
        config_repository: Arc<dyn ConfigRepository>,
        state_repository: Arc<dyn StateRepository>,
        platform: Arc<dyn WallpaperPlatform>,
        system_actions: Arc<dyn SystemActions>,
        feeds: Arc<dyn FeedGateway>,
        net: NetRuntime,
        disk_cache: DiskCache,
    ) -> Result<Self, AppError> {
        let (config, state, monitors, scheduler) =
            Self::load_runtime_parts(&config_repository, &state_repository, &platform)?;
        Ok(Self::from_parts(
            paths,
            config_repository,
            state_repository,
            platform,
            system_actions,
            feeds,
            net,
            disk_cache,
            config,
            state,
            monitors,
            scheduler,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn from_parts(
        paths: AppPaths,
        config_repository: Arc<dyn ConfigRepository>,
        state_repository: Arc<dyn StateRepository>,
        platform: Arc<dyn WallpaperPlatform>,
        system_actions: Arc<dyn SystemActions>,
        feeds: Arc<dyn FeedGateway>,
        net: NetRuntime,
        disk_cache: DiskCache,
        config: AppConfig,
        state: AppState,
        monitors: Vec<MonitorInfo>,
        scheduler: RotationScheduler,
    ) -> Self {
        Self {
            state: Mutex::new(ServiceState {
                snapshot: ServiceSnapshot {
                    paths,
                    config,
                    state,
                    monitors,
                    scheduler,
                    rotation_cursor: 0,
                },
                state_rev: 1,
                config_rev: 1,
                scheduler_rev: 1,
            }),
            config_persistence: Mutex::new(()),
            state_persistence: Mutex::new(()),
            lock_screen_mu: Mutex::new(()),
            lock_screen_busy: Arc::new(AtomicBool::new(false)),
            rotation_mu: Mutex::new(()),
            config_repository,
            state_repository,
            platform,
            system_actions,
            feeds,
            disk_cache,
            net,
        }
    }

    pub fn snapshot(&self) -> ServiceSnapshot {
        lock_unpoisoned(&self.state).snapshot.clone()
    }

    /// Fine-grained config clone avoiding cloning full history/favorites/blacklist.
    pub fn config(&self) -> AppConfig {
        lock_unpoisoned(&self.state).snapshot.config.clone()
    }

    /// Clones `AppConfig` only when `config_rev` differs from `known_rev`.
    pub fn config_if_changed(&self, known_rev: u64) -> Option<(u64, AppConfig)> {
        let guard = lock_unpoisoned(&self.state);
        if guard.config_rev == known_rev {
            return None;
        }
        Some((guard.config_rev, guard.snapshot.config.clone()))
    }

    /// Fine-grained paths clone avoiding cloning config/state collections.
    pub fn paths(&self) -> AppPaths {
        lock_unpoisoned(&self.state).snapshot.paths.clone()
    }

    /// Fine-grained monitor list clone avoiding cloning config/state collections.
    pub fn monitors(&self) -> Vec<MonitorInfo> {
        lock_unpoisoned(&self.state).snapshot.monitors.clone()
    }

    /// Fine-grained recent-search list clone avoiding cloning full history/favorites/blacklist.
    pub fn recent_searches(&self) -> Vec<String> {
        lock_unpoisoned(&self.state)
            .snapshot
            .state
            .recent_searches
            .clone()
    }

    pub fn has_recent_searches(&self) -> bool {
        !lock_unpoisoned(&self.state)
            .snapshot
            .state
            .recent_searches
            .is_empty()
    }

    /// Lightweight snapshot containing only the fields rendered by the main sidebar.
    pub fn sidebar_summary(&self) -> SidebarSummary {
        let guard = lock_unpoisoned(&self.state);
        Self::build_sidebar_summary(&guard)
    }

    /// Returns a fresh `SidebarSummary` only when state, config, or scheduler revision changed.
    pub fn sidebar_summary_if_changed(
        &self,
        known_rev: (u64, u64, u64),
    ) -> Option<((u64, u64, u64), SidebarSummary)> {
        let guard = lock_unpoisoned(&self.state);
        let cur_rev = (guard.state_rev, guard.config_rev, guard.scheduler_rev);
        if cur_rev == known_rev {
            return None;
        }
        Some((cur_rev, Self::build_sidebar_summary(&guard)))
    }

    fn build_sidebar_summary(guard: &ServiceState) -> SidebarSummary {
        let state = &guard.snapshot.state;
        let current_source_link = state.current.as_ref().and_then(|curr| {
            (!curr.entry.page_url.is_empty())
                .then(|| curr.entry.page_url.clone())
                .or_else(|| curr.entry.author_url.clone())
        });
        SidebarSummary {
            favorites_count: state.favorites.len(),
            history_count: state.history.len(),
            current_key: state.current.as_ref().map(|c| c.entry.key.clone()),
            current_provider_id: state.current.as_ref().map(|c| c.entry.provider_id.clone()),
            current_source_link,
            lock_screen_title: state.lock_screen.as_ref().map(|l| l.entry.title.clone()),
            rotation_enabled: guard.snapshot.config.rotation_enabled,
            rotation_interval: guard.snapshot.config.rotation_interval,
            rotation_paused: guard.snapshot.scheduler.paused,
        }
    }

    /// Lightweight snapshot containing only the fields rendered by the system tray menu.
    pub fn tray_summary(&self) -> TraySummary {
        let guard = lock_unpoisoned(&self.state);
        let state = &guard.snapshot.state;
        let current_favorited = state
            .current
            .as_ref()
            .is_some_and(|record| state.is_favorite(&record.entry.key));
        TraySummary {
            paused: guard.snapshot.scheduler.paused,
            current_title: state.current.as_ref().map(|r| r.entry.title.clone()),
            current_favorited,
            has_prev: state.can_step_prev(),
            has_current: state.current.is_some(),
            hotkeys_enabled: guard.snapshot.config.global_hotkeys_enabled,
        }
    }

    /// Clones only favorite entries or history entries without cloning config/scheduler/blacklist.
    pub fn collection_entries(&self, favorites: bool) -> Vec<WallpaperEntry> {
        let guard = lock_unpoisoned(&self.state);
        let state = &guard.snapshot.state;
        if favorites {
            state.favorites.clone()
        } else {
            state.history.iter().map(|r| r.entry.clone()).collect()
        }
    }

    pub fn is_lock_screen_applying(&self) -> bool {
        self.lock_screen_busy.load(Ordering::Acquire)
    }

    /// Coordinates lock-screen updates triggered from either the UI window or tray/hotkeys.
    pub fn try_acquire_lock_screen(&self) -> Option<LockScreenBusyGuard> {
        (!self.lock_screen_busy.swap(true, Ordering::AcqRel))
            .then(|| LockScreenBusyGuard(self.lock_screen_busy.clone()))
    }

    pub fn current_record(&self) -> Option<HistoryRecord> {
        lock_unpoisoned(&self.state).snapshot.state.current.clone()
    }

    pub fn is_rotation_paused(&self) -> bool {
        lock_unpoisoned(&self.state).snapshot.scheduler.paused
    }

    fn sorted_blacklist_from(state: &AppState) -> Vec<String> {
        let mut keys: Vec<String> = state.blacklist.iter().cloned().collect();
        keys.sort();
        keys
    }

    pub fn sorted_blacklist(&self) -> Vec<String> {
        let guard = lock_unpoisoned(&self.state);
        Self::sorted_blacklist_from(&guard.snapshot.state)
    }

    /// Returns a freshly sorted blacklist only when `state_rev` differs from `known_state_rev`.
    pub fn sorted_blacklist_if_changed(&self, known_state_rev: u64) -> Option<(u64, Vec<String>)> {
        let guard = lock_unpoisoned(&self.state);
        if guard.state_rev == known_state_rev {
            return None;
        }
        Some((
            guard.state_rev,
            Self::sorted_blacklist_from(&guard.snapshot.state),
        ))
    }

    fn protected_paths(&self) -> HashSet<PathBuf> {
        lock_unpoisoned(&self.state)
            .snapshot
            .state
            .protected_paths()
    }

    pub fn gallery_state_flags_if_changed(&self, known_rev: u64) -> Option<GalleryStateFlags> {
        let guard = lock_unpoisoned(&self.state);
        if guard.state_rev == known_rev {
            return None;
        }
        let state = &guard.snapshot.state;
        Some(GalleryStateFlags {
            rev: guard.state_rev,
            favorite_keys: state.favorites.iter().map(|f| f.key.clone()).collect(),
            blacklist_keys: state.blacklist.clone(),
            current_key: state.current.as_ref().map(|c| c.entry.key.clone()),
            lock_screen_key: state.lock_screen.as_ref().map(|c| c.entry.key.clone()),
        })
    }

    pub fn is_storage_read_only_degraded(&self) -> bool {
        self.config_repository.is_read_only_degraded()
            || self.state_repository.is_read_only_degraded()
    }

    pub fn update_config(
        &self,
        update: impl FnOnce(&mut AppConfig),
    ) -> Result<AppConfig, AppError> {
        self.mutate_config(update, false)
    }

    pub fn update_config_and_schedule(
        &self,
        update: impl FnOnce(&mut AppConfig),
    ) -> Result<AppConfig, AppError> {
        self.mutate_config(update, true)
    }

    fn mutate_config(
        &self,
        update: impl FnOnce(&mut AppConfig),
        reschedule: bool,
    ) -> Result<AppConfig, AppError> {
        let _persistence = lock_unpoisoned(&self.config_persistence);
        let mut candidate = lock_unpoisoned(&self.state).snapshot.config.clone();
        update(&mut candidate);
        candidate.sanitize();
        self.config_repository.save(&candidate)?;
        let (keys_changed, folders_to_sync) = {
            let mut guard = lock_unpoisoned(&self.state);
            let prev = &guard.snapshot.config;
            let keys_changed = prev.wallhaven_api_key != candidate.wallhaven_api_key
                || prev.pexels_api_key != candidate.pexels_api_key
                || prev.unsplash_access_key != candidate.unsplash_access_key;
            let folders_to_sync = (prev.local_folder_paths != candidate.local_folder_paths)
                .then(|| candidate.local_folder_paths.clone());
            let enabled = candidate.rotation_enabled;
            let interval = candidate.rotation_interval.as_duration();
            guard.snapshot.config = candidate.clone();
            guard.config_rev = guard.config_rev.wrapping_add(1);
            if reschedule {
                guard
                    .snapshot
                    .scheduler
                    .update_schedule(enabled, interval, Instant::now());
            }
            (keys_changed, folders_to_sync)
        };
        if let Some(folders) = folders_to_sync {
            self.feeds.set_local_folders(folders);
        }
        if keys_changed {
            self.clear_feed_caches();
        }
        Ok(candidate)
    }

    fn mutate_state<R>(
        &self,
        bump_rev: bool,
        update: impl FnOnce(&mut AppState) -> R,
    ) -> Result<R, AppError> {
        self.mutate_state_with(bump_rev, |_| true, update, |_| {})
    }

    fn mutate_state_with<R>(
        &self,
        bump_rev: bool,
        should_persist: impl FnOnce(&R) -> bool,
        update: impl FnOnce(&mut AppState) -> R,
        after_commit: impl FnOnce(&mut ServiceState),
    ) -> Result<R, AppError> {
        let _persistence = lock_unpoisoned(&self.state_persistence);
        let mut candidate = lock_unpoisoned(&self.state).snapshot.state.clone();
        let result = update(&mut candidate);
        if should_persist(&result) {
            self.state_repository.save(&candidate)?;
            let mut guard = lock_unpoisoned(&self.state);
            guard.snapshot.state = candidate;
            if bump_rev {
                guard.state_rev = guard.state_rev.wrapping_add(1);
            }
            after_commit(&mut guard);
        }
        Ok(result)
    }

    pub fn toggle_pause(&self) -> bool {
        let mut guard = lock_unpoisoned(&self.state);
        guard.scheduler_rev = guard.scheduler_rev.wrapping_add(1);
        guard.snapshot.scheduler.toggle_pause()
    }

    pub fn rotation_is_due(&self, now: Instant) -> bool {
        lock_unpoisoned(&self.state).snapshot.scheduler.is_due(now)
    }

    pub fn defer_rotation_for_fullscreen(&self, now: Instant) {
        lock_unpoisoned(&self.state)
            .snapshot
            .scheduler
            .defer_for_fullscreen(now);
    }

    pub fn mark_rotation_failed(&self, now: Instant) {
        lock_unpoisoned(&self.state)
            .snapshot
            .scheduler
            .mark_no_candidate(now);
    }

    pub fn toggle_favorite(&self, entry: WallpaperEntry) -> Result<bool, AppError> {
        self.mutate_state(true, |state| state.toggle_favorite(entry))
    }

    pub fn blacklist_key(&self, key: impl Into<String>) -> Result<(), AppError> {
        let key = key.into();
        {
            let guard = lock_unpoisoned(&self.state);
            let s = &guard.snapshot.state;
            if s.blacklist.contains(&key) && !s.favorites.iter().any(|fav| fav.key == key) {
                return Ok(());
            }
        }
        self.mutate_state_with(
            true,
            |changed| *changed,
            |state| {
                let prev_favs = state.favorites.len();
                let had_key = state.blacklist.contains(&key);
                state.blacklist_key(key);
                !had_key || state.favorites.len() != prev_favs
            },
            |_| {},
        )?;
        Ok(())
    }

    pub fn remove_blacklist(&self, key: &str) -> Result<(), AppError> {
        if !lock_unpoisoned(&self.state)
            .snapshot
            .state
            .blacklist
            .contains(key)
        {
            return Ok(());
        }
        self.mutate_state_with(
            true,
            |changed| *changed,
            |state| state.blacklist.remove(key),
            |_| {},
        )?;
        Ok(())
    }

    pub fn clear_blacklist(&self) -> Result<(), AppError> {
        if lock_unpoisoned(&self.state)
            .snapshot
            .state
            .blacklist
            .is_empty()
        {
            return Ok(());
        }
        self.mutate_state_with(
            true,
            |changed| *changed,
            |state| {
                let changed = !state.blacklist.is_empty();
                state.clear_blacklist();
                changed
            },
            |_| {},
        )?;
        Ok(())
    }

    /// Atomically restores previously cleared blacklist keys without overriding current favorites.
    pub fn restore_blacklist(&self, keys: Vec<String>) -> Result<(), AppError> {
        if keys.is_empty() {
            return Ok(());
        }
        self.mutate_state_with(
            true,
            |changed| *changed,
            |state| {
                let mut changed = false;
                for key in keys {
                    if !state.favorites.iter().any(|fav| fav.key == key)
                        && state.blacklist.insert(key)
                    {
                        changed = true;
                    }
                }
                changed
            },
            |_| {},
        )?;
        Ok(())
    }

    pub fn push_recent_search(&self, query: &str) -> Result<(), AppError> {
        if query.trim().is_empty() {
            return Ok(());
        }
        self.mutate_state(false, |state| state.push_recent_search(query))
    }

    pub fn remove_recent_search(&self, query: &str) -> Result<(), AppError> {
        if query.trim().is_empty()
            || lock_unpoisoned(&self.state)
                .snapshot
                .state
                .recent_searches
                .is_empty()
        {
            return Ok(());
        }
        self.mutate_state_with(
            false,
            |changed| *changed,
            |state| {
                let prev_len = state.recent_searches.len();
                state.remove_recent_search(query);
                state.recent_searches.len() != prev_len
            },
            |_| {},
        )?;
        Ok(())
    }

    pub fn clear_recent_searches(&self) -> Result<(), AppError> {
        if lock_unpoisoned(&self.state)
            .snapshot
            .state
            .recent_searches
            .is_empty()
        {
            return Ok(());
        }
        self.mutate_state_with(
            false,
            |changed| *changed,
            |state| {
                let changed = !state.recent_searches.is_empty();
                state.clear_recent_searches();
                changed
            },
            |_| {},
        )?;
        Ok(())
    }

    pub fn record_applied(
        &self,
        entry: WallpaperEntry,
        path: PathBuf,
        target: impl Into<String>,
        now: u64,
        scheduled: bool,
    ) -> Result<(), AppError> {
        let target = target.into();
        self.mutate_state_with(
            true,
            |_| true,
            |state| state.record_applied(entry, path, target, now),
            |guard| {
                if scheduled {
                    guard.snapshot.rotation_cursor = guard.snapshot.rotation_cursor.wrapping_add(1);
                    guard.snapshot.scheduler.mark_applied(Instant::now());
                }
            },
        )
    }

    pub fn record_lock_screen_applied(
        &self,
        entry: WallpaperEntry,
        path: PathBuf,
        now: u64,
    ) -> Result<(), AppError> {
        self.mutate_state(true, |state| state.record_lock_screen(entry, path, now))
    }

    pub fn step_history(&self, next: bool) -> Result<Option<HistoryRecord>, AppError> {
        self.mutate_state_with(
            true,
            Option::is_some,
            |state| {
                if next {
                    state.step_next()
                } else {
                    state.step_prev()
                }
            },
            |_| {},
        )
    }

    pub fn apply_prev_history(&self) -> Result<Option<HistoryRecord>, AppError> {
        let _rot_guard = lock_unpoisoned(&self.rotation_mu);
        let (target_index, record, fit) = {
            let guard = lock_unpoisoned(&self.state);
            let state = &guard.snapshot.state;
            let Some(next_index) = state.prev_history_index() else {
                return Ok(None);
            };
            let Some(record) = state.history.get(next_index).cloned() else {
                return Ok(None);
            };
            (next_index, record, guard.snapshot.config.default_fit)
        };
        if !record.local_path.is_file() {
            return Err(AppError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "上一张壁纸原图已不存在",
            )));
        }
        self.apply_wallpaper(WallpaperTarget::All, &record.local_path, fit)?;
        let record_for_update = record.clone();
        self.mutate_state_with(
            true,
            |updated| *updated,
            |candidate| {
                let actual_index =
                    if candidate.history.get(target_index) == Some(&record_for_update) {
                        Some(target_index)
                    } else {
                        candidate
                            .history
                            .iter()
                            .position(|entry| entry == &record_for_update)
                    };
                if let Some(index) = actual_index {
                    candidate.history_cursor = Some(index);
                    candidate.current = Some(record_for_update);
                    true
                } else {
                    false
                }
            },
            |_| {},
        )?;
        Ok(Some(record))
    }

    pub fn fetch(&self, source: FeedSource, query: &FeedQuery) -> Result<FeedPage, AppError> {
        self.feeds.fetch(source, query)
    }

    pub fn set_local_folders(&self, folders: Vec<PathBuf>) {
        self.feeds.set_local_folders(folders);
    }

    pub fn ensure_thumbnail(
        &self,
        item: &CoreWallpaperItem,
        limit_bytes: u64,
    ) -> Result<PathBuf, AppError> {
        self.disk_cache
            .ensure_thumbnail(&self.net, item, limit_bytes)
    }

    pub fn existing_original_path(&self, item: &CoreWallpaperItem) -> Option<PathBuf> {
        self.disk_cache.existing_original_path(item)
    }

    pub fn ensure_original(
        &self,
        item: &CoreWallpaperItem,
        limit_bytes: u64,
        protected: &HashSet<PathBuf>,
    ) -> Result<PathBuf, AppError> {
        self.disk_cache
            .ensure_original(&self.net, item, limit_bytes, protected)
    }

    pub fn apply_wallpaper(
        &self,
        target: WallpaperTarget,
        path: &Path,
        fit: WallpaperFitMode,
    ) -> Result<(), AppError> {
        self.platform.apply_wallpaper(target, path, fit)
    }

    pub fn apply_lock_screen(&self, src: &Path) -> Result<LockScreenOutcome, AppError> {
        let _guard = lock_unpoisoned(&self.lock_screen_mu);
        let staging_dir = lock_unpoisoned(&self.state)
            .snapshot
            .paths
            .lockscreen_dir
            .clone();
        let staged = stage_lock_screen_image(src, &staging_dir)?;
        match self.platform.apply_lock_screen(&staged) {
            Ok(outcome) => {
                cleanup_old_lock_screen_files(&staging_dir, &staged);
                Ok(outcome)
            }
            Err(err) => {
                let _ = std::fs::remove_file(&staged);
                Err(err)
            }
        }
    }

    pub fn is_user_busy_fullscreen(&self) -> Result<bool, AppError> {
        self.platform.is_user_busy_fullscreen()
    }

    pub fn on_wallpaper_applied(&self, item: &CoreWallpaperItem) {
        self.feeds.on_wallpaper_applied(item, &self.config());
    }

    pub fn probe_luminance(&self, item: &CoreWallpaperItem, limit_bytes: u64) -> Option<f32> {
        let path = self.ensure_thumbnail(item, limit_bytes).ok()?;
        mean_luminance_from_file(&path)
    }

    pub fn cache_stats(&self) -> CacheStats {
        let protected = self.protected_paths();
        self.disk_cache.stats(&protected)
    }

    pub fn clear_cache(&self) -> (EvictionReport, EvictionReport) {
        let protected = self.protected_paths();
        (
            self.disk_cache.clear_thumbs(),
            self.disk_cache.clear_unprotected_originals(&protected),
        )
    }

    pub fn apply_proxy_settings(
        &self,
        mode: app_domain::ProxyMode,
        custom_url: Option<String>,
    ) -> Result<AppConfig, AppError> {
        let _persistence = lock_unpoisoned(&self.config_persistence);
        let mut candidate = lock_unpoisoned(&self.state).snapshot.config.clone();
        candidate.proxy_mode = mode;
        if let Some(url) = custom_url {
            candidate.custom_proxy_url = url;
        }
        candidate.sanitize();
        let proxy = ProxyConfig::from_store(candidate.proxy_mode, &candidate.custom_proxy_url);
        let prepared = NetRuntime::prepare_proxy(&proxy)?;
        self.config_repository.save(&candidate)?;
        self.net.install_prepared_proxy(prepared, proxy.mode);
        {
            let mut guard = lock_unpoisoned(&self.state);
            guard.snapshot.config = candidate.clone();
            guard.config_rev = guard.config_rev.wrapping_add(1);
        }
        self.clear_feed_caches();
        Ok(candidate)
    }

    pub fn reload_proxy(&self) -> Result<(), AppError> {
        let proxy = {
            let guard = lock_unpoisoned(&self.state);
            let cfg = &guard.snapshot.config;
            ProxyConfig::from_store(cfg.proxy_mode, &cfg.custom_proxy_url)
        };
        self.feeds.reload_proxy(&proxy)?;
        self.clear_feed_caches();
        Ok(())
    }

    pub fn clear_feed_caches(&self) {
        self.feeds.clear_caches();
    }

    pub fn apply_autostart(&self, enabled: bool) -> Result<(), AppError> {
        self.system_actions.apply_autostart(enabled)
    }

    pub fn open_logs_dir(&self) -> Result<(), AppError> {
        let logs_dir = lock_unpoisoned(&self.state).snapshot.paths.logs_dir.clone();
        self.system_actions.open_logs_dir(&logs_dir)
    }

    pub fn open_dir(&self, dir: &Path) -> Result<(), AppError> {
        self.system_actions.open_dir(dir)
    }

    pub fn reveal_file(&self, path: &Path) -> Result<(), AppError> {
        self.system_actions.reveal_file(path)
    }

    pub fn open_external_url(&self, url: &str) -> Result<(), AppError> {
        self.system_actions.open_external_url(url)
    }

    pub fn pick_folder(&self, owner_hwnd: Option<isize>) -> Result<Option<PathBuf>, AppError> {
        self.system_actions.pick_folder(owner_hwnd)
    }

    pub fn save_all(&self) -> Result<(), AppError> {
        // Always lock in canonical order: config_persistence -> state_persistence.
        let _config_persistence = lock_unpoisoned(&self.config_persistence);
        let _state_persistence = lock_unpoisoned(&self.state_persistence);
        let (config, state) = {
            let guard = lock_unpoisoned(&self.state);
            (guard.snapshot.config.clone(), guard.snapshot.state.clone())
        };
        self.config_repository.save(&config)?;
        self.state_repository.save(&state)?;
        Ok(())
    }

    pub fn reload_monitors(&self) -> Result<Vec<MonitorInfo>, AppError> {
        let monitors = self.platform.list_monitors()?;
        lock_unpoisoned(&self.state).snapshot.monitors = monitors.clone();
        Ok(monitors)
    }

    /// Convenience alias for [`Self::toggle_pause`].
    pub fn pause_rotation(&self) -> bool {
        self.toggle_pause()
    }

    /// Convenience alias for recording a skipped auto-rotation attempt right now.
    pub fn record_skipped_rotation(&self) {
        self.mark_rotation_failed(Instant::now());
    }

    pub fn rotation_query(&self, tone: Option<ThemeTone>) -> RotationRequest {
        let guard = lock_unpoisoned(&self.state);
        let snap = &guard.snapshot;
        let cfg = &snap.config;
        let source = cfg.rotation_source;
        let primary = snap
            .monitors
            .iter()
            .find(|monitor| monitor.is_primary)
            .or(snap.monitors.first());
        let mut query = primary.map(FeedQuery::for_monitor).unwrap_or_default();
        query.sorting = cfg.wallhaven_sorting;
        query.konachan_sorting = cfg.konachan_sorting;
        query.purity = cfg.wallhaven_purity.clone();
        query.theme_tone = tone;
        if let Some(tone) = tone
            && !matches!(
                source,
                RotationSource::Local
                    | RotationSource::Favorites
                    | RotationSource::Bing
                    | RotationSource::Konachan
            )
        {
            query.keyword = crate::theme_sync::effective_theme_keyword(
                tone,
                &cfg.light_wallpaper_keyword,
                &cfg.dark_wallpaper_keyword,
            )
            .to_string();
        }
        let non_empty_clone = |s: &String| (!s.is_empty()).then(|| s.clone());
        query.api_key = match source {
            RotationSource::Wallhaven => non_empty_clone(&cfg.wallhaven_api_key),
            RotationSource::Pexels => non_empty_clone(&cfg.pexels_api_key),
            RotationSource::Unsplash => non_empty_clone(&cfg.unsplash_access_key),
            RotationSource::Bing
            | RotationSource::Konachan
            | RotationSource::Favorites
            | RotationSource::Local => None,
        };
        let favorites = if source == RotationSource::Favorites {
            snap.state
                .favorites
                .iter()
                .map(CoreWallpaperItem::from_entry)
                .collect()
        } else {
            Vec::new()
        };
        RotationRequest {
            source,
            query,
            favorites,
            blacklist: snap.state.blacklist.clone(),
            current_key: snap.state.current.as_ref().map(|r| r.entry.key.clone()),
            cursor: snap.rotation_cursor,
            skip_fullscreen: cfg.skip_fullscreen,
            sync_lock_screen_with_rotation: cfg.sync_lock_screen_with_rotation,
            fit: cfg.default_fit,
            original_limit: cfg.original_cache_limit_bytes(),
            thumb_limit: cfg.thumb_cache_limit_bytes(),
        }
    }

    pub fn rotate_once(
        &self,
        tone: Option<ThemeTone>,
        scheduled: bool,
    ) -> Result<WallpaperEntry, AppError> {
        let _rot_guard = lock_unpoisoned(&self.rotation_mu);
        let request = self.rotation_query(tone);
        if scheduled && request.skip_fullscreen && self.platform.is_user_busy_fullscreen()? {
            self.defer_rotation_for_fullscreen(Instant::now());
            return Err(AppError::FullscreenBusy);
        }

        let feed_source = match request.source {
            RotationSource::Bing => Some(FeedSource::Bing),
            RotationSource::Wallhaven => Some(FeedSource::Wallhaven),
            RotationSource::Pexels => Some(FeedSource::Pexels),
            RotationSource::Unsplash => Some(FeedSource::Unsplash),
            RotationSource::Konachan => Some(FeedSource::Konachan),
            RotationSource::Local => Some(FeedSource::Local),
            RotationSource::Favorites => None,
        };
        let candidates = match feed_source {
            Some(source) => self.fetch(source, &request.query)?.items,
            None => request.favorites,
        };

        let picked = if let Some(tone) = tone
            && matches!(
                request.source,
                RotationSource::Bing | RotationSource::Local | RotationSource::Favorites
            ) {
            pick_candidate_for_tone(
                &candidates,
                &request.blacklist,
                request.current_key.as_deref(),
                tone,
                request.cursor,
                |item| self.probe_luminance(item, request.thumb_limit),
            )
        } else {
            pick_next_candidate(
                &candidates,
                &request.blacklist,
                request.current_key.as_deref(),
                request.cursor,
            )
        }
        .cloned()
        .ok_or(AppError::EmptyFeed)?;

        let protected = self.protected_paths();
        let path = self.ensure_original(&picked, request.original_limit, &protected)?;
        self.apply_wallpaper(WallpaperTarget::All, &path, request.fit)?;
        self.on_wallpaper_applied(&picked);
        let mut entry = picked.into_entry();
        entry.local_path = Some(path.clone());
        self.record_applied(
            entry.clone(),
            path.clone(),
            "全部屏幕",
            now_epoch_secs(),
            scheduled,
        )?;
        if request.sync_lock_screen_with_rotation {
            match self.apply_lock_screen(&path) {
                Ok(_) => {
                    if let Err(error) =
                        self.record_lock_screen_applied(entry.clone(), path, now_epoch_secs())
                    {
                        tracing::warn!(%error, "failed to persist synced lock screen state");
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "failed to sync lock screen during rotation");
                }
            }
        }
        Ok(entry)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    struct FakeConfigRepo {
        config: Mutex<AppConfig>,
        saves: Mutex<usize>,
        fail_save: Mutex<bool>,
    }

    impl FakeConfigRepo {
        fn new(config: AppConfig) -> Self {
            Self {
                config: Mutex::new(config),
                saves: Mutex::new(0),
                fail_save: Mutex::new(false),
            }
        }
    }

    impl ConfigRepository for FakeConfigRepo {
        fn load(&self) -> AppConfig {
            self.config.lock().unwrap().clone()
        }

        fn save(&self, config: &AppConfig) -> Result<(), AppError> {
            if *self.fail_save.lock().unwrap() {
                return Err(AppError::Store("disk full".into()));
            }
            *self.config.lock().unwrap() = config.clone();
            *self.saves.lock().unwrap() += 1;
            Ok(())
        }
    }

    struct FakeStateRepo {
        state: Mutex<AppState>,
        saves: Mutex<usize>,
    }

    impl FakeStateRepo {
        fn new(state: AppState) -> Self {
            Self {
                state: Mutex::new(state),
                saves: Mutex::new(0),
            }
        }
    }

    impl StateRepository for FakeStateRepo {
        fn load(&self) -> AppState {
            self.state.lock().unwrap().clone()
        }

        fn save(&self, state: &AppState) -> Result<(), AppError> {
            *self.state.lock().unwrap() = state.clone();
            *self.saves.lock().unwrap() += 1;
            Ok(())
        }
    }

    struct FakePlatform {
        fullscreen: Mutex<bool>,
        fail_apply: Mutex<bool>,
        applied: Mutex<Vec<(WallpaperTarget, PathBuf, WallpaperFitMode)>>,
    }

    impl Default for FakePlatform {
        fn default() -> Self {
            Self {
                fullscreen: Mutex::new(false),
                fail_apply: Mutex::new(false),
                applied: Mutex::new(Vec::new()),
            }
        }
    }

    impl WallpaperPlatform for FakePlatform {
        fn list_monitors(&self) -> Result<Vec<MonitorInfo>, AppError> {
            Ok(vec![MonitorInfo {
                id: "mon-1".into(),
                index: 1,
                width: 3840,
                height: 2160,
                left: 0,
                top: 0,
                is_primary: true,
            }])
        }

        fn is_user_busy_fullscreen(&self) -> Result<bool, AppError> {
            Ok(*self.fullscreen.lock().unwrap())
        }

        fn apply_wallpaper(
            &self,
            target: WallpaperTarget,
            path: &Path,
            fit: WallpaperFitMode,
        ) -> Result<(), AppError> {
            if *self.fail_apply.lock().unwrap() {
                return Err(AppError::Platform("apply failed".into()));
            }
            self.applied
                .lock()
                .unwrap()
                .push((target, path.to_path_buf(), fit));
            Ok(())
        }

        fn apply_lock_screen(&self, _path: &Path) -> Result<LockScreenOutcome, AppError> {
            if *self.fail_apply.lock().unwrap() {
                return Err(AppError::Platform("apply failed".into()));
            }
            Ok(LockScreenOutcome::default())
        }
    }

    struct FakeSystem;

    impl SystemActions for FakeSystem {
        fn apply_autostart(&self, _enabled: bool) -> Result<(), AppError> {
            Ok(())
        }
        fn open_logs_dir(&self, _logs_dir: &Path) -> Result<(), AppError> {
            Ok(())
        }
        fn open_dir(&self, _dir: &Path) -> Result<(), AppError> {
            Ok(())
        }
        fn reveal_file(&self, _path: &Path) -> Result<(), AppError> {
            Ok(())
        }
        fn open_external_url(&self, _url: &str) -> Result<(), AppError> {
            Ok(())
        }
        fn pick_folder(&self, _owner_hwnd: Option<isize>) -> Result<Option<PathBuf>, AppError> {
            Ok(None)
        }
    }

    struct FakeFeedGateway {
        calls: Mutex<Vec<(FeedSource, Option<String>, String)>>,
        items: Mutex<Vec<CoreWallpaperItem>>,
        applied_hooks: Mutex<Vec<String>>,
        cleared: Mutex<usize>,
        local_folders: Mutex<Vec<Vec<PathBuf>>>,
    }

    impl FakeFeedGateway {
        fn new(items: Vec<CoreWallpaperItem>) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                items: Mutex::new(items),
                applied_hooks: Mutex::new(Vec::new()),
                cleared: Mutex::new(0),
                local_folders: Mutex::new(Vec::new()),
            }
        }
    }

    impl FeedGateway for FakeFeedGateway {
        fn fetch(&self, source: FeedSource, query: &FeedQuery) -> Result<FeedPage, AppError> {
            self.calls
                .lock()
                .unwrap()
                .push((source, query.api_key.clone(), query.keyword.clone()));
            Ok(FeedPage {
                items: self.items.lock().unwrap().clone(),
                page: 1,
                has_more: false,
                from_cache: false,
            })
        }
        fn set_local_folders(&self, folders: Vec<PathBuf>) {
            self.local_folders.lock().unwrap().push(folders);
        }
        fn clear_caches(&self) {
            *self.cleared.lock().unwrap() += 1;
        }
        fn reload_proxy(&self, _proxy: &ProxyConfig) -> Result<(), AppError> {
            Ok(())
        }
        fn on_wallpaper_applied(&self, item: &CoreWallpaperItem, _config: &AppConfig) {
            self.applied_hooks.lock().unwrap().push(item.key.clone());
        }
    }

    fn temp_fixture(label: &str) -> (PathBuf, AppPaths, PathBuf) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("walldeck_app_svc_{label}_{nanos}"));
        let paths = AppPaths::from_roots(root.join("roaming"), root.join("local"));
        paths.ensure_dirs().unwrap();
        let img = paths.wallpapers_dir.join("sample.jpg");
        std::fs::write(&img, b"img").unwrap();
        (root, paths, img)
    }

    fn sample_item(provider: &str, id: &str, local_path: PathBuf) -> CoreWallpaperItem {
        CoreWallpaperItem {
            key: format!("{provider}:{id}"),
            provider_id: provider.to_string(),
            id: id.to_string(),
            title: format!("Title {id}"),
            width: 3840,
            height: 2160,
            thumb_url: String::new(),
            full_url: String::new(),
            fallback_full_url: None,
            page_url: String::new(),
            local_path: Some(local_path),
            category: None,
            file_ext: "jpg".to_string(),
            author_name: None,
            author_url: None,
            download_location: None,
        }
    }

    fn build_service(
        paths: &AppPaths,
        config: AppConfig,
        state: AppState,
        items: Vec<CoreWallpaperItem>,
    ) -> (
        ApplicationService,
        Arc<FakeConfigRepo>,
        Arc<FakeStateRepo>,
        Arc<FakePlatform>,
        Arc<FakeFeedGateway>,
    ) {
        let cfg_repo = Arc::new(FakeConfigRepo::new(config));
        let state_repo = Arc::new(FakeStateRepo::new(state));
        let platform = Arc::new(FakePlatform::default());
        let feeds = Arc::new(FakeFeedGateway::new(items));
        let net = NetRuntime::spawn(&ProxyConfig::default()).unwrap();
        let disk_cache = DiskCache::new(paths.thumbs_dir.clone(), paths.wallpapers_dir.clone());
        let service = ApplicationService::new_with_feed_gateway(
            paths.clone(),
            cfg_repo.clone(),
            state_repo.clone(),
            platform.clone(),
            Arc::new(FakeSystem),
            feeds.clone(),
            net,
            disk_cache,
        )
        .unwrap();
        (service, cfg_repo, state_repo, platform, feeds)
    }

    #[test]
    fn rotation_routes_api_keys_and_favorites_source() {
        let (root, paths, img) = temp_fixture("routing");
        let fav_entry = sample_item("unsplash", "fav1", img.clone()).to_entry();
        let mut state = AppState::default();
        state.toggle_favorite(fav_entry.clone());
        let config = AppConfig {
            rotation_source: RotationSource::Pexels,
            pexels_api_key: "px-key".into(),
            unsplash_access_key: "us-key".into(),
            dark_wallpaper_keyword: "night".into(),
            ..AppConfig::default()
        };
        let (service, _cfg_repo, state_repo, platform, feeds) = build_service(
            &paths,
            config,
            state,
            vec![sample_item("pexels", "p1", img.clone())],
        );

        let applied = service.rotate_once(Some(ThemeTone::Dark), false).unwrap();
        assert_eq!(applied.key, "pexels:p1");
        assert_eq!(
            *feeds.calls.lock().unwrap(),
            vec![(FeedSource::Pexels, Some("px-key".into()), "night".into())]
        );
        assert_eq!(*feeds.applied_hooks.lock().unwrap(), vec!["pexels:p1"]);
        assert_eq!(platform.applied.lock().unwrap().len(), 1);
        assert_eq!(*state_repo.saves.lock().unwrap(), 1);

        service
            .update_config_and_schedule(|cfg| {
                cfg.rotation_source = RotationSource::Favorites;
            })
            .unwrap();
        feeds.calls.lock().unwrap().clear();
        let fav_applied = service.rotate_once(None, true).unwrap();
        assert_eq!(fav_applied.key, fav_entry.key);
        assert!(feeds.calls.lock().unwrap().is_empty());
        assert_eq!(service.snapshot().rotation_cursor, 1);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rotation_handles_fullscreen_blacklist_and_apply_failure() {
        let (root, paths, img) = temp_fixture("failures");
        let config = AppConfig {
            rotation_source: RotationSource::Bing,
            skip_fullscreen: true,
            ..AppConfig::default()
        };
        let (service, _cfg_repo, state_repo, platform, feeds) = build_service(
            &paths,
            config,
            AppState::default(),
            vec![sample_item("bing", "b1", img)],
        );

        *platform.fullscreen.lock().unwrap() = true;
        assert!(matches!(
            service.rotate_once(None, true),
            Err(AppError::FullscreenBusy)
        ));
        assert!(feeds.calls.lock().unwrap().is_empty());

        *platform.fullscreen.lock().unwrap() = false;
        *platform.fail_apply.lock().unwrap() = true;
        assert!(matches!(
            service.rotate_once(None, true),
            Err(AppError::Platform(_))
        ));
        assert!(feeds.applied_hooks.lock().unwrap().is_empty());
        assert_eq!(*state_repo.saves.lock().unwrap(), 0);
        assert!(service.snapshot().state.current.is_none());

        *platform.fail_apply.lock().unwrap() = false;
        service.blacklist_key("bing:b1").unwrap();
        assert!(matches!(
            service.rotate_once(None, false),
            Err(AppError::EmptyFeed)
        ));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn failed_save_and_invalid_proxy_do_not_mutate_memory() {
        let (root, paths, _img) = temp_fixture("atomicity");
        let config = AppConfig {
            proxy_mode: app_domain::ProxyMode::Direct,
            custom_proxy_url: String::new(),
            ..AppConfig::default()
        };
        let (service, cfg_repo, _state_repo, _platform, _feeds) =
            build_service(&paths, config, AppState::default(), Vec::new());

        assert!(matches!(
            service.apply_proxy_settings(app_domain::ProxyMode::Custom, Some(String::new())),
            Err(AppError::InvalidProxy(_))
        ));
        assert_eq!(
            service.snapshot().config.proxy_mode,
            app_domain::ProxyMode::Direct
        );
        assert_eq!(*cfg_repo.saves.lock().unwrap(), 0);

        *cfg_repo.fail_save.lock().unwrap() = true;
        assert!(matches!(
            service.update_config(|cfg| cfg.proxy_mode = app_domain::ProxyMode::System),
            Err(AppError::Store(_))
        ));
        assert_eq!(
            service.snapshot().config.proxy_mode,
            app_domain::ProxyMode::Direct
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_prev_history_preserves_state_when_missing_or_apply_fails() {
        let (root, paths, img) = temp_fixture("prev_history");
        let missing_img = paths.wallpapers_dir.join("deleted.jpg");
        let mut state = AppState::default();
        let entry_old = sample_item("bing", "old", missing_img.clone()).to_entry();
        let entry_new = sample_item("bing", "new", img.clone()).to_entry();
        state.record_applied(entry_old, missing_img.clone(), "全部屏幕", 100);
        state.record_applied(entry_new, img.clone(), "全部屏幕", 200);
        let (service, _cfg_repo, state_repo, platform, _feeds) =
            build_service(&paths, AppConfig::default(), state, Vec::new());

        // Missing file must error without advancing cursor or saving.
        assert!(matches!(service.apply_prev_history(), Err(AppError::Io(_))));
        assert_eq!(service.snapshot().state.history_cursor, Some(0));
        assert_eq!(*state_repo.saves.lock().unwrap(), 0);

        // Recreate file, fail platform apply -> cursor still unchanged.
        std::fs::write(&missing_img, b"img").unwrap();
        *platform.fail_apply.lock().unwrap() = true;
        assert!(matches!(
            service.apply_prev_history(),
            Err(AppError::Platform(_))
        ));
        assert_eq!(service.snapshot().state.history_cursor, Some(0));
        assert_eq!(*state_repo.saves.lock().unwrap(), 0);

        // Succeed -> cursor moves and state persists.
        *platform.fail_apply.lock().unwrap() = false;
        let restored = service.apply_prev_history().unwrap().unwrap();
        assert_eq!(restored.entry.key, "bing:old");
        assert_eq!(service.snapshot().state.history_cursor, Some(1));
        assert_eq!(*state_repo.saves.lock().unwrap(), 1);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn update_config_and_schedule_syncs_api_keys_and_folders() {
        let (root, paths, _img) = temp_fixture("schedule_sync");
        let (service, _cfg_repo, _state_repo, _platform, feeds) = build_service(
            &paths,
            AppConfig::default(),
            AppState::default(),
            Vec::new(),
        );

        let folder = root.join("custom_wallpapers");
        service
            .update_config_and_schedule(|cfg| {
                cfg.wallhaven_api_key = "new-key".into();
                cfg.local_folder_paths = vec![folder.clone()];
            })
            .unwrap();

        assert_eq!(*feeds.cleared.lock().unwrap(), 1);
        assert_eq!(*feeds.local_folders.lock().unwrap(), vec![vec![folder]]);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn merge_unique_items_dedups_and_preserves_order() {
        let p = PathBuf::from("x.jpg");
        let a = sample_item("bing", "a", p.clone());
        let b = sample_item("bing-archive", "b", p.clone());
        let a_dup = sample_item("bing-archive", "a", p.clone());
        let c = sample_item("bing-archive", "c", p);

        let merged = merge_unique_items([a, b, a_dup, c], |item| item.id.clone());
        let keys: Vec<_> = merged.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, vec!["bing:a", "bing-archive:b", "bing-archive:c"]);
    }

    #[test]
    fn apply_lock_screen_cleans_old_and_rolls_back_on_error() {
        let (root, paths, _img) = temp_fixture("lockscreen_cleanup");
        let png_path = paths.wallpapers_dir.join("real.png");
        image::RgbImage::from_pixel(16, 9, image::Rgb([30, 60, 120]))
            .save(&png_path)
            .unwrap();
        let stale = paths.lockscreen_dir.join("lockscreen_old.png");
        std::fs::write(&stale, b"stale").unwrap();

        let (service, _cfg_repo, _state_repo, platform, _feeds) = build_service(
            &paths,
            AppConfig::default(),
            AppState::default(),
            Vec::new(),
        );

        // Failure removes newly staged file and leaves previous files untouched.
        *platform.fail_apply.lock().unwrap() = true;
        assert!(matches!(
            service.apply_lock_screen(&png_path),
            Err(AppError::Platform(_))
        ));
        let entries_after_fail: Vec<_> = std::fs::read_dir(&paths.lockscreen_dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries_after_fail, vec!["lockscreen_old.png"]);

        // Success retains only the newly staged file and removes stale copies.
        *platform.fail_apply.lock().unwrap() = false;
        service.apply_lock_screen(&png_path).unwrap();
        let entries_after_ok: Vec<_> = std::fs::read_dir(&paths.lockscreen_dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries_after_ok.len(), 1);
        assert_ne!(entries_after_ok[0], "lockscreen_old.png");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn phase1_service_summaries_and_lock_screen_guard() {
        let (root, paths, img) = temp_fixture("phase1_summaries");
        let mut config = AppConfig {
            rotation_enabled: true,
            rotation_interval: app_domain::RotationInterval::Hour1,
            ..AppConfig::default()
        };
        config.sanitize();

        let mut state = AppState::default();
        let current_item = sample_item("bing", "cur", img.clone());
        let mut current_entry = current_item.to_entry();
        current_entry.page_url = "https://example.com/cur".to_string();
        state.record_applied(current_entry.clone(), img.clone(), "All", 100);
        let lock_entry = sample_item("wallhaven", "lock", img.clone()).to_entry();
        state.record_lock_screen(lock_entry, img, 110);
        state.push_recent_search("sunset");
        state.push_recent_search("ocean");
        state.blacklist.insert("bing:z".to_string());
        state.blacklist.insert("bing:a".to_string());

        let (service, _cfg_repo, _state_repo, _platform, _feeds) =
            build_service(&paths, config, state, Vec::new());

        let monitors = service.monitors();
        assert_eq!(monitors.len(), 1);
        assert_eq!(monitors[0].id, "mon-1");
        assert_eq!(monitors[0].width, 3840);
        assert_eq!(monitors[0].height, 2160);
        assert!(service.has_recent_searches());
        assert_eq!(service.recent_searches(), vec!["ocean", "sunset"]);
        assert_eq!(service.sorted_blacklist(), vec!["bing:a", "bing:z"]);
        assert_eq!(
            service.current_record().map(|rec| rec.entry.key),
            Some("bing:cur".to_string())
        );
        assert!(!service.is_rotation_paused());
        assert!(service.toggle_pause());
        assert!(service.is_rotation_paused());

        let summary = service.sidebar_summary();
        assert_eq!(summary.favorites_count, 0);
        assert_eq!(summary.history_count, 1);
        assert_eq!(summary.current_key.as_deref(), Some("bing:cur"));
        assert_eq!(summary.current_provider_id.as_deref(), Some("bing"));
        assert_eq!(
            summary.current_source_link.as_deref(),
            Some("https://example.com/cur")
        );
        assert_eq!(summary.lock_screen_title.as_deref(), Some("Title lock"));
        assert!(summary.rotation_enabled);
        assert!(summary.rotation_paused);
        assert_eq!(
            summary.rotation_interval,
            app_domain::RotationInterval::Hour1
        );

        assert!(!service.is_lock_screen_applying());
        let guard = service
            .try_acquire_lock_screen()
            .expect("first lock screen acquire should succeed");
        assert!(service.is_lock_screen_applying());
        assert!(service.try_acquire_lock_screen().is_none());
        drop(guard);
        assert!(!service.is_lock_screen_applying());
        assert!(service.try_acquire_lock_screen().is_some());

        let _ = std::fs::remove_dir_all(&root);
    }
}
