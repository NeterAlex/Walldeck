use std::borrow::Cow;
use std::io::Write;
use std::path::PathBuf;

use app_domain::{AppConfig, AppError};

use crate::file_store::AtomicFileStore;

#[derive(Debug, Clone)]
pub struct FileConfigRepository {
    store: AtomicFileStore,
}

impl FileConfigRepository {
    pub fn new(path: PathBuf) -> Self {
        Self {
            store: AtomicFileStore::new(
                path,
                "config.toml",
                "配置文件此前读取失败，已进入只读保护模式以避免覆盖原文件；请检查权限后重启",
            ),
        }
    }
}

impl app_domain::ConfigRepository for FileConfigRepository {
    fn load(&self) -> AppConfig {
        self.store.load(
            |raw| {
                let text = std::str::from_utf8(raw)
                    .map_err(|err| format!("invalid UTF-8 in config.toml: {err}"))?;
                toml::from_str::<AppConfig>(text).map_err(|err| err.to_string())
            },
            AppConfig::sanitize,
        )
    }

    fn save(&self, config: &AppConfig) -> Result<(), AppError> {
        let sanitized: Cow<'_, AppConfig> = if config.needs_sanitize() {
            let mut copy = config.clone();
            copy.sanitize();
            Cow::Owned(copy)
        } else {
            Cow::Borrowed(config)
        };
        let text = toml::to_string_pretty(sanitized.as_ref())
            .map_err(|error| AppError::Store(error.to_string()))?;
        self.store.save(|writer| writer.write_all(text.as_bytes()))
    }

    fn is_read_only_degraded(&self) -> bool {
        self.store.is_read_only_degraded()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use app_domain::{
        ConfigRepository as _, MAX_THUMB_CACHE_MB, MIN_ORIGINAL_CACHE_MB, ProxyMode,
        RotationInterval, RotationSource, ThemeMode, WallhavenSorting, WallpaperFitMode,
        WindowBackdropMode,
    };

    use super::*;

    fn temp_path(label: &str) -> PathBuf {
        crate::atomic::unique_temp_path(&format!("cfg_{label}")).join("config.toml")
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
        assert_eq!(loaded.motion_mode, app_domain::MotionMode::System);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn read_only_degraded_blocks_save_on_unreadable_config() {
        use app_domain::ConfigRepository as _;

        let dir_as_file = temp_path("dir_as_config");
        fs::create_dir_all(&dir_as_file).unwrap();
        let repo = FileConfigRepository::new(dir_as_file.clone());
        assert!(!repo.is_read_only_degraded());

        // Reading a directory triggers a non-NotFound I/O error -> read-only protection.
        let loaded = repo.load();
        assert_eq!(loaded, AppConfig::default());
        assert!(repo.is_read_only_degraded());
        assert!(matches!(repo.save(&loaded), Err(AppError::Store(_))));

        // Replacing the unreadable directory with a valid file clears degraded mode on reload.
        fs::remove_dir_all(&dir_as_file).unwrap();
        let valid = AppConfig {
            rotation_interval: RotationInterval::Min15,
            ..AppConfig::default()
        };
        let toml_text = toml::to_string_pretty(&valid).unwrap();
        fs::write(&dir_as_file, toml_text).unwrap();
        let recovered = repo.load();
        assert!(!repo.is_read_only_degraded());
        assert_eq!(recovered.rotation_interval, RotationInterval::Min15);
        assert!(repo.save(&recovered).is_ok());

        let _ = fs::remove_dir_all(dir_as_file.parent().unwrap());
    }
}
