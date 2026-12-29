use std::path::Path;
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, WAIT_OBJECT_0};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_NOTIFY, KEY_QUERY_VALUE, KEY_SET_VALUE,
    REG_DWORD, REG_EXPAND_SZ, REG_NOTIFY_CHANGE_LAST_SET, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
    RegDeleteValueW, RegNotifyChangeKeyValue, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};
use windows::core::PCWSTR;

use crate::PlatformError;

const RUN_KEY_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE_NAME: &str = "Walldeck";
const PERSONALIZE_KEY_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const APPS_USE_LIGHT_THEME_VALUE: &str = "AppsUseLightTheme";
const LOCK_POLICY_KEY_PATH: &str = "SOFTWARE\\Policies\\Microsoft\\Windows\\Personalization";
const NO_CHANGING_LOCK_SCREEN_VALUE: &str = "NoChangingLockScreen";
const LOCK_SCREEN_POLICY_IMAGE_VALUE: &str = "LockScreenImage";
const CONTENT_DELIVERY_KEY_PATH: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager";
const ROTATING_LOCK_SCREEN_VALUE: &str = "RotatingLockScreenEnabled";

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Formats the quoted executable command line stored in HKCU Run.
pub fn format_autostart_command(exe_path: &Path) -> String {
    format!("\"{}\"", exe_path.display())
}

struct HkeyGuard(HKEY);

impl Drop for HkeyGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

pub fn is_autostart_enabled() -> bool {
    let subkey = to_wide(RUN_KEY_PATH);
    let value_name = to_wide(RUN_VALUE_NAME);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if status.is_err() {
        return false;
    }
    let _guard = HkeyGuard(hkey);
    let mut size = 0u32;
    unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            None,
            None,
            Some(&mut size),
        )
        .is_ok()
            && size > 0
    }
}

pub fn set_autostart(enabled: bool, exe_path: &Path) -> Result<(), PlatformError> {
    let subkey = to_wide(RUN_KEY_PATH);
    let value_name = to_wide(RUN_VALUE_NAME);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if status.is_err() {
        return Err(PlatformError::Win32 {
            context: "RegOpenKeyExW(HKCU Run)",
            message: format!("Win32 error code {}", status.0),
        });
    }
    let _guard = HkeyGuard(hkey);

    if enabled {
        let cmd = format_autostart_command(exe_path);
        let cmd_w = to_wide(&cmd);
        let bytes = unsafe {
            std::slice::from_raw_parts(cmd_w.as_ptr().cast::<u8>(), cmd_w.len() * size_of::<u16>())
        };
        let status = unsafe {
            RegSetValueExW(
                hkey,
                PCWSTR(value_name.as_ptr()),
                Some(0),
                REG_SZ,
                Some(bytes),
            )
        };
        if status.is_err() {
            return Err(PlatformError::Win32 {
                context: "RegSetValueExW(Walldeck)",
                message: format!("Win32 error code {}", status.0),
            });
        }
    } else {
        let status = unsafe { RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr())) };
        if status.is_err() && status != ERROR_FILE_NOT_FOUND {
            return Err(PlatformError::Win32 {
                context: "RegDeleteValueW(Walldeck)",
                message: format!("Win32 error code {}", status.0),
            });
        }
    }
    Ok(())
}

fn read_reg_dword(root: HKEY, subkey: &str, value_name: &str) -> Option<u32> {
    let subkey_w = to_wide(subkey);
    let value_w = to_wide(value_name);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if status.is_err() {
        return None;
    }
    let _guard = HkeyGuard(hkey);
    let mut data: u32 = 0;
    let mut size: u32 = size_of::<u32>() as u32;
    let mut kind = REG_VALUE_TYPE::default();
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_w.as_ptr()),
            None,
            Some(&mut kind),
            Some((&mut data as *mut u32).cast::<u8>()),
            Some(&mut size),
        )
    };
    (status.is_ok() && kind == REG_DWORD && size == size_of::<u32>() as u32).then_some(data)
}

fn read_reg_non_empty_sz(root: HKEY, subkey: &str, value_name: &str) -> bool {
    let subkey_w = to_wide(subkey);
    let value_w = to_wide(value_name);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if status.is_err() {
        return false;
    }
    let _guard = HkeyGuard(hkey);
    let mut kind = REG_VALUE_TYPE::default();
    let mut byte_len = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_w.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut byte_len),
        )
    };
    if status.is_err() || (kind != REG_SZ && kind != REG_EXPAND_SZ) || byte_len == 0 {
        return false;
    }
    let mut buf = vec![0u16; (byte_len as usize).div_ceil(size_of::<u16>())];
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_w.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr().cast::<u8>()),
            Some(&mut byte_len),
        )
    };
    if status.is_err() {
        return false;
    }
    let len_u16 = (byte_len as usize / size_of::<u16>()).min(buf.len());
    let end = buf[..len_u16]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(len_u16);
    !String::from_utf16_lossy(&buf[..end]).trim().is_empty()
}

/// Returns `true` when enterprise Group Policy or MDM locks the lock screen image.
pub fn is_lock_screen_policy_blocked() -> bool {
    read_reg_dword(
        HKEY_LOCAL_MACHINE,
        LOCK_POLICY_KEY_PATH,
        NO_CHANGING_LOCK_SCREEN_VALUE,
    ) == Some(1)
        || read_reg_non_empty_sz(
            HKEY_LOCAL_MACHINE,
            LOCK_POLICY_KEY_PATH,
            LOCK_SCREEN_POLICY_IMAGE_VALUE,
        )
}

/// Returns `true` when Windows Spotlight rotation is enabled for the lock screen.
pub fn is_lock_screen_spotlight_enabled() -> bool {
    read_reg_dword(
        HKEY_CURRENT_USER,
        CONTENT_DELIVERY_KEY_PATH,
        ROTATING_LOCK_SCREEN_VALUE,
    ) == Some(1)
}

/// Enables or disables Windows Spotlight lock screen rotation.
pub fn set_lock_screen_spotlight(enabled: bool) -> Result<(), PlatformError> {
    let subkey = to_wide(CONTENT_DELIVERY_KEY_PATH);
    let value_name = to_wide(ROTATING_LOCK_SCREEN_VALUE);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if status.is_err() {
        return Err(PlatformError::Win32 {
            context: "RegOpenKeyExW(ContentDeliveryManager)",
            message: format!("Win32 error code {}", status.0),
        });
    }
    let _guard = HkeyGuard(hkey);
    let value: u32 = u32::from(enabled);
    let status = unsafe {
        RegSetValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            Some(0),
            REG_DWORD,
            Some(&value.to_le_bytes()),
        )
    };
    if status.is_err() {
        return Err(PlatformError::Win32 {
            context: "RegSetValueExW(RotatingLockScreenEnabled)",
            message: format!("Win32 error code {}", status.0),
        });
    }
    Ok(())
}

/// Reads Windows `AppsUseLightTheme` (`true` = light mode, `false` = dark mode).
/// Defaults to `true` if the registry value cannot be read.
pub fn read_apps_use_light_theme() -> bool {
    read_reg_dword(
        HKEY_CURRENT_USER,
        PERSONALIZE_KEY_PATH,
        APPS_USE_LIGHT_THEME_VALUE,
    )
    .map(|v| v != 0)
    .unwrap_or(true)
}

/// Watches `AppsUseLightTheme` changes with zero polling via `RegNotifyChangeKeyValue`.
pub struct ThemeWatcherGuard {
    stop_event: isize,
    thread: Option<JoinHandle<()>>,
}

impl Drop for ThemeWatcherGuard {
    fn drop(&mut self) {
        let event = windows::Win32::Foundation::HANDLE(self.stop_event as *mut _);
        unsafe {
            let _ = SetEvent(event);
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        unsafe {
            let _ = CloseHandle(event);
        }
    }
}

pub fn spawn_theme_watcher(
    on_change: impl Fn(bool) + Send + 'static,
) -> Result<ThemeWatcherGuard, PlatformError> {
    let stop_event = unsafe { CreateEventW(None, true, false, None) }.map_err(|e| {
        PlatformError::Win32 {
            context: "CreateEventW(theme stop)",
            message: e.to_string(),
        }
    })?;
    let stop_raw = stop_event.0 as isize;

    let thread = thread::Builder::new()
        .name("walldeck-theme-watch".to_string())
        .spawn(move || {
            let subkey = to_wide(PERSONALIZE_KEY_PATH);
            let mut hkey = HKEY::default();
            if unsafe {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(subkey.as_ptr()),
                    Some(0),
                    KEY_NOTIFY | KEY_QUERY_VALUE,
                    &mut hkey,
                )
            }
            .is_err()
            {
                return;
            }
            let _key_guard = HkeyGuard(hkey);

            let Ok(reg_event) = (unsafe { CreateEventW(None, false, false, None) }) else {
                return;
            };
            let stop_h = windows::Win32::Foundation::HANDLE(stop_raw as *mut _);
            let mut last = read_apps_use_light_theme();

            loop {
                if unsafe {
                    RegNotifyChangeKeyValue(
                        hkey,
                        false,
                        REG_NOTIFY_CHANGE_LAST_SET,
                        Some(reg_event),
                        true,
                    )
                }
                .is_err()
                {
                    break;
                }
                let handles = [stop_h, reg_event];
                let wait = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
                if wait == WAIT_OBJECT_0 {
                    break;
                }
                let now = read_apps_use_light_theme();
                if now != last {
                    last = now;
                    on_change(now);
                }
            }

            unsafe {
                let _ = CloseHandle(reg_event);
            }
        })?;

    Ok(ThemeWatcherGuard {
        stop_event: stop_raw,
        thread: Some(thread),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_executable_path_with_spaces() {
        let p = Path::new("C:\\Program Files\\Walldeck\\walldeck.exe");
        assert_eq!(
            format_autostart_command(p),
            "\"C:\\Program Files\\Walldeck\\walldeck.exe\""
        );
    }
}
