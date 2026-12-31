use std::path::{Path, PathBuf};

use app_domain::{
    AppError, LockScreenOutcome, SystemActions, WallpaperFit, WallpaperPlatform, WallpaperTarget,
};
use app_platform::{
    DesktopWallpaperClient, MonitorInfo, PlatformError, WallpaperFit as PlatformWallpaperFit,
    WallpaperTarget as PlatformWallpaperTarget, open_path_in_explorer, open_url_in_browser,
    pick_folder_dialog, reveal_file_in_explorer, set_autostart, set_lock_screen_image,
};

#[derive(Clone)]
pub struct WindowsWallpaperPlatform {
    wallpaper: DesktopWallpaperClient,
}

impl WindowsWallpaperPlatform {
    pub fn new(wallpaper: DesktopWallpaperClient) -> Self {
        Self { wallpaper }
    }
}

impl WallpaperPlatform for WindowsWallpaperPlatform {
    fn list_monitors(&self) -> Result<Vec<MonitorInfo>, AppError> {
        self.wallpaper
            .list_active_monitors()
            .map_err(|error| AppError::Platform(error.to_string()))
    }

    fn is_user_busy_fullscreen(&self) -> Result<bool, AppError> {
        self.wallpaper
            .is_user_busy_fullscreen()
            .map_err(|error| AppError::Platform(error.to_string()))
    }

    fn apply_wallpaper(
        &self,
        target: WallpaperTarget,
        path: &Path,
        fit: WallpaperFit,
    ) -> Result<(), AppError> {
        let platform_target = match target {
            WallpaperTarget::All => PlatformWallpaperTarget::All,
            WallpaperTarget::Monitor(id) => PlatformWallpaperTarget::Monitor(id),
            WallpaperTarget::Span => PlatformWallpaperTarget::Span,
        };
        let platform_fit = match fit {
            WallpaperFit::Fill => PlatformWallpaperFit::Fill,
            WallpaperFit::Fit => PlatformWallpaperFit::Fit,
            WallpaperFit::Center => PlatformWallpaperFit::Center,
            WallpaperFit::Span => PlatformWallpaperFit::Span,
        };
        self.wallpaper
            .set_wallpaper(platform_target, path, platform_fit)
            .map_err(|error| AppError::Platform(error.to_string()))
    }

    fn apply_lock_screen(&self, path: &Path) -> Result<LockScreenOutcome, AppError> {
        set_lock_screen_image(path).map_err(|error| match error {
            PlatformError::LockScreenPolicyBlocked => AppError::LockScreenPolicyBlocked,
            PlatformError::LockScreenTimeout => AppError::LockScreenTimeout,
            PlatformError::LockScreenUnsupported(reason) => {
                AppError::LockScreenUnsupported(reason.to_string())
            }
            other => AppError::Platform(other.to_string()),
        })
    }
}

#[derive(Default)]
pub struct WindowsSystemActions;

impl WindowsSystemActions {
    pub fn new() -> Self {
        Self
    }
}

impl SystemActions for WindowsSystemActions {
    fn apply_autostart(&self, enabled: bool) -> Result<(), AppError> {
        let executable = std::env::current_exe()?;
        set_autostart(enabled, &executable).map_err(|error| AppError::Platform(error.to_string()))
    }

    fn open_logs_dir(&self, logs_dir: &Path) -> Result<(), AppError> {
        std::fs::create_dir_all(logs_dir)?;
        open_path_in_explorer(logs_dir).map_err(|error| AppError::Platform(error.to_string()))
    }

    fn open_dir(&self, dir: &Path) -> Result<(), AppError> {
        open_path_in_explorer(dir).map_err(|error| AppError::Platform(error.to_string()))
    }

    fn reveal_file(&self, path: &Path) -> Result<(), AppError> {
        reveal_file_in_explorer(path).map_err(|error| AppError::Platform(error.to_string()))
    }

    fn open_external_url(&self, url: &str) -> Result<(), AppError> {
        open_url_in_browser(url).map_err(|error| AppError::Platform(error.to_string()))
    }

    fn pick_folder(&self, owner_hwnd: Option<isize>) -> Result<Option<PathBuf>, AppError> {
        pick_folder_dialog(owner_hwnd).map_err(|error| AppError::Platform(error.to_string()))
    }
}
