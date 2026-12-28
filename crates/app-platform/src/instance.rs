use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LPARAM, WPARAM};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, RegisterWindowMessageW};
use windows::core::PCWSTR;

use crate::PlatformError;

pub const SINGLE_INSTANCE_MUTEX_NAME: &str = "Local\\Walldeck_SingleInstance_Mutex";
pub const TRAY_WINDOW_CLASS_NAME: &str = "WalldeckTrayWindowClass";
pub const WAKE_UP_MESSAGE_NAME: &str = "Walldeck_WakeUp_Message";

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn registered_wake_message() -> u32 {
    let name = to_wide(WAKE_UP_MESSAGE_NAME);
    unsafe { RegisterWindowMessageW(PCWSTR(name.as_ptr())) }
}

/// Holds the process-wide named mutex enforcing single-instance execution.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    /// Attempts to acquire the named mutex.
    ///
    /// Returns `Ok(Some(guard))` for the primary instance.
    /// If another instance is already running, posts the wake-up message to its
    /// hidden tray window and returns `Ok(None)`.
    pub fn acquire() -> Result<Option<Self>, PlatformError> {
        let name = to_wide(SINGLE_INSTANCE_MUTEX_NAME);
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }.map_err(|e| {
            PlatformError::Win32 {
                context: "CreateMutexW",
                message: e.to_string(),
            }
        })?;
        let last_err = unsafe { GetLastError() };
        if last_err == ERROR_ALREADY_EXISTS {
            unsafe {
                let _ = CloseHandle(handle);
            }
            notify_existing_instance();
            return Ok(None);
        }
        Ok(Some(Self { handle }))
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

/// Sends the custom wake-up message to the running primary instance's tray window.
pub fn notify_existing_instance() {
    let class_w = to_wide(TRAY_WINDOW_CLASS_NAME);
    let wake_msg = registered_wake_message();
    if wake_msg == 0 {
        return;
    }
    if let Ok(hwnd) = unsafe { FindWindowW(PCWSTR(class_w.as_ptr()), None) }
        && !hwnd.is_invalid()
    {
        unsafe {
            let _ = PostMessageW(Some(hwnd), wake_msg, WPARAM(0), LPARAM(0));
        }
    }
}
