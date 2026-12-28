use std::fs;
use std::path::PathBuf;

use crate::StoreError;

pub const APP_DIR_NAME: &str = "Walldeck";

/// Strictly separates roaming user configuration/state (`%APPDATA%\Walldeck`)
/// from local cache, saved downloads, and logs (`%LOCALAPPDATA%\Walldeck`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub roaming_dir: PathBuf,
    pub local_dir: PathBuf,
    pub config_file: PathBuf,
    pub state_file: PathBuf,
    pub thumbs_dir: PathBuf,
    pub wallpapers_dir: PathBuf,
    pub downloads_dir: PathBuf,
    pub logs_dir: PathBuf,
}

impl AppPaths {
    pub fn from_env() -> Result<Self, StoreError> {
        let roaming_root = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .ok_or(StoreError::MissingEnvVar("APPDATA"))?;
        let local_root = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or(StoreError::MissingEnvVar("LOCALAPPDATA"))?;
        Ok(Self::from_roots(roaming_root, local_root))
    }

    pub fn from_roots(roaming_root: PathBuf, local_root: PathBuf) -> Self {
        let roaming_dir = roaming_root.join(APP_DIR_NAME);
        let local_dir = local_root.join(APP_DIR_NAME);
        let cache_dir = local_dir.join("cache");
        Self {
            config_file: roaming_dir.join("config.toml"),
            state_file: roaming_dir.join("state.json"),
            thumbs_dir: cache_dir.join("thumbs"),
            wallpapers_dir: local_dir.join("wallpapers"),
            downloads_dir: local_dir.join("downloads"),
            logs_dir: local_dir.join("logs"),
            roaming_dir,
            local_dir,
        }
    }

    pub fn ensure_dirs(&self) -> Result<(), StoreError> {
        for dir in [
            &self.roaming_dir,
            &self.local_dir,
            &self.thumbs_dir,
            &self.wallpapers_dir,
            &self.downloads_dir,
            &self.logs_dir,
        ] {
            fs::create_dir_all(dir).map_err(|source| StoreError::Io {
                path: dir.display().to_string(),
                source,
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolates_roaming_and_local_paths() {
        let paths = AppPaths::from_roots(PathBuf::from("R:\\Roaming"), PathBuf::from("L:\\Local"));
        assert_eq!(paths.config_file, PathBuf::from("R:\\Roaming\\Walldeck\\config.toml"));
        assert_eq!(paths.state_file, PathBuf::from("R:\\Roaming\\Walldeck\\state.json"));
        assert_eq!(paths.thumbs_dir, PathBuf::from("L:\\Local\\Walldeck\\cache\\thumbs"));
        assert_eq!(paths.wallpapers_dir, PathBuf::from("L:\\Local\\Walldeck\\wallpapers"));
        assert_eq!(paths.downloads_dir, PathBuf::from("L:\\Local\\Walldeck\\downloads"));
        assert_eq!(paths.logs_dir, PathBuf::from("L:\\Local\\Walldeck\\logs"));
    }
}
