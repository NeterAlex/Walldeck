use std::fs;
use std::path::PathBuf;

use app_domain::{AppError, AppState, StateRepository as _};

use crate::atomic::{atomic_write, backup_corrupted_file};

pub use app_domain::{HistoryRecord, MAX_HISTORY_LEN, WallpaperEntry};

pub trait StateFileExt {
    fn load(path: &std::path::Path) -> Self;
    fn save(&self, path: &std::path::Path) -> Result<(), crate::StoreError>;
}

#[derive(Debug, Clone)]
pub struct FileStateRepository {
    path: PathBuf,
    read_only_degraded: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl FileStateRepository {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            read_only_degraded: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }
}

impl app_domain::StateRepository for FileStateRepository {
    fn load(&self) -> AppState {
        match fs::read_to_string(&self.path) {
            Ok(raw) => match serde_json::from_str::<AppState>(&raw) {
                Ok(mut state) => {
                    self.read_only_degraded
                        .store(false, std::sync::atomic::Ordering::Release);
                    state.sanitize();
                    state
                }
                Err(error) => {
                    tracing::warn!(path = %self.path.display(), %error, "invalid state.json; backing up and starting empty");
                    backup_corrupted_file(&self.path);
                    AppState::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => AppState::default(),
            Err(error) => {
                self.read_only_degraded
                    .store(true, std::sync::atomic::Ordering::Release);
                tracing::error!(path = %self.path.display(), %error, "failed to read state.json; entering read-only protection mode");
                AppState::default()
            }
        }
    }

    fn save(&self, state: &AppState) -> Result<(), AppError> {
        if self
            .read_only_degraded
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return Err(AppError::Store(
                "状态文件此前读取失败，已进入只读保护模式以避免覆盖原文件；请检查权限后重启"
                    .to_string(),
            ));
        }
        let bytes =
            serde_json::to_vec_pretty(state).map_err(|error| AppError::Store(error.to_string()))?;
        atomic_write(&self.path, &bytes).map_err(|error| AppError::Store(error.to_string()))?;
        Ok(())
    }

    fn is_read_only_degraded(&self) -> bool {
        self.read_only_degraded
            .load(std::sync::atomic::Ordering::Acquire)
    }
}

impl StateFileExt for AppState {
    fn load(path: &std::path::Path) -> Self {
        FileStateRepository::new(path.to_path_buf()).load()
    }

    fn save(&self, path: &std::path::Path) -> Result<(), crate::StoreError> {
        let bytes = serde_json::to_vec_pretty(self)?;
        atomic_write(path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use app_domain::WallpaperEntry;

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
            local_path: Some(format!(r"C:\wp\{id}.jpg").into()),
            added_at_epoch_secs: 1,
            author_name: None,
            author_url: None,
            download_location: None,
        }
    }

    #[test]
    fn state_mutations_preserve_history_favorite_and_blacklist_semantics() {
        let mut state = AppState::default();
        for index in 0..60 {
            let entry = sample(&index.to_string());
            let path = entry.local_path.clone().unwrap();
            state.record_applied(entry, path, "all", index as u64);
        }
        assert_eq!(state.history.len(), MAX_HISTORY_LEN);
        assert_eq!(state.current.as_ref().unwrap().entry.id, "59");
        assert_eq!(state.step_prev().unwrap().entry.id, "58");
        assert_eq!(state.step_next().unwrap().entry.id, "59");
        let entry = sample("favorite");
        assert!(state.toggle_favorite(entry.clone()));
        state.blacklist_key(entry.key.clone());
        assert!(state.is_blacklisted(&entry.key));
        assert!(!state.is_favorite(&entry.key));
        assert!(state.toggle_favorite(entry.clone()));
        assert!(!state.is_blacklisted(&entry.key));
    }

    #[test]
    fn state_roundtrips_and_recovers_from_corruption() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir()
            .join(format!("walldeck_state_{nanos}"))
            .join("state.json");
        let repository = FileStateRepository::new(path.clone());
        let mut state = AppState::default();
        state.toggle_favorite(sample("1"));
        repository.save(&state).unwrap();
        let loaded = repository.load();
        assert_eq!(loaded.favorites.len(), 1);
        assert_eq!(loaded.favorites[0].key, "bing:1");
        fs::write(&path, "{broken").unwrap();
        let recovered = repository.load();
        assert!(recovered.favorites.is_empty());
        assert!(path.with_file_name("state.json.bak").exists());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn loads_legacy_state_without_phase2_optional_fields() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir()
            .join(format!("walldeck_state_legacy_{nanos}"))
            .join("state.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let legacy = r#"{
  "favorites": [{
    "key": "bing:old1",
    "provider_id": "bing",
    "id": "old1",
    "title": "Legacy",
    "width": 1920,
    "height": 1080,
    "thumb_url": "",
    "full_url": "",
    "page_url": "",
    "local_path": "C:\\wp\\old1.jpg",
    "added_at_epoch_secs": 10
  }],
  "blacklist": ["wallhaven:bad1"],
  "history_cursor": 0
}"#;
        fs::write(&path, legacy).unwrap();
        let loaded = FileStateRepository::new(path.clone()).load();
        assert_eq!(loaded.favorites.len(), 1);
        assert_eq!(loaded.favorites[0].author_name, None);
        assert_eq!(loaded.favorites[0].author_url, None);
        assert_eq!(loaded.favorites[0].download_location, None);
        assert!(loaded.is_blacklisted("wallhaven:bad1"));
        assert_eq!(loaded.history_cursor, None);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn read_only_degraded_blocks_save_and_recovers_after_valid_reload() {
        use app_domain::StateRepository as _;

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir_as_file = std::env::temp_dir()
            .join(format!("walldeck_state_degraded_{nanos}"))
            .join("state.json");
        fs::create_dir_all(&dir_as_file).unwrap();
        let repo = FileStateRepository::new(dir_as_file.clone());
        assert!(!repo.is_read_only_degraded());

        let loaded = repo.load();
        assert!(loaded.favorites.is_empty());
        assert!(repo.is_read_only_degraded());
        assert!(matches!(repo.save(&loaded), Err(AppError::Store(_))));

        fs::remove_dir_all(&dir_as_file).unwrap();
        let mut valid = AppState::default();
        valid.toggle_favorite(sample("ok"));
        fs::write(&dir_as_file, serde_json::to_vec_pretty(&valid).unwrap()).unwrap();
        let recovered = repo.load();
        assert!(!repo.is_read_only_degraded());
        assert_eq!(recovered.favorites.len(), 1);
        assert!(repo.save(&recovered).is_ok());

        let _ = fs::remove_dir_all(dir_as_file.parent().unwrap());
    }
}
