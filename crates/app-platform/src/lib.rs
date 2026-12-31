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
pub use lock_screen::{read_lock_screen_original_uri, set_lock_screen_image};
#[cfg(windows)]
pub use registry::{
    ThemeWatcherGuard, format_autostart_command, is_autostart_enabled,
    is_lock_screen_policy_blocked, is_lock_screen_spotlight_enabled, read_apps_use_light_theme,
    set_autostart, set_lock_screen_spotlight, spawn_theme_watcher,
};
#[cfg(windows)]
pub use tray::{TrayEvent, TrayHandle, TrayMenuState, hotkey_conflict_labels};
#[cfg(windows)]
pub use util::strip_extended_prefix;
#[cfg(windows)]
pub use wallpaper::{DesktopWallpaperClient, DesktopWallpaperHost};

#[cfg(windows)]
fn shell_execute(
    verb: windows::core::PCWSTR,
    target: &str,
    context: &'static str,
) -> Result<(), PlatformError> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::PCWSTR;

    let target_w = util::to_wide(target);
    // SAFETY: `verb` is a static NUL-terminated wide literal and `target_w` outlives the call.
    let result = unsafe {
        ShellExecuteW(
            None,
            verb,
            PCWSTR(target_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err(PlatformError::Win32 {
            context,
            message: format!("ShellExecuteW failed with code {}", result.0 as isize),
        });
    }
    Ok(())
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
        shell_execute(
            windows::core::w!("explore"),
            &clean,
            "ShellExecuteW(explore)",
        )
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::Win32 {
            context: "open_path_in_explorer",
            message: "explorer integration is only supported on Windows".to_string(),
        })
    }
}

/// Opens Windows File Explorer with `path` selected using `SHOpenFolderAndSelectItems`
/// so no command-line quoting is needed.
pub fn reveal_file_in_explorer(path: &Path) -> Result<(), PlatformError> {
    if !path.exists() {
        return Err(PlatformError::FileNotFound(path.display().to_string()));
    }
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::{ILCreateFromPathW, SHOpenFolderAndSelectItems};
        use windows::core::PCWSTR;

        let _com = util::ensure_com_for_shell();
        let abs = std::path::absolute(path)?;
        let clean = strip_extended_prefix(&abs);
        let wide = util::to_wide(&clean);
        // SAFETY: `wide` is NUL-terminated and lives across the call; returned PIDL is owned by `PidlGuard`.
        let pidl = util::PidlGuard(unsafe { ILCreateFromPathW(PCWSTR(wide.as_ptr())) });
        if pidl.0.is_null() {
            return Err(PlatformError::Win32 {
                context: "ILCreateFromPathW",
                message: std::io::Error::last_os_error().to_string(),
            });
        }
        // SAFETY: `pidl.0` is a valid PIDL freed by `PidlGuard` strictly after this call returns.
        unsafe { SHOpenFolderAndSelectItems(pidl.0.cast_const(), None, 0) }
            .map_err(|err| util::win32_err("SHOpenFolderAndSelectItems", err))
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
        shell_execute(windows::core::w!("open"), trimmed, "ShellExecuteW(open)")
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

/// Displays a native modal error dialog on Windows (used for fatal startup errors
/// in release builds compiled with `windows_subsystem = "windows"`).
pub fn show_error_dialog(title: &str, message: &str) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        use windows::core::PCWSTR;

        let title_w = util::to_wide(title);
        let msg_w = util::to_wide(message);
        // SAFETY: Both `title_w` and `msg_w` are NUL-terminated UTF-16 buffers valid for the call.
        unsafe {
            let _ = MessageBoxW(
                None,
                PCWSTR(msg_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (title, message);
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
        assert!(validate_external_url("https://example.com/<tag>").is_err());
        assert!(validate_external_url("https://").is_err());
        assert!(validate_external_url("http://a").is_err());
        assert_eq!(validate_external_url("http://ab").unwrap(), "http://ab");
    }
}
