//! Windows 11 native platform adaptation layer.
//!
//! All Shell COM (`IDesktopWallpaper`) operations are isolated onto a dedicated
//! STA thread (`COINIT_APARTMENTTHREADED`) and exposed via message passing.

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
pub mod registry;
#[cfg(windows)]
pub mod tray;
#[cfg(windows)]
pub mod wallpaper;

pub use app_domain::{
    MonitorInfo, MonitorProbeReport, WallpaperFit, WallpaperTarget, aspect_label_for,
    resolution_badge_for, wallhaven_ratio_for,
};
#[cfg(windows)]
pub use dialog::pick_folder_dialog;
#[cfg(windows)]
pub use dwm::{BackdropKind, apply_system_backdrop, set_immersive_dark_mode};
#[cfg(windows)]
pub use instance::SingleInstanceGuard;
#[cfg(windows)]
pub use registry::{
    ThemeWatcherGuard, format_autostart_command, is_autostart_enabled, read_apps_use_light_theme,
    set_autostart, spawn_theme_watcher,
};
#[cfg(windows)]
pub use tray::{TrayEvent, TrayHandle, TrayMenuState};
#[cfg(windows)]
pub use wallpaper::{DesktopWallpaperClient, DesktopWallpaperHost};

/// Opens a file or folder in Windows File Explorer.
pub fn open_path_in_explorer(path: &Path) -> Result<(), PlatformError> {
    std::process::Command::new("explorer.exe")
        .arg(path)
        .spawn()?;
    Ok(())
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
