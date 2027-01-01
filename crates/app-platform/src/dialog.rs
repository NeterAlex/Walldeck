use std::path::PathBuf;
use std::thread;

use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
    SIGDN_FILESYSPATH,
};
use windows::core::w;

use crate::PlatformError;
use crate::util::{ComApartmentGuard, PwstrGuard, win32_err};

/// Opens the native Windows folder picker (`IFileOpenDialog` with `FOS_PICKFOLDERS`)
/// on a dedicated STA thread so it never conflicts with the caller's COM apartment mode.
/// Callers must NOT run this synchronously on the UI thread that owns `owner_hwnd`.
/// Returns `Ok(None)` when the user cancels the dialog.
pub fn pick_folder_dialog(owner_hwnd: Option<isize>) -> Result<Option<PathBuf>, PlatformError> {
    thread::Builder::new()
        .name("walldeck-folder-picker".to_string())
        .spawn(move || pick_folder_on_sta(owner_hwnd))
        .map_err(PlatformError::Io)?
        .join()
        .map_err(|_| PlatformError::WorkerStopped)?
}

fn pick_folder_on_sta(owner_hwnd: Option<isize>) -> Result<Option<PathBuf>, PlatformError> {
    // Declared strictly before `dialog` so `dialog` drops before `CoUninitialize()`.
    let _guard = ComApartmentGuard::init_sta("CoInitializeEx(folder_picker)")?;

    // SAFETY: COM STA is initialized on this thread and `_guard` outlives `dialog`.
    let dialog: IFileOpenDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }
            .map_err(|err| win32_err("CoCreateInstance(FileOpenDialog)", err))?;

    // SAFETY: `dialog` is a valid STA-bound `IFileOpenDialog`.
    let mut options = unsafe { dialog.GetOptions() }
        .map_err(|err| win32_err("IFileOpenDialog::GetOptions", err))?;
    options |= FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR;
    // SAFETY: `dialog` is a valid STA-bound `IFileOpenDialog`.
    unsafe { dialog.SetOptions(options) }
        .map_err(|err| win32_err("IFileOpenDialog::SetOptions", err))?;
    // SAFETY: `dialog` is a valid STA-bound `IFileOpenDialog` and `w!(...)` is a static wide literal.
    unsafe { dialog.SetTitle(w!("选择本地壁纸目录")) }
        .map_err(|err| win32_err("IFileOpenDialog::SetTitle", err))?;

    let owner = owner_hwnd
        .filter(|handle| *handle != 0)
        .map(|handle| HWND(handle as *mut std::ffi::c_void));
    // SAFETY: `dialog` is STA-bound and `owner`, when present, is a caller-supplied live window handle.
    if let Err(err) = unsafe { dialog.Show(owner) } {
        if err.code() == ERROR_CANCELLED.to_hresult() {
            return Ok(None);
        }
        return Err(win32_err("IFileOpenDialog::Show", err));
    }

    // SAFETY: `dialog.Show` succeeded so a selected item is available.
    let item = unsafe { dialog.GetResult() }
        .map_err(|err| win32_err("IFileOpenDialog::GetResult", err))?;
    // SAFETY: `item` is a valid STA-bound `IShellItem` and the returned PWSTR is freed by `PwstrGuard`.
    let raw_path = PwstrGuard(
        unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }
            .map_err(|err| win32_err("IShellItem::GetDisplayName", err))?,
    );
    let path_string = raw_path.to_string_lossy();
    Ok((!path_string.is_empty()).then(|| PathBuf::from(path_string)))
}
