use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::atomic::{atomic_write, backup_corrupted_file};
use crate::StoreError;

pub const MAX_HISTORY_LEN: usize = 50;

pub fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallpaperEntry {
    /// Globally unique identifier in `<provider_id>:<id>` format.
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
    /// Most-recent first (`history[0]` is latest applied).
    pub history: VecDeque<HistoryRecord>,
    pub blacklist: HashSet<String>,
    pub current: Option<HistoryRecord>,
    /// Index into `history` indicating which entry is currently active on screen.
    pub history_cursor: Option<usize>,
}

impl AppState {
    pub fn load(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<Self>(&raw) {
                Ok(mut state) => {
                    while state.history.len() > MAX_HISTORY_LEN {
                        state.history.pop_back();
                    }
                    state.clamp_cursor();
                    state
                }
                Err(err) => {
                    tracing::warn!(
                        path = %path.display(),
                        error = %err,
                        "invalid state.json; backing up and starting empty"
                    );
                    backup_corrupted_file(path);
                    Self::default()
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(err) => {
                tracing::warn!(
                    path = %path.display(),
                    error = %err,
                    "failed to read state.json; starting empty"
                );
                Self::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), StoreError> {
        let bytes = serde_json::to_vec_pretty(self)?;
        atomic_write(path, &bytes)
    }

    pub fn is_favorite(&self, key: &str) -> bool {
        self.favorites.iter().any(|f| f.key == key)
    }

    /// Toggles favorite status for `entry`. Returns `true` if now favorited.
    pub fn toggle_favorite(&mut self, entry: WallpaperEntry) -> bool {
        if let Some(pos) = self.favorites.iter().position(|f| f.key == entry.key) {
            self.favorites.remove(pos);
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
        self.favorites.retain(|f| f.key != key);
        self.blacklist.insert(key);
    }

    pub fn remove_blacklist(&mut self, key: &str) {
        self.blacklist.remove(key);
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
        // Avoid duplicating consecutive identical entries at the head.
        if let Some(front) = self.history.front()
            && front.entry.key == record.entry.key
        {
            self.history.pop_front();
        }
        self.history.push_front(record.clone());
        while self.history.len() > MAX_HISTORY_LEN {
            self.history.pop_back();
        }
        self.current = Some(record);
        self.history_cursor = Some(0);
    }

    pub fn can_step_prev(&self) -> bool {
        match self.history_cursor {
            Some(idx) => idx + 1 < self.history.len(),
            None => self.history.len() > 1,
        }
    }

    /// Moves backward toward an older entry in history without duplicating it.
    pub fn step_prev(&mut self) -> Option<HistoryRecord> {
        let next_idx = match self.history_cursor {
            Some(idx) if idx + 1 < self.history.len() => idx + 1,
            None if !self.history.is_empty() => 0,
            _ => return None,
        };
        let record = self.history.get(next_idx)?.clone();
        self.history_cursor = Some(next_idx);
        self.current = Some(record.clone());
        Some(record)
    }

    /// Moves forward toward a newer entry in history.
    pub fn step_next(&mut self) -> Option<HistoryRecord> {
        let next_idx = self.history_cursor?.checked_sub(1)?;
        let record = self.history.get(next_idx)?.clone();
        self.history_cursor = Some(next_idx);
        self.current = Some(record.clone());
        Some(record)
    }

    /// Paths that should be protected from L3 original cache eviction.
    pub fn protected_paths(&self) -> HashSet<PathBuf> {
        let mut set = HashSet::new();
        for fav in &self.favorites {
            if let Some(p) = &fav.local_path {
                set.insert(p.clone());
            }
        }
        if let Some(curr) = &self.current {
            set.insert(curr.local_path.clone());
        }
        set
    }

    fn clamp_cursor(&mut self) {
        self.history_cursor = self.history_cursor.and_then(|idx| {
            if self.history.is_empty() {
                None
            } else {
                Some(idx.min(self.history.len() - 1))
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str) -> WallpaperEntry {
        WallpaperEntry {
            key: format!("bing:{id}"),
            provider_id: "bing".to_string(),
            id: id.to_string(),
            title: format!("Title {id}"),
            width: 3840,
            height: 2160,
            thumb_url: String::new(),
            full_url: String::new(),
            page_url: String::new(),
            local_path: Some(PathBuf::from(format!("C:\\wp\\{id}.jpg"))),
            added_at_epoch_secs: 1,
            author_name: None,
            author_url: None,
            download_location: None,
        }
    }

    #[test]
    fn history_caps_at_50_and_steps_back() {
        let mut state = AppState::default();
        for i in 0..60 {
            let e = sample(&i.to_string());
            let p = e.local_path.clone().unwrap();
            state.record_applied(e, p, "all", i as u64);
        }
        assert_eq!(state.history.len(), MAX_HISTORY_LEN);
        assert_eq!(state.current.as_ref().unwrap().entry.id, "59");
        assert!(state.can_step_prev());

        let prev = state.step_prev().unwrap();
        assert_eq!(prev.entry.id, "58");
        let next = state.step_next().unwrap();
        assert_eq!(next.entry.id, "59");
        assert!(state.step_next().is_none());
    }

    #[test]
    fn favorite_and_blacklist_interact_cleanly() {
        let mut state = AppState::default();
        let entry = sample("abc");
        assert!(state.toggle_favorite(entry.clone()));
        assert!(state.is_favorite("bing:abc"));

        state.blacklist_key("bing:abc");
        assert!(state.is_blacklisted("bing:abc"));
        assert!(!state.is_favorite("bing:abc"));

        // Re-favoriting lifts blacklist.
        assert!(state.toggle_favorite(entry));
        assert!(!state.is_blacklisted("bing:abc"));
    }

    #[test]
    fn persists_and_recovers_from_corruption() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir()
            .join(format!("walldeck_state_{nanos}"))
            .join("state.json");

        let mut state = AppState::default();
        state.toggle_favorite(sample("1"));
        state.save(&path).unwrap();

        let reloaded = AppState::load(&path);
        assert_eq!(reloaded.favorites.len(), 1);
        assert_eq!(reloaded.favorites[0].key, "bing:1");

        fs::write(&path, "{broken").unwrap();
        let recovered = AppState::load(&path);
        assert!(recovered.favorites.is_empty());
        assert!(path.with_file_name("state.json.bak").exists());

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
