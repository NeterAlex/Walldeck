use std::ffi::c_void;
use std::path::Path;
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, HANDLE, WAIT_OBJECT_0, WIN32_ERROR,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_NOTIFY, KEY_QUERY_VALUE, KEY_SET_VALUE,
    REG_DWORD, REG_NOTIFY_CHANGE_LAST_SET, REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE, RRF_NOEXPAND,
    RRF_RT_REG_DWORD, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegCloseKey, RegDeleteValueW,
    RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW, RegSetValueExW,
};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};
use windows::core::{PCWSTR, w};

use crate::PlatformError;
use crate::util::{HandleGuard, strip_extended_prefix, to_wide, win32_err};

const RUN_KEY_PATH: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE_NAME: PCWSTR = w!("Walldeck");
const PERSONALIZE_KEY_PATH: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
const APPS_USE_LIGHT_THEME_VALUE: PCWSTR = w!("AppsUseLightTheme");
const LOCK_POLICY_KEY_PATH: PCWSTR = w!("SOFTWARE\\Policies\\Microsoft\\Windows\\Personalization");
const NO_CHANGING_LOCK_SCREEN_VALUE: PCWSTR = w!("NoChangingLockScreen");
const LOCK_SCREEN_POLICY_IMAGE_VALUE: PCWSTR = w!("LockScreenImage");
const CONTENT_DELIVERY_KEY_PATH: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager");
const ROTATING_LOCK_SCREEN_VALUE: PCWSTR = w!("RotatingLockScreenEnabled");

fn reg_err(context: &'static str, status: WIN32_ERROR) -> PlatformError {
    PlatformError::Win32 {
        context,
        message: status.to_hresult().message(),
    }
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

fn open_reg_key_status(
    root: HKEY,
    subkey: PCWSTR,
    access: REG_SAM_FLAGS,
) -> Result<HkeyGuard, WIN32_ERROR> {
    let mut hkey = HKEY::default();
    // SAFETY: `subkey` is a static NUL-terminated wide literal and `&mut hkey` is valid for the output handle.
    let status = unsafe { RegOpenKeyExW(root, subkey, Some(0), access, &mut hkey) };
    if status.is_err() {
        return Err(status);
    }
    Ok(HkeyGuard(hkey))
}

fn open_reg_key(
    root: HKEY,
    subkey: PCWSTR,
    access: REG_SAM_FLAGS,
    context: &'static str,
) -> Result<HkeyGuard, PlatformError> {
    open_reg_key_status(root, subkey, access).map_err(|status| reg_err(context, status))
}

fn set_reg_value(
    hkey: HKEY,
    value_name: PCWSTR,
    kind: REG_VALUE_TYPE,
    data: &[u8],
    context: &'static str,
) -> Result<(), PlatformError> {
    // SAFETY: `hkey` is open with `KEY_SET_VALUE`, `value_name` is a static NUL-terminated wide literal,
    // and `data` holds the encoded bytes for `kind`.
    let status = unsafe { RegSetValueExW(hkey, value_name, Some(0), kind, Some(data)) };
    if status.is_err() {
        return Err(reg_err(context, status));
    }
    Ok(())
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

    let guard = open_reg_key(
        HKEY_CURRENT_USER,
        RUN_KEY_PATH,
        KEY_SET_VALUE,
        "RegOpenKeyExW(HKCU Run)",
    )?;

    if let Some(cmd) = cmd {
        let cmd_w = to_wide(&cmd);
        let byte_len = std::mem::size_of_val(cmd_w.as_slice());
        // SAFETY: `cmd_w` is a contiguous initialized slice of `u16` with no padding; reading as `&[u8]` is sound.
        let bytes = unsafe { std::slice::from_raw_parts(cmd_w.as_ptr().cast::<u8>(), byte_len) };
        set_reg_value(
            guard.0,
            RUN_VALUE_NAME,
            REG_SZ,
            bytes,
            "RegSetValueExW(Walldeck)",
        )?;
    } else {
        // SAFETY: `guard.0` is open with `KEY_SET_VALUE` and `RUN_VALUE_NAME` is a static NUL-terminated wide literal.
        let status = unsafe { RegDeleteValueW(guard.0, RUN_VALUE_NAME) };
        if status.is_err() && status != ERROR_FILE_NOT_FOUND {
            return Err(reg_err("RegDeleteValueW(Walldeck)", status));
        }
    }
    Ok(())
}

fn read_reg_dword_from_key(root: HKEY, subkey: Option<PCWSTR>, value_name: PCWSTR) -> Option<u32> {
    const DWORD_SIZE: u32 = 4;
    const { assert!(size_of::<u32>() == DWORD_SIZE as usize) };
    let subkey_ptr = subkey.unwrap_or(PCWSTR::null());
    let mut data: u32 = 0;
    let mut size: u32 = DWORD_SIZE;
    let mut kind = REG_VALUE_TYPE::default();
    // SAFETY: Wide pointers are static NUL-terminated literals or null, and `data` matches `size` bytes.
    let status = unsafe {
        RegGetValueW(
            root,
            subkey_ptr,
            value_name,
            RRF_RT_REG_DWORD,
            Some(&mut kind),
            Some(std::ptr::from_mut(&mut data).cast::<c_void>()),
            Some(&mut size),
        )
    };
    (status.is_ok() && kind == REG_DWORD && size == DWORD_SIZE).then_some(data)
}

fn read_reg_dword(root: HKEY, subkey: PCWSTR, value_name: PCWSTR) -> Option<u32> {
    read_reg_dword_from_key(root, Some(subkey), value_name)
}

fn slice_has_non_whitespace(buf: &[u16], byte_len: usize) -> bool {
    let len_u16 = (byte_len / size_of::<u16>()).min(buf.len());
    let end = buf[..len_u16]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(len_u16);
    char::decode_utf16(buf[..end].iter().copied()).any(|r| match r {
        Ok(c) => !c.is_whitespace(),
        Err(_) => true,
    })
}

fn read_reg_non_empty_sz_from_key(root: HKEY, subkey: Option<PCWSTR>, value_name: PCWSTR) -> bool {
    let subkey_ptr = subkey.unwrap_or(PCWSTR::null());
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let mut stack_buf = [0u16; 260];
    let mut capacity = u32::try_from(std::mem::size_of_val(&stack_buf)).unwrap_or(u32::MAX);
    // SAFETY: Wide pointers are static NUL-terminated literals or null, and `stack_buf` provides `capacity` writable bytes.
    let status = unsafe {
        RegGetValueW(
            root,
            subkey_ptr,
            value_name,
            flags,
            None,
            Some(stack_buf.as_mut_ptr().cast::<c_void>()),
            Some(&mut capacity),
        )
    };
    if status.is_ok() {
        return slice_has_non_whitespace(&stack_buf, capacity as usize);
    }
    if status != ERROR_MORE_DATA || capacity == 0 {
        return false;
    }

    const MAX_REG_SZ_BYTES: u32 = 1024 * 1024;
    let mut required_bytes = capacity;
    for _ in 0..3 {
        if required_bytes > MAX_REG_SZ_BYTES {
            return false;
        }
        let len_u16 = (required_bytes as usize).div_ceil(size_of::<u16>());
        let Some(byte_len) = len_u16
            .checked_mul(size_of::<u16>())
            .and_then(|n| u32::try_from(n).ok())
        else {
            return false;
        };
        let mut buf = vec![0u16; len_u16];
        let mut vec_cap = byte_len;
        // SAFETY: `buf` provides exactly `vec_cap` writable bytes for `RegGetValueW`.
        let status = unsafe {
            RegGetValueW(
                root,
                subkey_ptr,
                value_name,
                flags,
                None,
                Some(buf.as_mut_ptr().cast::<c_void>()),
                Some(&mut vec_cap),
            )
        };
        if status.is_ok() {
            return slice_has_non_whitespace(&buf, vec_cap as usize);
        }
        if status != ERROR_MORE_DATA || vec_cap == 0 {
            return false;
        }
        required_bytes = vec_cap;
    }
    false
}

fn read_reg_non_empty_sz(root: HKEY, subkey: PCWSTR, value_name: PCWSTR) -> bool {
    read_reg_non_empty_sz_from_key(root, Some(subkey), value_name)
}

/// Returns `true` when enterprise Group Policy or MDM locks the lock screen image
/// under either `HKLM` or `HKCU`.
pub fn is_lock_screen_policy_blocked() -> bool {
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]
        .into_iter()
        .any(|hive| {
            let guard = match open_reg_key_status(hive, LOCK_POLICY_KEY_PATH, KEY_QUERY_VALUE) {
                Ok(guard) => guard,
                Err(status) => {
                    if status != ERROR_FILE_NOT_FOUND {
                        tracing::debug!(
                            error = %status.to_hresult().message(),
                            "failed to open Personalization policy key"
                        );
                    }
                    return false;
                }
            };
            read_reg_dword_from_key(guard.0, None, NO_CHANGING_LOCK_SCREEN_VALUE) == Some(1)
                || read_reg_non_empty_sz_from_key(guard.0, None, LOCK_SCREEN_POLICY_IMAGE_VALUE)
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
    let guard = open_reg_key(
        HKEY_CURRENT_USER,
        CONTENT_DELIVERY_KEY_PATH,
        KEY_SET_VALUE,
        "RegOpenKeyExW(ContentDeliveryManager)",
    )?;
    let value: u32 = u32::from(enabled);
    set_reg_value(
        guard.0,
        ROTATING_LOCK_SCREEN_VALUE,
        REG_DWORD,
        &value.to_le_bytes(),
        "RegSetValueExW(RotatingLockScreenEnabled)",
    )
}

fn read_apps_use_light_theme_from_key(hkey: HKEY) -> bool {
    read_reg_dword_from_key(hkey, None, APPS_USE_LIGHT_THEME_VALUE).is_none_or(|v| v != 0)
}

/// Reads Windows `AppsUseLightTheme` (`true` = light mode, `false` = dark mode).
/// Defaults to `true` if the registry value cannot be read.
pub fn read_apps_use_light_theme() -> bool {
    read_reg_dword(
        HKEY_CURRENT_USER,
        PERSONALIZE_KEY_PATH,
        APPS_USE_LIGHT_THEME_VALUE,
    )
    .is_none_or(|v| v != 0)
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
        if let Some(handle) = self.thread.take()
            && handle.thread().id() != thread::current().id()
        {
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
    let stop_raw = stop_guard.0.0.addr();
    let (init_tx, init_rx) = std::sync::mpsc::sync_channel::<Result<(), PlatformError>>(1);

    let thread = thread::Builder::new()
        .name("walldeck-theme-watch".into())
        .spawn(move || {
            // Create `reg_event` BEFORE `_key_guard` so `_key_guard` closes HKEY
            // strictly before `reg_event` is closed on drop.
            // SAFETY: Creates an unnamed auto-reset Win32 event owned by `HandleGuard`.
            let reg_event = match unsafe { CreateEventW(None, false, false, None) } {
                Ok(h) => HandleGuard(h),
                Err(err) => {
                    let _ = init_tx.send(Err(win32_err("CreateEventW(theme reg)", err)));
                    return;
                }
            };

            let _key_guard = match open_reg_key(
                HKEY_CURRENT_USER,
                PERSONALIZE_KEY_PATH,
                KEY_NOTIFY | KEY_QUERY_VALUE,
                "RegOpenKeyExW(Personalize)",
            ) {
                Ok(guard) => guard,
                Err(err) => {
                    let _ = init_tx.send(Err(err));
                    return;
                }
            };
            if init_tx.send(Ok(())).is_err() {
                return;
            }
            let hkey = _key_guard.0;
            let stop_h = HANDLE(std::ptr::without_provenance_mut(stop_raw));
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
                        error = ?std::io::Error::last_os_error(),
                        "WaitForMultipleObjects failed in theme watcher; stopping"
                    );
                    break;
                }
            }
        })?;

    match init_rx.recv() {
        Ok(Ok(())) => Ok(ThemeWatcherGuard {
            stop_event: stop_guard,
            thread: Some(thread),
        }),
        Ok(Err(err)) => {
            let _ = thread.join();
            Err(err)
        }
        Err(_) => {
            let _ = thread.join();
            Err(PlatformError::WorkerStopped)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_executable_path_with_spaces_and_strips_verbatim_prefix() {
        let p = Path::new(r"C:\Program Files\Walldeck\walldeck.exe");
        assert_eq!(
            validate_autostart_exe(p).unwrap(),
            "\"C:\\Program Files\\Walldeck\\walldeck.exe\""
        );
        let verbatim = Path::new(r"\\?\C:\Program Files\Walldeck\walldeck.exe");
        assert_eq!(
            validate_autostart_exe(verbatim).unwrap(),
            "\"C:\\Program Files\\Walldeck\\walldeck.exe\""
        );
        assert!(validate_autostart_exe(Path::new(r"relative\walldeck.exe")).is_err());
        assert!(validate_autostart_exe(Path::new("C:\\bad\"path.exe")).is_err());
    }
}
