use std::path::PathBuf;
use std::thread;

use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
    SIGDN_FILESYSPATH,
};
use windows::core::w;

use crate::PlatformError;

struct ComApartmentGuard {
    should_uninit: bool,
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Opens the native Windows folder picker (`IFileOpenDialog` with `FOS_PICKFOLDERS`)
/// on a dedicated STA thread so it never blocks or conflicts with the caller's COM mode.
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
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if hr.is_err() {
        return Err(PlatformError::Win32 {
            context: "CoInitializeEx(folder_picker)",
            message: hr.message(),
        });
    }
    let _guard = ComApartmentGuard {
        should_uninit: true,
    };

    let dialog: IFileOpenDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }.map_err(|err| {
            PlatformError::Win32 {
                context: "CoCreateInstance(FileOpenDialog)",
                message: err.to_string(),
            }
        })?;

    unsafe {
        let mut options = dialog.GetOptions().map_err(|err| PlatformError::Win32 {
            context: "IFileOpenDialog::GetOptions",
            message: err.to_string(),
        })?;
        options |= FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR;
        dialog.SetOptions(options).map_err(|err| PlatformError::Win32 {
            context: "IFileOpenDialog::SetOptions",
            message: err.to_string(),
        })?;
        dialog
            .SetTitle(w!("选择本地壁纸目录"))
            .map_err(|err| PlatformError::Win32 {
                context: "IFileOpenDialog::SetTitle",
                message: err.to_string(),
            })?;

        let owner = owner_hwnd
            .filter(|handle| *handle != 0)
            .map(|handle| HWND(handle as *mut std::ffi::c_void));
        if let Err(err) = dialog.Show(owner) {
            if err.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(None);
            }
            return Err(PlatformError::Win32 {
                context: "IFileOpenDialog::Show",
                message: err.to_string(),
            });
        }

        let item = dialog.GetResult().map_err(|err| PlatformError::Win32 {
            context: "IFileOpenDialog::GetResult",
            message: err.to_string(),
        })?;
        let raw_path = item
            .GetDisplayName(SIGDN_FILESYSPATH)
            .map_err(|err| PlatformError::Win32 {
                context: "IShellItem::GetDisplayName",
                message: err.to_string(),
            })?;
        let path_string = raw_path.to_string().map_err(|err| PlatformError::Win32 {
            context: "PWSTR::to_string",
            message: err.to_string(),
        });
        CoTaskMemFree(Some(raw_path.as_ptr().cast()));
        Ok(Some(PathBuf::from(path_string?)))
    }
}
