pub use app_domain::{APP_DIR_NAME, AppPaths};

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::AppPaths;

    #[test]
    fn isolates_roaming_and_local_paths() {
        let roaming = PathBuf::from(r"R:\Roaming");
        let local = PathBuf::from(r"L:\Local");
        let paths = AppPaths::from_roots(roaming.clone(), local.clone());
        assert_eq!(
            paths.config_file,
            roaming.join("Walldeck").join("config.toml")
        );
        assert_eq!(
            paths.state_file,
            roaming.join("Walldeck").join("state.json")
        );
        assert_eq!(
            paths.thumbs_dir,
            local.join("Walldeck").join("cache").join("thumbs")
        );
        assert_eq!(
            paths.wallpapers_dir,
            local.join("Walldeck").join("wallpapers")
        );
        assert_eq!(
            paths.downloads_dir,
            local.join("Walldeck").join("downloads")
        );
        assert_eq!(paths.logs_dir, local.join("Walldeck").join("logs"));
    }
}
