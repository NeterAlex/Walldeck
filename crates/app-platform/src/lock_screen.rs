//! Windows 11 lock screen personalization via WinRT `LockScreen::SetImageFileAsync`.
//!
//! Runs each WinRT operation on a short-lived MTA worker thread (`RO_INIT_MULTITHREADED`)
//! so it never deadlocks the non-pumping `IDesktopWallpaper` STA thread and leaves zero
//! idle threads or resident memory when unused.

use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use app_domain::LockScreenOutcome;
use windows::Foundation::{
    AsyncActionCompletedHandler, AsyncOperationCompletedHandler, AsyncStatus, IAsyncAction,
    IAsyncOperation,
};
use windows::Storage::StorageFile;
use windows::System::UserProfile::LockScreen;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::{HSTRING, RuntimeType};

use crate::PlatformError;
use crate::registry::{
    is_lock_screen_policy_blocked, is_lock_screen_spotlight_enabled, set_lock_screen_spotlight,
};

const LOCK_SCREEN_TIMEOUT: Duration = Duration::from_secs(15);

/// Strips Windows extended-length verbatim prefixes (`\\?\` and `\\?\UNC\`)
/// rejected by `StorageFile::GetFileFromPathAsync`.
pub fn strip_extended_prefix(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
    }
}

/// Applies `path` as the current user's Windows lock screen image.
pub fn set_lock_screen_image(path: &Path) -> Result<LockScreenOutcome, PlatformError> {
    if !path.is_file() {
        return Err(PlatformError::FileNotFound(path.display().to_string()));
    }
    if cfg!(target_arch = "x86") {
        return Err(PlatformError::LockScreenUnsupported(
            "x86 process on x64 Windows is unsupported by WinRT LockScreen API",
        ));
    }
    if is_lock_screen_policy_blocked() {
        return Err(PlatformError::LockScreenPolicyBlocked);
    }

    let abs_path = std::path::absolute(path)?;
    let clean_path = strip_extended_prefix(&abs_path);

    let disabled_spotlight = if is_lock_screen_spotlight_enabled() {
        set_lock_screen_spotlight(false)?;
        true
    } else {
        false
    };

    if let Err(err) = run_on_mta_thread(move || set_lock_screen_on_mta(&clean_path)) {
        if disabled_spotlight {
            let _ = set_lock_screen_spotlight(true);
        }
        return Err(err);
    }
    Ok(LockScreenOutcome { disabled_spotlight })
}

/// Reads the current lock screen image URI reported by WinRT, if any.
pub fn read_lock_screen_original_uri() -> Result<Option<String>, PlatformError> {
    run_on_mta_thread(|| {
        let uri = LockScreen::OriginalImageFile()
            .map_err(|e| win32_err("LockScreen::OriginalImageFile", e))?;
        let raw = uri
            .AbsoluteUri()
            .map_err(|e| win32_err("Uri::AbsoluteUri", e))?;
        let s = raw.to_string_lossy();
        Ok((!s.is_empty()).then_some(s))
    })
}

fn win32_err(context: &'static str, err: windows::core::Error) -> PlatformError {
    PlatformError::Win32 {
        context,
        message: err.to_string(),
    }
}

struct MtaGuard;

impl MtaGuard {
    fn init() -> Result<Self, PlatformError> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
            .map_err(|e| win32_err("RoInitialize(RO_INIT_MULTITHREADED)", e))?;
        Ok(Self)
    }
}

impl Drop for MtaGuard {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

fn run_on_mta_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, PlatformError> + Send + 'static,
) -> Result<T, PlatformError> {
    let handle = thread::Builder::new()
        .name("walldeck-lockscreen-mta".to_string())
        .spawn(move || {
            let _mta = MtaGuard::init()?;
            work()
        })?;
    handle.join().map_err(|_| PlatformError::WorkerStopped)?
}

fn await_op<T: RuntimeType>(
    op: &IAsyncOperation<T>,
    context: &'static str,
) -> Result<T, PlatformError> {
    if op
        .Status()
        .map_err(|e| win32_err(context, e))?
        == AsyncStatus::Started
    {
        let (tx, rx) = mpsc::sync_channel::<()>(1);
        op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
            let _ = tx.try_send(());
            Ok(())
        }))
        .map_err(|e| win32_err(context, e))?;
        if let Err(RecvTimeoutError::Timeout) = rx.recv_timeout(LOCK_SCREEN_TIMEOUT) {
            let _ = op.Cancel();
            return Err(PlatformError::LockScreenTimeout);
        }
    }
    op.GetResults().map_err(|e| win32_err(context, e))
}

fn await_action(action: &IAsyncAction, context: &'static str) -> Result<(), PlatformError> {
    if action
        .Status()
        .map_err(|e| win32_err(context, e))?
        == AsyncStatus::Started
    {
        let (tx, rx) = mpsc::sync_channel::<()>(1);
        action
            .SetCompleted(&AsyncActionCompletedHandler::new(move |_, _| {
                let _ = tx.try_send(());
                Ok(())
            }))
            .map_err(|e| win32_err(context, e))?;
        if let Err(RecvTimeoutError::Timeout) = rx.recv_timeout(LOCK_SCREEN_TIMEOUT) {
            let _ = action.Cancel();
            return Err(PlatformError::LockScreenTimeout);
        }
    }
    action.GetResults().map_err(|e| win32_err(context, e))
}

fn set_lock_screen_on_mta(path: &str) -> Result<(), PlatformError> {
    let hpath = HSTRING::from(path);
    let file_op = StorageFile::GetFileFromPathAsync(&hpath)
        .map_err(|e| win32_err("StorageFile::GetFileFromPathAsync", e))?;
    let storage_file = await_op(&file_op, "StorageFile::GetFileFromPathAsync")?;
    let set_action = LockScreen::SetImageFileAsync(&storage_file)
        .map_err(|e| win32_err("LockScreen::SetImageFileAsync", e))?;
    await_action(&set_action, "LockScreen::SetImageFileAsync")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_windows_verbatim_prefix() {
        assert_eq!(
            strip_extended_prefix(Path::new(r"\\?\C:\Users\demo\lock.jpg")),
            r"C:\Users\demo\lock.jpg"
        );
        assert_eq!(
            strip_extended_prefix(Path::new(r"\\?\UNC\server\share\lock.jpg")),
            r"\\server\share\lock.jpg"
        );
        assert_eq!(
            strip_extended_prefix(Path::new(r"C:\Users\demo\lock.jpg")),
            r"C:\Users\demo\lock.jpg"
        );
    }
}
