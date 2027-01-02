pub mod application;
pub mod cache;
pub mod http;
pub mod model;
pub mod provider;
pub mod rate_limit;
pub mod scheduler;
pub mod theme_sync;

pub use application::{
    ApplicationService, FeedGateway, GalleryStateFlags, LockScreenBusyGuard, RotationRequest,
    ServiceSnapshot, SidebarSummary, TraySummary,
};
pub use cache::{
    CacheStats, DiskCache, EvictionReport, cleanup_old_lock_screen_files, stable_hash_hex,
    stage_lock_screen_image,
};
pub use http::{NetRuntime, PreparedProxyClients, ProxyConfig, build_reqwest_client};
pub use model::{DownloadSource, FeedPage, FeedQuery, WallpaperItem, matches_all_terms};
pub use provider::bing_archive::extract_ohr_id;
pub use provider::{
    BING_ARCHIVE_MIN_YM, BingArchiveProvider, BingProvider, BoxFuture, KonachanProvider,
    LocalFolderProvider, PexelsProvider, UnsplashProvider, WallhavenProvider, WallpaperProvider,
    clamp_year_month, scan_local_folders, shift_year_month,
};
pub use rate_limit::{RetryPolicy, TokenBucket, TtlCache, parse_retry_after_secs};
pub use scheduler::{RotationScheduler, RotationSkipReason, pick_next_candidate};
pub use theme_sync::{
    ThemeTone, effective_theme_keyword, luminance_matches_tone, mean_luminance_from_file,
    pick_candidate_for_tone,
};

pub use app_domain::AppError as CoreError;

/// Acquires a mutex guard, recovering cleanly if a prior holder panicked.
pub(crate) fn lock_unpoisoned<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|err| err.into_inner())
}
