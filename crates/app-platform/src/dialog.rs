use std::path::PathBuf;
use std::thread;

use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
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
    // SAFETY: Initializes STA COM on this dedicated short-lived picker thread.
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if hr.is_err() {
        return Err(PlatformError::Win32 {
            context: "CoInitializeEx(folder_picker)",
            message: hr.message(),
        });
    }
    let _guard = ComApartmentGuard;

    // SAFETY: COM STA is initialized on this thread and `_guard` outlives `dialog`.
    let dialog: IFileOpenDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }
            .map_err(|err| win32_err("CoCreateInstance(FileOpenDialog)", err))?;

    // SAFETY: `dialog` is a valid STA-bound `IFileOpenDialog` and `w!(...)` is a static wide literal.
    unsafe {
        let mut options = dialog
            .GetOptions()
            .map_err(|err| win32_err("IFileOpenDialog::GetOptions", err))?;
        options |= FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR;
        dialog
            .SetOptions(options)
            .map_err(|err| win32_err("IFileOpenDialog::SetOptions", err))?;
        dialog
            .SetTitle(w!("选择本地壁纸目录"))
            .map_err(|err| win32_err("IFileOpenDialog::SetTitle", err))?;

        let owner = owner_hwnd
            .filter(|handle| *handle != 0)
            .map(|handle| HWND(handle as *mut std::ffi::c_void));
        if let Err(err) = dialog.Show(owner) {
            if err.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(None);
            }
            return Err(win32_err("IFileOpenDialog::Show", err));
        }

        let item = dialog
            .GetResult()
            .map_err(|err| win32_err("IFileOpenDialog::GetResult", err))?;
        let raw_path = PwstrGuard(
            item.GetDisplayName(SIGDN_FILESYSPATH)
                .map_err(|err| win32_err("IShellItem::GetDisplayName", err))?,
        );
        let path_string = raw_path.to_string_lossy();
        Ok((!path_string.is_empty()).then(|| PathBuf::from(path_string)))
    }
}
