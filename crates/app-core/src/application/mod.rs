mod gateway;
mod rotation;
#[cfg(test)]
mod tests;
mod types;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use app_domain::{
    AppConfig, AppError, AppPaths, AppState, ConfigRepository, FeedSource, HistoryRecord,
    LockScreenOutcome, MonitorInfo, StateRepository, SystemActions, WallpaperEntry,
    WallpaperFitMode, WallpaperPlatform, WallpaperTarget,
};

use crate::cache::{
    CacheStats, DiskCache, EvictionReport, cleanup_old_lock_screen_files, stage_lock_screen_image,
};
use crate::http::{NetRuntime, ProxyConfig};
use crate::model::{FeedPage, FeedQuery, WallpaperItem as CoreWallpaperItem};
use crate::{RotationScheduler, lock_unpoisoned};

pub use gateway::FeedGateway;
use gateway::ProviderGateway;
use types::ServiceState;
pub use types::{
    GalleryStateFlags, LockScreenBusyGuard, RotationRequest, ServiceSnapshot, SidebarSummary,
    TraySummary,
};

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

    fn mutate_state_if(
        &self,
        bump_rev: bool,
        should_skip: impl FnOnce(&AppState) -> bool,
        update: impl FnOnce(&mut AppState) -> bool,
    ) -> Result<(), AppError> {
        let _persistence = lock_unpoisoned(&self.state_persistence);
        let mut candidate = {
            let guard = lock_unpoisoned(&self.state);
            if should_skip(&guard.snapshot.state) {
                return Ok(());
            }
            guard.snapshot.state.clone()
        };
        if update(&mut candidate) {
            self.state_repository.save(&candidate)?;
            let mut guard = lock_unpoisoned(&self.state);
            guard.snapshot.state = candidate;
            if bump_rev {
                guard.state_rev = guard.state_rev.wrapping_add(1);
            }
        }
        Ok(())
    }

    pub fn toggle_favorite(&self, entry: WallpaperEntry) -> Result<bool, AppError> {
        self.mutate_state(true, |state| state.toggle_favorite(entry))
    }

    pub fn blacklist_key(&self, key: impl Into<String>) -> Result<(), AppError> {
        let key = key.into();
        let _persistence = lock_unpoisoned(&self.state_persistence);
        let mut candidate = {
            let guard = lock_unpoisoned(&self.state);
            let s = &guard.snapshot.state;
            if s.blacklist.contains(&key) && !s.favorites.iter().any(|fav| fav.key == key) {
                return Ok(());
            }
            s.clone()
        };
        candidate.blacklist_key(key);
        self.state_repository.save(&candidate)?;
        let mut guard = lock_unpoisoned(&self.state);
        guard.snapshot.state = candidate;
        guard.state_rev = guard.state_rev.wrapping_add(1);
        Ok(())
    }

    pub fn remove_blacklist(&self, key: &str) -> Result<(), AppError> {
        self.mutate_state_if(
            true,
            |s| !s.blacklist.contains(key),
            |state| state.blacklist.remove(key),
        )
    }

    pub fn clear_blacklist(&self) -> Result<(), AppError> {
        self.mutate_state_if(
            true,
            |s| s.blacklist.is_empty(),
            |state| {
                let changed = !state.blacklist.is_empty();
                state.clear_blacklist();
                changed
            },
        )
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
        if query.trim().is_empty() {
            return Ok(());
        }
        self.mutate_state_if(
            false,
            |s| s.recent_searches.is_empty(),
            |state| {
                let prev_len = state.recent_searches.len();
                state.remove_recent_search(query);
                state.recent_searches.len() != prev_len
            },
        )
    }

    pub fn clear_recent_searches(&self) -> Result<(), AppError> {
        self.mutate_state_if(
            false,
            |s| s.recent_searches.is_empty(),
            |state| {
                let changed = !state.recent_searches.is_empty();
                state.clear_recent_searches();
                changed
            },
        )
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
}
