use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallpaperEntry {
    pub key: String,
    pub provider_id: String,
    pub id: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub thumb_url: String,
    pub full_url: String,
    pub page_url: String,
    pub local_path: Option<PathBuf>,
    pub added_at_epoch_secs: u64,
    #[serde(default)]
    pub author_name: Option<String>,
    #[serde(default)]
    pub author_url: Option<String>,
    #[serde(default)]
    pub download_location: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryRecord {
    pub entry: WallpaperEntry,
    pub local_path: PathBuf,
    pub target_desc: String,
    pub applied_at_epoch_secs: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppState {
    pub favorites: Vec<WallpaperEntry>,
    pub history: VecDeque<HistoryRecord>,
    pub blacklist: HashSet<String>,
    pub current: Option<HistoryRecord>,
    pub lock_screen: Option<HistoryRecord>,
    pub recent_searches: Vec<String>,
    pub history_cursor: Option<usize>,
}

fn retain_excluding_term(items: &mut Vec<String>, trimmed: &str) {
    let mut lower_cache: Option<String> = None;
    items.retain(|existing| {
        if existing.is_ascii() && trimmed.is_ascii() {
            !existing.eq_ignore_ascii_case(trimmed)
        } else {
            let target = lower_cache.get_or_insert_with(|| trimmed.to_lowercase());
            existing.to_lowercase() != *target
        }
    });
}

impl AppState {
    pub fn sanitize(&mut self) {
        self.history.truncate(super::MAX_HISTORY_LEN);
        self.history_cursor = self
            .history_cursor
            .and_then(|index| self.history.len().checked_sub(1).map(|max| index.min(max)));
        self.recent_searches.truncate(super::MAX_RECENT_SEARCHES);
    }

    pub fn push_recent_search(&mut self, query: &str) {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return;
        }
        retain_excluding_term(&mut self.recent_searches, trimmed);
        self.recent_searches.insert(0, trimmed.to_string());
        self.recent_searches.truncate(super::MAX_RECENT_SEARCHES);
    }

    pub fn remove_recent_search(&mut self, query: &str) {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return;
        }
        retain_excluding_term(&mut self.recent_searches, trimmed);
    }

    pub fn clear_recent_searches(&mut self) {
        self.recent_searches.clear();
    }

    pub fn is_favorite(&self, key: &str) -> bool {
        self.favorites.iter().any(|favorite| favorite.key == key)
    }

    pub fn toggle_favorite(&mut self, entry: WallpaperEntry) -> bool {
        if let Some(position) = self
            .favorites
            .iter()
            .position(|favorite| favorite.key == entry.key)
        {
            self.favorites.remove(position);
            false
        } else {
            self.blacklist.remove(&entry.key);
            self.favorites.insert(0, entry);
            true
        }
    }

    pub fn is_blacklisted(&self, key: &str) -> bool {
        self.blacklist.contains(key)
    }

    pub fn blacklist_key(&mut self, key: impl Into<String>) {
        let key = key.into();
        self.favorites.retain(|favorite| favorite.key != key);
        self.blacklist.insert(key);
    }

    pub fn remove_blacklist(&mut self, key: &str) {
        self.blacklist.remove(key);
    }

    pub fn clear_blacklist(&mut self) {
        self.blacklist.clear();
    }

    pub fn record_applied(
        &mut self,
        entry: WallpaperEntry,
        local_path: PathBuf,
        target_desc: impl Into<String>,
        applied_at_epoch_secs: u64,
    ) {
        let record = HistoryRecord {
            entry,
            local_path,
            target_desc: target_desc.into(),
            applied_at_epoch_secs,
        };
        if self
            .history
            .front()
            .is_some_and(|front| front.entry.key == record.entry.key)
        {
            self.history.pop_front();
        }
        self.history.push_front(record.clone());
        self.history.truncate(super::MAX_HISTORY_LEN);
        self.current = Some(record);
        self.history_cursor = Some(0);
    }

    pub fn record_lock_screen(
        &mut self,
        entry: WallpaperEntry,
        local_path: PathBuf,
        applied_at_epoch_secs: u64,
    ) {
        self.lock_screen = Some(HistoryRecord {
            entry,
            local_path,
            target_desc: "锁屏".to_string(),
            applied_at_epoch_secs,
        });
    }

    /// Returns the index in `history` targeted by stepping backward one entry.
    pub fn prev_history_index(&self) -> Option<usize> {
        match self.history_cursor {
            Some(index) if index + 1 < self.history.len() => Some(index + 1),
            None if !self.history.is_empty() => Some(0),
            _ => None,
        }
    }

    pub fn can_step_prev(&self) -> bool {
        self.prev_history_index().is_some()
    }

    fn step_to(&mut self, next_index: usize) -> Option<HistoryRecord> {
        let record = self.history.get(next_index)?.clone();
        self.history_cursor = Some(next_index);
        self.current = Some(record.clone());
        Some(record)
    }

    pub fn step_prev(&mut self) -> Option<HistoryRecord> {
        let next_index = self.prev_history_index()?;
        self.step_to(next_index)
    }

    pub fn step_next(&mut self) -> Option<HistoryRecord> {
        let next_index = self.history_cursor?.checked_sub(1)?;
        self.step_to(next_index)
    }

    pub fn protected_paths(&self) -> HashSet<PathBuf> {
        let capacity = self.favorites.len()
            + usize::from(self.current.is_some())
            + usize::from(self.lock_screen.is_some());
        let mut paths = HashSet::with_capacity(capacity);
        for favorite in &self.favorites {
            if let Some(path) = &favorite.local_path {
                paths.insert(path.clone());
            }
        }
        if let Some(current) = &self.current {
            paths.insert(current.local_path.clone());
        }
        if let Some(lock_screen) = &self.lock_screen {
            paths.insert(lock_screen.local_path.clone());
        }
        paths
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(id: &str, local: Option<&str>) -> WallpaperEntry {
        WallpaperEntry {
            key: format!("bing:{id}"),
            provider_id: "bing".to_string(),
            id: id.to_string(),
            title: format!("Title {id}"),
            width: 1920,
            height: 1080,
            thumb_url: String::new(),
            full_url: String::new(),
            page_url: String::new(),
            local_path: local.map(PathBuf::from),
            added_at_epoch_secs: 1,
            author_name: None,
            author_url: None,
            download_location: None,
        }
    }

    #[test]
    fn sanitize_caps_history_cursor_and_recent_searches() {
        let mut state = AppState::default();
        for i in 0..(super::super::MAX_HISTORY_LEN + 5) {
            state.history.push_back(HistoryRecord {
                entry: sample_entry(&i.to_string(), Some("a.jpg")),
                local_path: PathBuf::from("a.jpg"),
                target_desc: "all".into(),
                applied_at_epoch_secs: i as u64,
            });
        }
        state.history_cursor = Some(999);
        state.recent_searches = (0..20).map(|i| format!("q{i}")).collect();
        state.sanitize();
        assert_eq!(state.history.len(), super::super::MAX_HISTORY_LEN);
        assert_eq!(
            state.history_cursor,
            Some(super::super::MAX_HISTORY_LEN - 1)
        );
        assert_eq!(
            state.recent_searches.len(),
            super::super::MAX_RECENT_SEARCHES
        );

        state.history.clear();
        state.sanitize();
        assert_eq!(state.history_cursor, None);
    }

    #[test]
    fn recent_searches_dedup_case_insensitively_and_remove() {
        let mut state = AppState::default();
        state.push_recent_search("   ");
        assert!(state.recent_searches.is_empty());

        state.push_recent_search("Alpine");
        state.push_recent_search("Sunset");
        state.push_recent_search("  alpine  ");
        assert_eq!(state.recent_searches, vec!["alpine", "Sunset"]);

        for i in 0..12 {
            state.push_recent_search(&format!("term-{i}"));
        }
        assert_eq!(
            state.recent_searches.len(),
            super::super::MAX_RECENT_SEARCHES
        );
        assert_eq!(state.recent_searches[0], "term-11");

        state.remove_recent_search(" TERM-11 ");
        assert_eq!(state.recent_searches[0], "term-10");

        state.clear_recent_searches();
        assert!(state.recent_searches.is_empty());
    }

    #[test]
    fn favorites_and_blacklist_mutually_exclude_and_clear() {
        let mut state = AppState::default();
        let entry = sample_entry("fav1", Some("fav1.jpg"));
        assert!(!state.is_favorite(&entry.key));
        assert!(state.toggle_favorite(entry.clone()));
        assert!(state.is_favorite(&entry.key));

        state.blacklist_key(entry.key.clone());
        assert!(!state.is_favorite(&entry.key));
        assert!(state.is_blacklisted(&entry.key));

        assert!(state.toggle_favorite(entry.clone()));
        assert!(state.is_favorite(&entry.key));
        assert!(!state.is_blacklisted(&entry.key));

        assert!(!state.toggle_favorite(entry.clone()));
        assert!(!state.is_favorite(&entry.key));

        state.blacklist_key("bing:x");
        state.blacklist_key("bing:y");
        state.remove_blacklist("bing:x");
        assert!(!state.is_blacklisted("bing:x"));
        assert!(state.is_blacklisted("bing:y"));
        state.clear_blacklist();
        assert!(state.blacklist.is_empty());
    }

    #[test]
    fn record_applied_dedups_consecutive_head_and_steps_history() {
        let mut state = AppState::default();
        let a = sample_entry("a", Some("a.jpg"));
        let b = sample_entry("b", Some("b.jpg"));
        state.record_applied(a.clone(), PathBuf::from("a.jpg"), "all", 10);
        state.record_applied(a.clone(), PathBuf::from("a.jpg"), "mon1", 20);
        assert_eq!(state.history.len(), 1);
        assert_eq!(state.history[0].target_desc, "mon1");
        assert_eq!(state.history_cursor, Some(0));
        assert!(!state.can_step_prev());
        assert!(state.step_next().is_none());

        state.record_applied(b.clone(), PathBuf::from("b.jpg"), "all", 30);
        state.record_applied(a.clone(), PathBuf::from("a.jpg"), "all", 40);
        // Non-consecutive duplicate A -> B -> A must remain 3 entries.
        assert_eq!(state.history.len(), 3);
        assert_eq!(state.prev_history_index(), Some(1));
        assert_eq!(state.step_prev().unwrap().entry.key, "bing:b");
        assert_eq!(state.step_prev().unwrap().entry.key, "bing:a");
        assert!(!state.can_step_prev());
        assert!(state.step_prev().is_none());
        assert_eq!(state.step_next().unwrap().entry.key, "bing:b");
        assert_eq!(state.step_next().unwrap().entry.key, "bing:a");
        assert!(state.step_next().is_none());
    }

    #[test]
    fn protected_paths_includes_favorites_current_and_lock_screen() {
        let mut state = AppState::default();
        state.toggle_favorite(sample_entry("f", Some("fav.jpg")));
        state.toggle_favorite(sample_entry("fnopath", None));
        state.record_applied(sample_entry("c", None), PathBuf::from("cur.jpg"), "all", 1);
        state.record_lock_screen(sample_entry("l", None), PathBuf::from("lock.jpg"), 2);

        let protected = state.protected_paths();
        assert_eq!(protected.len(), 3);
        assert!(protected.contains(&PathBuf::from("fav.jpg")));
        assert!(protected.contains(&PathBuf::from("cur.jpg")));
        assert!(protected.contains(&PathBuf::from("lock.jpg")));
        assert_eq!(state.lock_screen.as_ref().unwrap().target_desc, "锁屏");
    }
}
