use std::fs;
use std::path::{Path, PathBuf};

use app_domain::{AppConfig, AppError, ConfigRepository as _};

use crate::StoreError;
use crate::atomic::{atomic_write, backup_corrupted_file};

pub use app_domain::{
    MAX_ORIGINAL_CACHE_MB, MAX_THUMB_CACHE_MB, MIN_ORIGINAL_CACHE_MB, MIN_THUMB_CACHE_MB,
    ProxyMode, RotationInterval, RotationSource, ThemeMode, WallhavenSorting, WallpaperFitMode,
    WindowBackdropMode,
};

pub trait ConfigFileExt {
    fn load(path: &Path) -> Self;
    fn save(&self, path: &Path) -> Result<(), StoreError>;
}

#[derive(Debug, Clone)]
pub struct FileConfigRepository {
    path: PathBuf,
}

impl FileConfigRepository {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl app_domain::ConfigRepository for FileConfigRepository {
    fn load(&self) -> AppConfig {
        match fs::read_to_string(&self.path) {
            Ok(raw) => match toml::from_str::<AppConfig>(&raw) {
                Ok(mut config) => {
                    config.sanitize();
                    config
                }
                Err(error) => {
                    tracing::warn!(path = %self.path.display(), %error, "invalid config.toml; backing up and using defaults");
                    backup_corrupted_file(&self.path);
                    AppConfig::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => AppConfig::default(),
            Err(error) => {
                tracing::warn!(path = %self.path.display(), %error, "failed to read config.toml; using defaults");
                AppConfig::default()
            }
        }
    }

    fn save(&self, config: &AppConfig) -> Result<(), AppError> {
        let mut sanitized = config.clone();
        sanitized.sanitize();
        let text = toml::to_string_pretty(&sanitized)
            .map_err(|error| AppError::Store(error.to_string()))?;
        atomic_write(&self.path, text.as_bytes())
            .map_err(|error| AppError::Store(error.to_string()))?;
        Ok(())
    }
}

impl ConfigFileExt for AppConfig {
    fn load(path: &Path) -> Self {
        FileConfigRepository::new(path.to_path_buf()).load()
    }

    fn save(&self, path: &Path) -> Result<(), StoreError> {
        let mut sanitized = self.clone();
        sanitized.sanitize();
        let text = toml::to_string_pretty(&sanitized)?;
        atomic_write(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_path(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir()
            .join(format!("walldeck_cfg_{label}_{nanos}"))
            .join("config.toml")
    }

    #[test]
    fn roundtrips_and_sanitizes_config() {
        let path = temp_path("roundtrip");
        let repository = FileConfigRepository::new(path.clone());
        let config = AppConfig {
            thumb_cache_limit_mb: 99999,
            original_cache_limit_mb: 1,
            rotation_interval: RotationInterval::Min30,
            proxy_mode: ProxyMode::Custom,
            custom_proxy_url: "  http://127.0.0.1:7890  ".to_string(),
            wallhaven_purity: "110".to_string(),
            ..AppConfig::default()
        };
        repository.save(&config).unwrap();
        let loaded = repository.load();
        assert_eq!(loaded.thumb_cache_limit_mb, MAX_THUMB_CACHE_MB);
        assert_eq!(loaded.original_cache_limit_mb, MIN_ORIGINAL_CACHE_MB);
        assert_eq!(loaded.rotation_interval, RotationInterval::Min30);
        assert_eq!(loaded.proxy_mode, ProxyMode::Custom);
        assert_eq!(loaded.custom_proxy_url, "http://127.0.0.1:7890");
        assert_eq!(loaded.wallhaven_purity, "100");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn corrupted_config_backs_up_and_recovers_defaults() {
        let path = temp_path("corrupt");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "not valid = [toml").unwrap();
        let loaded = FileConfigRepository::new(path.clone()).load();
        assert_eq!(loaded, AppConfig::default());
        assert!(path.with_file_name("config.toml.bak").exists());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn loads_legacy_partial_config_with_defaults() {
        let path = temp_path("legacy");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let legacy = r#"
rotation_enabled = false
rotation_interval = "min30"
rotation_source = "wallhaven"
default_fit = "fit"
proxy_mode = "direct"
wallhaven_sorting = "hot"
"#;
        fs::write(&path, legacy).unwrap();
        let loaded = FileConfigRepository::new(path.clone()).load();
        assert!(!loaded.rotation_enabled);
        assert_eq!(loaded.rotation_interval, RotationInterval::Min30);
        assert_eq!(loaded.rotation_source, RotationSource::Wallhaven);
        assert_eq!(loaded.default_fit, WallpaperFitMode::Fit);
        assert_eq!(loaded.proxy_mode, ProxyMode::Direct);
        assert_eq!(loaded.wallhaven_sorting, WallhavenSorting::Hot);
        assert_eq!(loaded.theme_mode, ThemeMode::System);
        assert_eq!(loaded.backdrop_mode, WindowBackdropMode::None);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
