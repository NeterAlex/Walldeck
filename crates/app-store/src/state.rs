use std::path::PathBuf;

use app_domain::{AppError, AppState};

use crate::file_store::AtomicFileStore;

#[derive(Debug, Clone)]
pub struct FileStateRepository {
    store: AtomicFileStore,
}

impl FileStateRepository {
    pub fn new(path: PathBuf) -> Self {
        Self {
            store: AtomicFileStore::new(
                path,
                "state.json",
                "状态文件此前读取失败，已进入只读保护模式以避免覆盖原文件；请检查权限后重启",
            ),
        }
    }
}

impl app_domain::StateRepository for FileStateRepository {
    fn load(&self) -> AppState {
        self.store.load(
            |raw| serde_json::from_slice::<AppState>(raw),
            AppState::sanitize,
        )
    }

    fn save(&self, state: &AppState) -> Result<(), AppError> {
        self.store.save(|writer| {
            serde_json::to_writer_pretty(writer, state).map_err(std::io::Error::from)
        })
    }

    fn is_read_only_degraded(&self) -> bool {
        self.store.is_read_only_degraded()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use app_domain::{MAX_HISTORY_LEN, StateRepository as _, WallpaperEntry};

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
        let path = crate::atomic::unique_temp_path("state").join("state.json");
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
        let path = crate::atomic::unique_temp_path("state_legacy").join("state.json");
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
        let dir_as_file = crate::atomic::unique_temp_path("state_degraded").join("state.json");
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

    #[test]
    fn serde_json_io_error_preserves_error_kind() {
        let io_err = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied");
        let json_err = serde_json::Error::io(io_err);
        let converted = std::io::Error::from(json_err);
        assert_eq!(converted.kind(), std::io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn read_only_degraded_clears_after_corrupt_file_backup_recovery() {
        let path = crate::atomic::unique_temp_path("state_degraded_corrupt").join("state.json");
        fs::create_dir_all(&path).unwrap();
        let repo = FileStateRepository::new(path.clone());
        let _ = repo.load();
        assert!(repo.is_read_only_degraded());

        fs::remove_dir_all(&path).unwrap();
        fs::write(&path, "{broken").unwrap();
        let recovered = repo.load();
        assert!(recovered.favorites.is_empty());
        assert!(!repo.is_read_only_degraded());
        assert!(repo.save(&recovered).is_ok());

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
