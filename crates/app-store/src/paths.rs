pub use app_domain::{APP_DIR_NAME, AppPaths};

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::AppPaths;

    #[test]
    fn isolates_roaming_and_local_paths() {
        let paths = AppPaths::from_roots(PathBuf::from(r"R:\Roaming"), PathBuf::from(r"L:\Local"));
        assert_eq!(
            paths.config_file,
            PathBuf::from(r"R:\Roaming\Walldeck\config.toml")
        );
        assert_eq!(
            paths.state_file,
            PathBuf::from(r"R:\Roaming\Walldeck\state.json")
        );
        assert_eq!(
            paths.thumbs_dir,
            PathBuf::from(r"L:\Local\Walldeck\cache\thumbs")
        );
        assert_eq!(
            paths.wallpapers_dir,
            PathBuf::from(r"L:\Local\Walldeck\wallpapers")
        );
        assert_eq!(
            paths.downloads_dir,
            PathBuf::from(r"L:\Local\Walldeck\downloads")
        );
        assert_eq!(paths.logs_dir, PathBuf::from(r"L:\Local\Walldeck\logs"));
    }
}
