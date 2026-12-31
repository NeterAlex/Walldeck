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
    #[serde(default)]
    pub lock_screen: Option<HistoryRecord>,
    #[serde(default)]
    pub recent_searches: Vec<String>,
    pub history_cursor: Option<usize>,
}

impl AppState {
    pub fn sanitize(&mut self) {
        while self.history.len() > super::MAX_HISTORY_LEN {
            self.history.pop_back();
        }
        self.history_cursor = self.history_cursor.and_then(|index| {
            if self.history.is_empty() {
                None
            } else {
                Some(index.min(self.history.len() - 1))
            }
        });
        self.recent_searches.truncate(super::MAX_RECENT_SEARCHES);
    }

    pub fn push_recent_search(&mut self, query: &str) {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return;
        }
        let lower = trimmed.to_lowercase();
        self.recent_searches
            .retain(|existing| existing.to_lowercase() != lower);
        self.recent_searches.insert(0, trimmed.to_string());
        self.recent_searches.truncate(super::MAX_RECENT_SEARCHES);
    }

    pub fn remove_recent_search(&mut self, query: &str) {
        let lower = query.trim().to_lowercase();
        self.recent_searches
            .retain(|existing| existing.to_lowercase() != lower);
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
        self.sanitize();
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

    pub fn step_prev(&mut self) -> Option<HistoryRecord> {
        let next_index = self.prev_history_index()?;
        let record = self.history.get(next_index)?.clone();
        self.history_cursor = Some(next_index);
        self.current = Some(record.clone());
        Some(record)
    }

    pub fn step_next(&mut self) -> Option<HistoryRecord> {
        let next_index = self.history_cursor?.checked_sub(1)?;
        let record = self.history.get(next_index)?.clone();
        self.history_cursor = Some(next_index);
        self.current = Some(record.clone());
        Some(record)
    }

    pub fn protected_paths(&self) -> HashSet<PathBuf> {
        let mut paths = HashSet::new();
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
