use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, RegisterWindowMessageW};
use windows::core::PCWSTR;

use crate::PlatformError;
use crate::util::{HandleGuard, to_wide, win32_err};

const SINGLE_INSTANCE_MUTEX_NAME: &str = "Local\\Walldeck_SingleInstance_Mutex";
pub(crate) const TRAY_WINDOW_CLASS_NAME: &str = "WalldeckTrayWindowClass";
const WAKE_UP_MESSAGE_NAME: &str = "Walldeck_WakeUp_Message";

const WAKE_FIND_ATTEMPTS: usize = 5;
const WAKE_FIND_RETRY_DELAY: Duration = Duration::from_millis(100);

pub(crate) fn registered_wake_message() -> u32 {
    let name = to_wide(WAKE_UP_MESSAGE_NAME);
    // SAFETY: `name` is a NUL-terminated UTF-16 buffer valid for the duration of the call.
    unsafe { RegisterWindowMessageW(PCWSTR(name.as_ptr())) }
}

/// Holds the session-wide named mutex enforcing single-instance execution per user session.
pub struct SingleInstanceGuard {
    _handle: HandleGuard,
}

impl SingleInstanceGuard {
    /// Attempts to acquire the named mutex.
    ///
    /// Returns `Ok(Some(guard))` for the primary instance.
    /// If another instance is already running, posts the wake-up message to its
    /// hidden tray window and returns `Ok(None)`.
    pub fn acquire() -> Result<Option<Self>, PlatformError> {
        let name = to_wide(SINGLE_INSTANCE_MUTEX_NAME);
        // SAFETY: `name` is a NUL-terminated UTF-16 string and no security attributes pointer is passed.
        let handle = HandleGuard(
            unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }
                .map_err(|err| win32_err("CreateMutexW", err))?,
        );
        // SAFETY: Reads the calling thread's last-error code immediately after `CreateMutexW`.
        let last_err = unsafe { GetLastError() };
        if last_err == ERROR_ALREADY_EXISTS {
            drop(handle);
            notify_existing_instance();
            return Ok(None);
        }
        Ok(Some(Self { _handle: handle }))
    }
}

/// Sends the custom wake-up message to the running primary instance's tray window.
fn notify_existing_instance() {
    let class_w = to_wide(TRAY_WINDOW_CLASS_NAME);
    let wake_msg = registered_wake_message();
    if wake_msg == 0 {
        tracing::warn!(
            error = ?std::io::Error::last_os_error(),
            "RegisterWindowMessageW returned 0 for wake-up message"
        );
        return;
    }
    let mut last_err = None;
    for attempt in 0..WAKE_FIND_ATTEMPTS {
        // SAFETY: `class_w` is a NUL-terminated UTF-16 buffer valid for the duration of the call.
        match unsafe { FindWindowW(PCWSTR(class_w.as_ptr()), None) } {
            Ok(hwnd) if !hwnd.is_invalid() => {
                // SAFETY: Posting a registered message to a discovered HWND is thread-safe.
                let post_res = unsafe { PostMessageW(Some(hwnd), wake_msg, WPARAM(0), LPARAM(0)) };
                if let Err(err) = post_res {
                    tracing::warn!(error = %err, "failed to post wake-up message to existing instance");
                }
                return;
            }
            Ok(_) => last_err = None,
            Err(err) => last_err = Some(err),
        }
        if attempt + 1 < WAKE_FIND_ATTEMPTS {
            thread::sleep(WAKE_FIND_RETRY_DELAY);
        }
    }
    tracing::warn!(
        error = ?last_err,
        attempts = WAKE_FIND_ATTEMPTS,
        "could not locate existing instance tray window to wake up"
    );
}
