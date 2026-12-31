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
    #[error("platform worker thread stopped unexpectedly")]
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
mod util;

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

#[cfg(windows)]
fn system32_executable(name: &str) -> std::path::PathBuf {
    std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"))
        .join("System32")
        .join(name)
}

#[cfg(windows)]
fn explorer_executable() -> std::path::PathBuf {
    std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"))
        .join("explorer.exe")
}

/// Validates an external URL before passing it to the OS handler.
pub fn validate_external_url(url: &str) -> Result<&str, PlatformError> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    let has_http_scheme = lower.starts_with("https://") || lower.starts_with("http://");
    let has_unsafe_chars = trimmed
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '<' | '>'));
    if !has_http_scheme || has_unsafe_chars || trimmed.len() <= 8 {
        return Err(PlatformError::Win32 {
            context: "validate_external_url",
            message: "only well-formed http/https URLs are allowed".to_string(),
        });
    }
    Ok(trimmed)
}

/// Opens a folder in Windows File Explorer. If `path` is a file, reveals it instead
/// so executables/scripts are never accidentally launched.
pub fn open_path_in_explorer(path: &Path) -> Result<(), PlatformError> {
    if !path.exists() {
        return Err(PlatformError::FileNotFound(path.display().to_string()));
    }
    if path.is_file() {
        return reveal_file_in_explorer(path);
    }
    #[cfg(windows)]
    {
        let abs = std::path::absolute(path)?;
        let clean = strip_extended_prefix(&abs);
        std::process::Command::new(explorer_executable())
            .arg(clean)
            .spawn()?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::Win32 {
            context: "open_path_in_explorer",
            message: "explorer integration is only supported on Windows".to_string(),
        })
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
        if clean.contains('"') || clean.chars().any(char::is_control) || clean.ends_with('\\') {
            return Err(PlatformError::Win32 {
                context: "reveal_file_in_explorer",
                message: "path contains invalid characters for explorer /select".to_string(),
            });
        }
        // `explorer.exe /select,"path"` requires raw_arg so spaces are preserved properly.
        std::process::Command::new(explorer_executable())
            .raw_arg(format!("/select,\"{clean}\""))
            .spawn()?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(path);
        Err(PlatformError::Win32 {
            context: "reveal_file_in_explorer",
            message: "explorer integration is only supported on Windows".to_string(),
        })
    }
}

/// Opens an `http://` or `https://` URL in the user's default browser.
/// Rejects any other URI scheme, whitespace, quotes, or control characters.
pub fn open_url_in_browser(url: &str) -> Result<(), PlatformError> {
    let trimmed = validate_external_url(url)?;
    #[cfg(windows)]
    {
        std::process::Command::new(system32_executable("rundll32.exe"))
            .args(["url.dll,FileProtocolHandler", trimmed])
            .spawn()?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = trimmed;
        Err(PlatformError::Win32 {
            context: "open_url_in_browser",
            message: "browser launch helper is only supported on Windows".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::validate_external_url;

    #[test]
    fn validates_external_urls_strictly() {
        assert_eq!(
            validate_external_url(" HTTPS://example.com/a ").unwrap(),
            "HTTPS://example.com/a"
        );
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("file:///C:/Windows").is_err());
        assert!(validate_external_url("https://example.com/a b").is_err());
        assert!(validate_external_url("https://example.com/\"evil\"").is_err());
        assert!(validate_external_url("https://example.com/\nfoo").is_err());
    }
}
