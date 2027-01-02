use std::time::Instant;

use app_domain::{
    AppError, RotationSource, ThemeTone, WallpaperEntry, WallpaperTarget, now_epoch_secs,
};

use crate::model::{FeedQuery, WallpaperItem as CoreWallpaperItem};
use crate::{
    lock_unpoisoned, mean_luminance_from_file, pick_candidate_for_tone, pick_next_candidate,
};

use super::ApplicationService;
use super::types::RotationRequest;

impl ApplicationService {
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

    pub fn probe_luminance(&self, item: &CoreWallpaperItem, limit_bytes: u64) -> Option<f32> {
        let path = self.ensure_thumbnail(item, limit_bytes).ok()?;
        mean_luminance_from_file(&path)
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
        let mut query = primary.map_or_else(FeedQuery::default, FeedQuery::for_monitor);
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

        let feed_source = request.source.feed_source();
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
