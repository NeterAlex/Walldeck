//! Windows 11 lock screen personalization via WinRT `LockScreen::SetImageFileAsync`.
//!
//! Runs each WinRT operation on a short-lived MTA worker thread (`RO_INIT_MULTITHREADED`)
//! so it never deadlocks the non-pumping `IDesktopWallpaper` STA thread and leaves zero
//! idle threads or resident memory when unused.

use std::marker::PhantomData;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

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
use crate::util::{absolute_clean_path, win32_err};

const LOCK_SCREEN_TIMEOUT: Duration = Duration::from_secs(15);
static LOCK_SCREEN_SERIAL: Mutex<()> = Mutex::new(());

/// Applies `path` as the current user's Windows lock screen image.
pub fn set_lock_screen_image(path: &Path) -> Result<LockScreenOutcome, PlatformError> {
    if !path.is_file() {
        return Err(PlatformError::FileNotFound(path.display().to_string()));
    }
    if cfg!(target_arch = "x86") {
        return Err(PlatformError::LockScreenUnsupported(
            "x86 process is unsupported by WinRT LockScreen API",
        ));
    }
    if is_lock_screen_policy_blocked() {
        return Err(PlatformError::LockScreenPolicyBlocked);
    }

    let _serial = LOCK_SCREEN_SERIAL
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let clean_path = absolute_clean_path(path)?;

    let disabled_spotlight = if is_lock_screen_spotlight_enabled() {
        set_lock_screen_spotlight(false)?;
        true
    } else {
        false
    };

    if let Err(err) = run_on_mta_thread(move || set_lock_screen_on_mta(&clean_path)) {
        if disabled_spotlight && let Err(restore_err) = set_lock_screen_spotlight(true) {
            tracing::warn!(error = %restore_err, "failed to restore Windows Spotlight after lock screen error");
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

/// Thread-affine guard calling `RoUninitialize` on drop (`!Send + !Sync`).
struct MtaGuard(PhantomData<*const ()>);

impl MtaGuard {
    fn init() -> Result<Self, PlatformError> {
        // SAFETY: Initializes MTA WinRT on this dedicated short-lived worker thread.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
            .map_err(|e| win32_err("RoInitialize(RO_INIT_MULTITHREADED)", e))?;
        Ok(Self(PhantomData))
    }
}

impl Drop for MtaGuard {
    fn drop(&mut self) {
        // SAFETY: Matches the successful `RoInitialize` call on the same thread.
        unsafe { RoUninitialize() };
    }
}

fn run_on_mta_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, PlatformError> + Send + 'static,
) -> Result<T, PlatformError> {
    let (tx, rx) = mpsc::sync_channel(1);
    let _handle = thread::Builder::new()
        .name("walldeck-lockscreen-mta".into())
        .spawn(move || {
            let res = (|| {
                let _mta = MtaGuard::init()?;
                work()
            })();
            let _ = tx.send(res);
        })?;
    match rx.recv_timeout(LOCK_SCREEN_TIMEOUT + Duration::from_secs(2)) {
        Ok(res) => res,
        Err(RecvTimeoutError::Timeout) => {
            tracing::warn!("lock screen WinRT worker exceeded timeout; detaching worker thread");
            Err(PlatformError::LockScreenTimeout)
        }
        Err(RecvTimeoutError::Disconnected) => Err(PlatformError::WorkerStopped),
    }
}

fn wait_completion(
    rx: &mpsc::Receiver<()>,
    deadline: Instant,
    on_timeout: impl FnOnce(),
) -> Result<(), PlatformError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        on_timeout();
        return Err(PlatformError::LockScreenTimeout);
    }
    match rx.recv_timeout(remaining) {
        Ok(()) => Ok(()),
        Err(RecvTimeoutError::Timeout) => {
            on_timeout();
            Err(PlatformError::LockScreenTimeout)
        }
        Err(RecvTimeoutError::Disconnected) => Err(PlatformError::WorkerStopped),
    }
}

fn await_winrt<T>(
    context: &'static str,
    deadline: Instant,
    is_started: impl FnOnce() -> windows::core::Result<bool>,
    set_completed: impl FnOnce(mpsc::SyncSender<()>) -> windows::core::Result<()>,
    cancel: impl FnOnce(),
    get_results: impl FnOnce() -> windows::core::Result<T>,
) -> Result<T, PlatformError> {
    if is_started().map_err(|e| win32_err(context, e))? {
        let (tx, rx) = mpsc::sync_channel::<()>(1);
        set_completed(tx).map_err(|e| win32_err(context, e))?;
        wait_completion(&rx, deadline, cancel)?;
    }
    get_results().map_err(|e| win32_err(context, e))
}

fn await_op<T: RuntimeType>(
    op: &IAsyncOperation<T>,
    context: &'static str,
    deadline: Instant,
) -> Result<T, PlatformError> {
    await_winrt(
        context,
        deadline,
        || op.Status().map(|s| s == AsyncStatus::Started),
        |tx| {
            op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
                let _ = tx.try_send(());
                Ok(())
            }))
        },
        || {
            let _ = op.Cancel();
        },
        || op.GetResults(),
    )
}

fn await_action(
    action: &IAsyncAction,
    context: &'static str,
    deadline: Instant,
) -> Result<(), PlatformError> {
    await_winrt(
        context,
        deadline,
        || action.Status().map(|s| s == AsyncStatus::Started),
        |tx| {
            action.SetCompleted(&AsyncActionCompletedHandler::new(move |_, _| {
                let _ = tx.try_send(());
                Ok(())
            }))
        },
        || {
            let _ = action.Cancel();
        },
        || action.GetResults(),
    )
}

fn set_lock_screen_on_mta(path: &str) -> Result<(), PlatformError> {
    let deadline = Instant::now() + LOCK_SCREEN_TIMEOUT;
    let hpath = HSTRING::from(path);
    let file_op = StorageFile::GetFileFromPathAsync(&hpath)
        .map_err(|e| win32_err("StorageFile::GetFileFromPathAsync", e))?;
    let storage_file = await_op(&file_op, "StorageFile::GetFileFromPathAsync", deadline)?;
    if Instant::now() >= deadline {
        return Err(PlatformError::LockScreenTimeout);
    }
    let set_action = LockScreen::SetImageFileAsync(&storage_file)
        .map_err(|e| win32_err("LockScreen::SetImageFileAsync", e))?;
    await_action(&set_action, "LockScreen::SetImageFileAsync", deadline)?;
    Ok(())
}
