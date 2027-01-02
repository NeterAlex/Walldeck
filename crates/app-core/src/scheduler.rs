use std::collections::HashSet;
use std::time::{Duration, Instant};

use crate::model::WallpaperItem;

const FULLSCREEN_DEFER_DURATION: Duration = Duration::from_mins(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotationSkipReason {
    Paused,
    FullscreenBusy,
    NoCandidate,
}

/// Pure timer state machine for automatic wallpaper rotation with fullscreen deferral.
#[derive(Debug, Clone)]
pub struct RotationScheduler {
    pub enabled: bool,
    pub paused: bool,
    pub interval: Duration,
    pub next_due: Instant,
    pub last_skip: Option<RotationSkipReason>,
    paused_remaining: Option<Duration>,
}

impl RotationScheduler {
    pub fn new(enabled: bool, interval: Duration, now: Instant) -> Self {
        Self {
            enabled,
            paused: false,
            interval,
            next_due: now + interval,
            last_skip: None,
            paused_remaining: None,
        }
    }

    pub fn is_due(&self, now: Instant) -> bool {
        self.enabled && !self.paused && now >= self.next_due
    }

    pub fn update_schedule(&mut self, enabled: bool, interval: Duration, now: Instant) {
        let interval_changed = self.interval != interval;
        let newly_enabled = !self.enabled && enabled;
        self.enabled = enabled;
        self.interval = interval;
        if interval_changed || newly_enabled {
            self.next_due = now + interval;
            if self.paused {
                self.paused_remaining = Some(interval);
            }
        }
    }

    pub fn toggle_pause(&mut self) -> bool {
        self.toggle_pause_at(Instant::now())
    }

    pub(crate) fn toggle_pause_at(&mut self, now: Instant) -> bool {
        self.paused = !self.paused;
        if self.paused {
            self.paused_remaining = Some(self.next_due.saturating_duration_since(now));
            self.last_skip = Some(RotationSkipReason::Paused);
        } else {
            let remaining = self.paused_remaining.take().unwrap_or(self.interval);
            self.next_due = now + remaining;
            self.last_skip = None;
        }
        self.paused
    }

    pub fn defer_for_fullscreen(&mut self, now: Instant) {
        self.last_skip = Some(RotationSkipReason::FullscreenBusy);
        self.next_due = now + FULLSCREEN_DEFER_DURATION;
    }

    pub fn mark_applied(&mut self, now: Instant) {
        self.last_skip = None;
        self.next_due = now + self.interval;
        if self.paused {
            self.paused_remaining = Some(self.interval);
        }
    }

    pub fn mark_no_candidate(&mut self, now: Instant) {
        self.last_skip = Some(RotationSkipReason::NoCandidate);
        self.next_due = now + Duration::from_mins(10).min(self.interval);
    }

    pub fn remaining(&self, now: Instant) -> Duration {
        self.paused_remaining
            .unwrap_or_else(|| self.next_due.saturating_duration_since(now))
    }
}

pub(crate) fn is_candidate_eligible(
    item: &WallpaperItem,
    blacklist: &HashSet<String>,
    exclude_current: bool,
    current_key: Option<&str>,
) -> bool {
    !blacklist.contains(&item.key) && (!exclude_current || current_key != Some(item.key.as_str()))
}

/// Counts non-blacklisted candidates in one pass and returns `(count, exclude_current)`.
pub(crate) fn candidate_pool_info(
    candidates: &[WallpaperItem],
    blacklist: &HashSet<String>,
    current_key: Option<&str>,
) -> Option<(usize, bool)> {
    let mut non_blacklisted = 0usize;
    let mut non_current = 0usize;
    for item in candidates {
        if !blacklist.contains(&item.key) {
            non_blacklisted += 1;
            if current_key != Some(item.key.as_str()) {
                non_current += 1;
            }
        }
    }
    if non_current > 0 {
        Some((non_current, true))
    } else if non_blacklisted > 0 {
        Some((non_blacklisted, false))
    } else {
        None
    }
}

/// Selects the next valid wallpaper, skipping blacklisted items and preferring
/// a candidate different from `current_key`.
pub fn pick_next_candidate<'a>(
    candidates: &'a [WallpaperItem],
    blacklist: &HashSet<String>,
    current_key: Option<&str>,
    cursor_seed: usize,
) -> Option<&'a WallpaperItem> {
    let (count, exclude_current) = candidate_pool_info(candidates, blacklist, current_key)?;
    let target = cursor_seed % count;
    candidates
        .iter()
        .filter(|item| is_candidate_eligible(item, blacklist, exclude_current, current_key))
        .nth(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str) -> WallpaperItem {
        WallpaperItem {
            key: format!("bing:{id}"),
            provider_id: "bing".into(),
            id: id.into(),
            title: id.into(),
            width: 3840,
            height: 2160,
            thumb_url: String::new(),
            full_url: String::new(),
            fallback_full_url: None,
            page_url: String::new(),
            local_path: None,
            category: None,
            file_ext: "jpg".into(),
            author_name: None,
            author_url: None,
            download_location: None,
        }
    }

    #[test]
    fn defers_when_fullscreen_and_resets_after_apply() {
        let t0 = Instant::now();
        let mut sched = RotationScheduler::new(true, Duration::from_hours(1), t0);
        assert!(!sched.is_due(t0 + Duration::from_secs(3_599)));
        assert!(sched.is_due(t0 + Duration::from_hours(1)));

        sched.defer_for_fullscreen(t0 + Duration::from_hours(1));
        assert_eq!(sched.last_skip, Some(RotationSkipReason::FullscreenBusy));
        assert!(!sched.is_due(t0 + Duration::from_secs(3_600 + 299)));
        assert!(sched.is_due(t0 + Duration::from_secs(3_600 + 300)));

        sched.mark_applied(t0 + Duration::from_secs(3_900));
        assert_eq!(sched.last_skip, None);
        assert_eq!(
            sched.remaining(t0 + Duration::from_secs(3_900)),
            Duration::from_hours(1)
        );
    }

    #[test]
    fn candidate_picker_skips_blacklist_and_current() {
        let list = vec![item("1"), item("2"), item("3")];
        let mut bl = HashSet::new();
        bl.insert("bing:2".into());
        let picked = pick_next_candidate(&list, &bl, Some("bing:1"), 0).unwrap();
        assert_eq!(picked.id, "3");
    }

    #[test]
    fn pause_and_resume_preserves_remaining_duration() {
        let t0 = Instant::now();
        let mut sched = RotationScheduler::new(true, Duration::from_hours(1), t0);
        assert!(sched.toggle_pause());
        let rem_paused = sched.remaining(t0 + Duration::from_secs(100));
        assert!(rem_paused > Duration::from_secs(3_500));
        assert!(!sched.is_due(t0 + Duration::from_hours(2)));
        assert!(!sched.toggle_pause());
        let now = Instant::now();
        assert!(!sched.is_due(now));
        assert!(sched.remaining(now) > Duration::from_secs(3_500));
    }
}
