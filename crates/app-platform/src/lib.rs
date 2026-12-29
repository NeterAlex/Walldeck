//! Windows 11 native platform adaptation layer.
//!
//! All Shell COM (`IDesktopWallpaper`) operations are isolated onto a dedicated
//! STA thread (`COINIT_APARTMENTTHREADED`) and exposed via message passing.
//! WinRT `LockScreen` updates run on short-lived MTA threads to avoid deadlocks.

use std::path::Path;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("COM/Win32 error during {context}: {message}")]
    Win32 {
        context: &'static str,
        message: String,
    },
    #[error("STA worker thread stopped unexpectedly")]
    WorkerStopped,
    #[error("wallpaper file does not exist: {0}")]
    FileNotFound(String),
    #[error("invalid window handle")]
    InvalidWindowHandle,
    #[error("lock screen personalization is blocked by Windows policy")]
    LockScreenPolicyBlocked,
    #[error("lock screen API is not supported: {0}")]
    LockScreenUnsupported(&'static str),
    #[error("lock screen update timed out")]
    LockScreenTimeout,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[cfg(windows)]
pub mod dialog;
#[cfg(windows)]
pub mod dwm;
#[cfg(windows)]
pub mod instance;
#[cfg(windows)]
pub mod lock_screen;
#[cfg(windows)]
pub mod registry;
#[cfg(windows)]
pub mod tray;
#[cfg(windows)]
pub mod wallpaper;

pub use app_domain::{
    LockScreenOutcome, MonitorInfo, MonitorProbeReport, WallpaperFit, WallpaperTarget,
    aspect_label_for, resolution_badge_for, wallhaven_ratio_for,
};
#[cfg(windows)]
pub use dialog::pick_folder_dialog;
#[cfg(windows)]
pub use dwm::{BackdropKind, apply_system_backdrop, set_immersive_dark_mode};
#[cfg(windows)]
pub use instance::SingleInstanceGuard;
#[cfg(windows)]
pub use lock_screen::{
    read_lock_screen_original_uri, set_lock_screen_image, strip_extended_prefix,
};
#[cfg(windows)]
pub use registry::{
    ThemeWatcherGuard, format_autostart_command, is_autostart_enabled,
    is_lock_screen_policy_blocked, is_lock_screen_spotlight_enabled, read_apps_use_light_theme,
    set_autostart, set_lock_screen_spotlight, spawn_theme_watcher,
};
#[cfg(windows)]
pub use tray::{TrayEvent, TrayHandle, TrayMenuState, hotkey_conflict_labels};
#[cfg(windows)]
pub use wallpaper::{DesktopWallpaperClient, DesktopWallpaperHost};

/// Opens a file or folder in Windows File Explorer.
pub fn open_path_in_explorer(path: &Path) -> Result<(), PlatformError> {
    if !path.exists() {
        return Err(PlatformError::FileNotFound(path.display().to_string()));
    }
    #[cfg(windows)]
    {
        let abs = std::path::absolute(path)?;
        let clean = strip_extended_prefix(&abs);
        std::process::Command::new("explorer.exe")
            .arg(clean)
            .spawn()?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("explorer.exe")
            .arg(path)
            .spawn()?;
        Ok(())
    }
}

/// Opens Windows File Explorer with `path` selected.
pub fn reveal_file_in_explorer(path: &Path) -> Result<(), PlatformError> {
    if !path.exists() {
        return Err(PlatformError::FileNotFound(path.display().to_string()));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let abs = std::path::absolute(path)?;
        let clean = strip_extended_prefix(&abs);
        if clean.contains('"') {
            return Err(PlatformError::Win32 {
                context: "reveal_file_in_explorer",
                message: "path contains invalid quote character".to_string(),
            });
        }
        // `explorer.exe /select,"path"` requires raw_arg so spaces are preserved properly.
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{clean}\""))
            .spawn()?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        open_path_in_explorer(path.parent().unwrap_or(path))
    }
}

/// Opens an `http://` or `https://` URL in the user's default browser.
/// Rejects any other URI scheme for safety.
pub fn open_url_in_browser(url: &str) -> Result<(), PlatformError> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err(PlatformError::Win32 {
            context: "open_url_in_browser",
            message: "only http/https URLs are allowed".to_string(),
        });
    }
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", trimmed])
        .spawn()?;
    Ok(())
}
