use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use app_domain::{AppConfig, AppPaths, AppState, MonitorInfo, RotationSource, WallpaperFitMode};

use crate::RotationScheduler;
use crate::model::{FeedQuery, WallpaperItem as CoreWallpaperItem};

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

#[must_use = "releasing the lock-screen guard immediately allows concurrent updates"]
pub struct LockScreenBusyGuard(pub(super) Arc<AtomicBool>);

impl Drop for LockScreenBusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(super) struct ServiceState {
    pub(super) snapshot: ServiceSnapshot,
    pub(super) state_rev: u64,
    pub(super) config_rev: u64,
    pub(super) scheduler_rev: u64,
}
