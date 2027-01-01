use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, RegisterWindowMessageW};
use windows::core::{PCWSTR, w};

use crate::PlatformError;
use crate::util::{HandleGuard, win32_err};

const SINGLE_INSTANCE_MUTEX_NAME: PCWSTR = w!("Local\\Walldeck_SingleInstance_Mutex");
pub(crate) const TRAY_WINDOW_CLASS_NAME: PCWSTR = w!("WalldeckTrayWindowClass");
const WAKE_UP_MESSAGE_NAME: PCWSTR = w!("Walldeck_WakeUp_Message");

const WAKE_FIND_ATTEMPTS: usize = 5;
const WAKE_FIND_RETRY_DELAY: Duration = Duration::from_millis(100);

pub(crate) fn registered_wake_message() -> u32 {
    // SAFETY: `WAKE_UP_MESSAGE_NAME` is a static NUL-terminated UTF-16 literal.
    unsafe { RegisterWindowMessageW(WAKE_UP_MESSAGE_NAME) }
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
        // SAFETY: `SINGLE_INSTANCE_MUTEX_NAME` is a static NUL-terminated UTF-16 literal and no security attributes pointer is passed.
        let handle = HandleGuard(
            unsafe { CreateMutexW(None, false, SINGLE_INSTANCE_MUTEX_NAME) }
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
        // SAFETY: `TRAY_WINDOW_CLASS_NAME` is a static NUL-terminated UTF-16 literal.
        match unsafe { FindWindowW(TRAY_WINDOW_CLASS_NAME, None) } {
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
