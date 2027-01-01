use std::ffi::c_void;
use std::path::Path;
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, HANDLE, WAIT_OBJECT_0, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_NOTIFY, KEY_QUERY_VALUE, KEY_SET_VALUE,
    REG_DWORD, REG_NOTIFY_CHANGE_LAST_SET, REG_SZ, REG_VALUE_TYPE, RRF_NOEXPAND, RRF_RT_REG_DWORD,
    RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegCloseKey, RegDeleteValueW, RegGetValueW,
    RegNotifyChangeKeyValue, RegOpenKeyExW, RegSetValueExW,
};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};
use windows::core::PCWSTR;

use crate::PlatformError;
use crate::util::{HandleGuard, strip_extended_prefix, to_wide, win32_err};

const RUN_KEY_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE_NAME: &str = "Walldeck";
const PERSONALIZE_KEY_PATH: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const APPS_USE_LIGHT_THEME_VALUE: &str = "AppsUseLightTheme";
const LOCK_POLICY_KEY_PATH: &str = "SOFTWARE\\Policies\\Microsoft\\Windows\\Personalization";
const NO_CHANGING_LOCK_SCREEN_VALUE: &str = "NoChangingLockScreen";
const LOCK_SCREEN_POLICY_IMAGE_VALUE: &str = "LockScreenImage";
const CONTENT_DELIVERY_KEY_PATH: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager";
const ROTATING_LOCK_SCREEN_VALUE: &str = "RotatingLockScreenEnabled";

fn reg_err(context: &'static str, status: WIN32_ERROR) -> PlatformError {
    PlatformError::Win32 {
        context,
        message: status.to_hresult().message(),
    }
}

/// Formats the quoted executable command line stored in HKCU Run.
pub fn format_autostart_command(exe_path: &Path) -> String {
    let clean = strip_extended_prefix(exe_path);
    format!("\"{clean}\"")
}

fn validate_autostart_exe(exe_path: &Path) -> Result<String, PlatformError> {
    if !exe_path.is_absolute() {
        return Err(PlatformError::Win32 {
            context: "set_autostart",
            message: "autostart executable path must be absolute".to_string(),
        });
    }
    let clean = strip_extended_prefix(exe_path);
    if clean.is_empty()
        || clean.contains('"')
        || clean.chars().any(char::is_control)
        || clean.ends_with('\\')
    {
        return Err(PlatformError::Win32 {
            context: "set_autostart",
            message: "autostart executable path contains invalid characters".to_string(),
        });
    }
    Ok(format!("\"{clean}\""))
}

struct HkeyGuard(HKEY);

impl Drop for HkeyGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` is an owned registry key handle opened by `RegOpenKeyExW`.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn open_reg_key_for_write(
    root: HKEY,
    subkey: &str,
    context: &'static str,
) -> Result<HkeyGuard, PlatformError> {
    let subkey_w = to_wide(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: `subkey_w` is NUL-terminated and `&mut hkey` is valid for the output handle.
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if status.is_err() {
        return Err(reg_err(context, status));
    }
    Ok(HkeyGuard(hkey))
}

pub fn is_autostart_enabled() -> bool {
    read_reg_non_empty_sz(HKEY_CURRENT_USER, RUN_KEY_PATH, RUN_VALUE_NAME)
}

pub fn set_autostart(enabled: bool, exe_path: &Path) -> Result<(), PlatformError> {
    let cmd = if enabled {
        Some(validate_autostart_exe(exe_path)?)
    } else {
        None
    };

    let guard = open_reg_key_for_write(HKEY_CURRENT_USER, RUN_KEY_PATH, "RegOpenKeyExW(HKCU Run)")?;
    let value_name = to_wide(RUN_VALUE_NAME);

    if let Some(cmd) = cmd {
        let cmd_w = to_wide(&cmd);
        let byte_len = std::mem::size_of_val(cmd_w.as_slice());
        // SAFETY: `cmd_w` is a contiguous initialized slice of `u16` with no padding; reading as `&[u8]` is sound.
        let bytes = unsafe { std::slice::from_raw_parts(cmd_w.as_ptr().cast::<u8>(), byte_len) };
        // SAFETY: `guard.0` is open with `KEY_SET_VALUE`, `value_name` is NUL-terminated, and `bytes` is NUL-terminated UTF-16LE.
        let status = unsafe {
            RegSetValueExW(
                guard.0,
                PCWSTR(value_name.as_ptr()),
                Some(0),
                REG_SZ,
                Some(bytes),
            )
        };
        if status.is_err() {
            return Err(reg_err("RegSetValueExW(Walldeck)", status));
        }
    } else {
        // SAFETY: `guard.0` is open with `KEY_SET_VALUE` and `value_name` is NUL-terminated.
        let status = unsafe { RegDeleteValueW(guard.0, PCWSTR(value_name.as_ptr())) };
        if status.is_err() && status != ERROR_FILE_NOT_FOUND {
            return Err(reg_err("RegDeleteValueW(Walldeck)", status));
        }
    }
    Ok(())
}

fn read_reg_dword_from_key(root: HKEY, subkey: Option<&str>, value_name: &str) -> Option<u32> {
    let subkey_w = subkey.map(to_wide);
    let subkey_ptr = subkey_w
        .as_deref()
        .map_or(PCWSTR::null(), |buf| PCWSTR(buf.as_ptr()));
    let value_w = to_wide(value_name);
    let mut data: u32 = 0;
    let mut size: u32 = size_of::<u32>() as u32;
    let mut kind = REG_VALUE_TYPE::default();
    // SAFETY: Wide pointers are NUL-terminated or null, and `data` matches `size` bytes.
    let status = unsafe {
        RegGetValueW(
            root,
            subkey_ptr,
            PCWSTR(value_w.as_ptr()),
            RRF_RT_REG_DWORD,
            Some(&mut kind),
            Some((&mut data as *mut u32).cast::<c_void>()),
            Some(&mut size),
        )
    };
    (status.is_ok() && kind == REG_DWORD && size == size_of::<u32>() as u32).then_some(data)
}

fn read_reg_dword(root: HKEY, subkey: &str, value_name: &str) -> Option<u32> {
    read_reg_dword_from_key(root, Some(subkey), value_name)
}

fn read_reg_non_empty_sz(root: HKEY, subkey: &str, value_name: &str) -> bool {
    let subkey_w = to_wide(subkey);
    let value_w = to_wide(value_name);
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let mut byte_len = 0u32;
    // SAFETY: Probes required buffer size with null output pointer; wide strings are NUL-terminated.
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            PCWSTR(value_w.as_ptr()),
            flags,
            None,
            None,
            Some(&mut byte_len),
        )
    };
    if status.is_err() || byte_len == 0 {
        return false;
    }
    let mut buf = vec![0u16; (byte_len as usize).div_ceil(size_of::<u16>())];
    let mut capacity = (buf.len() * size_of::<u16>()) as u32;
    // SAFETY: `buf` provides at least `capacity` writable bytes for `RegGetValueW`.
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            PCWSTR(value_w.as_ptr()),
            flags,
            None,
            Some(buf.as_mut_ptr().cast::<c_void>()),
            Some(&mut capacity),
        )
    };
    if status.is_err() {
        return false;
    }
    let len_u16 = (capacity as usize / size_of::<u16>()).min(buf.len());
    let end = buf[..len_u16]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(len_u16);
    !String::from_utf16_lossy(&buf[..end]).trim().is_empty()
}

/// Returns `true` when enterprise Group Policy or MDM locks the lock screen image
/// under either `HKLM` or `HKCU`.
pub fn is_lock_screen_policy_blocked() -> bool {
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]
        .into_iter()
        .any(|hive| {
            read_reg_dword(hive, LOCK_POLICY_KEY_PATH, NO_CHANGING_LOCK_SCREEN_VALUE) == Some(1)
                || read_reg_non_empty_sz(hive, LOCK_POLICY_KEY_PATH, LOCK_SCREEN_POLICY_IMAGE_VALUE)
        })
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
pub(crate) fn set_lock_screen_spotlight(enabled: bool) -> Result<(), PlatformError> {
    let guard = open_reg_key_for_write(
        HKEY_CURRENT_USER,
        CONTENT_DELIVERY_KEY_PATH,
        "RegOpenKeyExW(ContentDeliveryManager)",
    )?;
    let value_name = to_wide(ROTATING_LOCK_SCREEN_VALUE);
    let value: u32 = u32::from(enabled);
    // SAFETY: `guard.0` is open with `KEY_SET_VALUE`, `value_name` is NUL-terminated, and `value` is 4 bytes.
    let status = unsafe {
        RegSetValueExW(
            guard.0,
            PCWSTR(value_name.as_ptr()),
            Some(0),
            REG_DWORD,
            Some(&value.to_le_bytes()),
        )
    };
    if status.is_err() {
        return Err(reg_err("RegSetValueExW(RotatingLockScreenEnabled)", status));
    }
    Ok(())
}

fn read_apps_use_light_theme_from_key(hkey: HKEY) -> bool {
    read_reg_dword_from_key(hkey, None, APPS_USE_LIGHT_THEME_VALUE)
        .map(|v| v != 0)
        .unwrap_or(true)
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
    stop_event: HandleGuard,
    thread: Option<JoinHandle<()>>,
}

impl Drop for ThemeWatcherGuard {
    fn drop(&mut self) {
        // SAFETY: `self.stop_event.0` remains valid until after `handle.join()` completes.
        unsafe {
            let _ = SetEvent(self.stop_event.0);
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        // `self.stop_event` drops automatically strictly after the thread joins.
    }
}

pub fn spawn_theme_watcher(
    on_change: impl Fn(bool) + Send + 'static,
) -> Result<ThemeWatcherGuard, PlatformError> {
    // SAFETY: Creates an unnamed manual-reset Win32 event owned by `HandleGuard`.
    let stop_guard = HandleGuard(
        unsafe { CreateEventW(None, true, false, None) }
            .map_err(|err| win32_err("CreateEventW(theme stop)", err))?,
    );
    let stop_raw = stop_guard.0.0 as isize;

    let thread = thread::Builder::new()
        .name("walldeck-theme-watch".to_string())
        .spawn(move || {
            // Create `reg_event` BEFORE `_key_guard` so `_key_guard` closes HKEY
            // strictly before `reg_event` is closed on drop.
            // SAFETY: Creates an unnamed auto-reset Win32 event owned by `HandleGuard`.
            let reg_event = match unsafe { CreateEventW(None, false, false, None) } {
                Ok(h) => HandleGuard(h),
                Err(err) => {
                    tracing::warn!(error = %err, "failed to create theme watcher event");
                    return;
                }
            };

            let subkey = to_wide(PERSONALIZE_KEY_PATH);
            let mut hkey = HKEY::default();
            // SAFETY: `subkey` is NUL-terminated and `&mut hkey` receives the opened key handle.
            let open_status = unsafe {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(subkey.as_ptr()),
                    Some(0),
                    KEY_NOTIFY | KEY_QUERY_VALUE,
                    &mut hkey,
                )
            };
            if open_status.is_err() {
                tracing::warn!(
                    error = %open_status.to_hresult().message(),
                    "failed to open Personalize key for theme watching"
                );
                return;
            }
            let _key_guard = HkeyGuard(hkey);
            let stop_h = HANDLE(stop_raw as *mut _);
            let mut last: Option<bool> = None;

            loop {
                // SAFETY: `hkey` and `reg_event.0` remain valid for the duration of the wait below.
                let reg_status = unsafe {
                    RegNotifyChangeKeyValue(
                        hkey,
                        false,
                        REG_NOTIFY_CHANGE_LAST_SET,
                        Some(reg_event.0),
                        true,
                    )
                };
                if reg_status.is_err() {
                    tracing::warn!(
                        error = %reg_status.to_hresult().message(),
                        "RegNotifyChangeKeyValue failed; stopping theme watcher"
                    );
                    break;
                }

                // Read initial state strictly after registering notification so no change is missed.
                let now = read_apps_use_light_theme_from_key(hkey);
                match last {
                    None => last = Some(now),
                    Some(prev) if now != prev => {
                        last = Some(now);
                        on_change(now);
                    }
                    Some(_) => {}
                }

                let handles = [stop_h, reg_event.0];
                // SAFETY: Both handles remain live while this thread runs (`stop_event` drops after join).
                let wait = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
                if wait == WAIT_OBJECT_0 {
                    break;
                } else if wait.0 == WAIT_OBJECT_0.0 + 1 {
                    let updated = read_apps_use_light_theme_from_key(hkey);
                    if last != Some(updated) {
                        last = Some(updated);
                        on_change(updated);
                    }
                } else {
                    tracing::warn!(
                        wait = wait.0,
                        "WaitForMultipleObjects failed in theme watcher; stopping"
                    );
                    break;
                }
            }
        })?;

    Ok(ThemeWatcherGuard {
        stop_event: stop_guard,
        thread: Some(thread),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_executable_path_with_spaces_and_strips_verbatim_prefix() {
        let p = Path::new(r"C:\Program Files\Walldeck\walldeck.exe");
        assert_eq!(
            format_autostart_command(p),
            "\"C:\\Program Files\\Walldeck\\walldeck.exe\""
        );
        let verbatim = Path::new(r"\\?\C:\Program Files\Walldeck\walldeck.exe");
        assert_eq!(
            format_autostart_command(verbatim),
            "\"C:\\Program Files\\Walldeck\\walldeck.exe\""
        );
        assert!(validate_autostart_exe(Path::new(r"relative\walldeck.exe")).is_err());
        assert!(validate_autostart_exe(Path::new("C:\\bad\"path.exe")).is_err());
    }
}
