use std::ffi::{OsString, c_void};
use std::marker::PhantomData;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, RPC_E_CHANGED_MODE};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::ILFree;
use windows::core::PWSTR;

use crate::PlatformError;

pub(crate) fn hwnd_from_raw(raw: isize) -> HWND {
    HWND(std::ptr::without_provenance_mut(raw.cast_unsigned()))
}

pub(crate) fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn path_to_wide(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub(crate) fn win32_err(context: &'static str, err: windows::core::Error) -> PlatformError {
    PlatformError::Win32 {
        context,
        message: err.to_string(),
    }
}

/// Strips Windows extended-length verbatim prefixes (`\\?\X:\` and case-insensitive
/// `\\?\UNC\`) rejected by `StorageFile::GetFileFromPathAsync` and some Shell APIs,
/// leaving device/volume paths untouched.
pub(crate) fn strip_extended_prefix(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if raw
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(r"\\?\UNC\"))
    {
        return format!(r"\\{}", &raw[8..]);
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'\\'
        {
            return rest.to_string();
        }
    }
    raw.into_owned()
}

pub(crate) fn absolute_clean_path(path: &Path) -> Result<String, PlatformError> {
    let abs = std::path::absolute(path)?;
    Ok(strip_extended_prefix(&abs))
}

pub(crate) struct HandleGuard(pub HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an owned, valid Win32 handle released once on drop.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Thread-affine guard calling `CoUninitialize` on drop (`!Send + !Sync`).
pub(crate) struct ComApartmentGuard(PhantomData<*const ()>);

impl ComApartmentGuard {
    /// Initializes STA COM on the current thread and fails if initialization returns an error HRESULT.
    pub(crate) fn init_sta(context: &'static str) -> Result<Self, PlatformError> {
        // SAFETY: Standard per-thread STA COM initialization with null reserved pointer.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_err() {
            let msg = hr.message();
            return Err(PlatformError::Win32 {
                context,
                message: if msg.is_empty() {
                    format!("HRESULT 0x{:08X}", hr.0)
                } else {
                    msg
                },
            });
        }
        Ok(Self(PhantomData))
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        // SAFETY: Matches a successful `CoInitializeEx` call on the same thread.
        unsafe {
            CoUninitialize();
        }
    }
}

/// Initializes STA COM on the current thread if not already initialized.
/// Returns `None` when COM is already initialized with a different mode (e.g. MTA)
/// so callers do not invoke an unmatched `CoUninitialize`.
pub(crate) fn ensure_com_for_shell() -> Option<ComApartmentGuard> {
    // SAFETY: Standard per-thread COM apartment initialization with null reserved pointer.
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if hr.is_ok() {
        return Some(ComApartmentGuard(PhantomData));
    }
    if hr != RPC_E_CHANGED_MODE {
        tracing::debug!(hresult = %format_args!("0x{:08X}", hr.0), "CoInitializeEx(shell) failed");
    }
    None
}

pub(crate) struct PidlGuard(pub *mut ITEMIDLIST);

impl Drop for PidlGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was allocated by `ILCreateFromPathW` and is freed once here.
            unsafe {
                ILFree(Some(self.0.cast_const()));
            }
        }
    }
}

pub(crate) struct PwstrGuard(pub PWSTR);

impl PwstrGuard {
    pub(crate) fn to_string_lossy(&self) -> String {
        if self.0.is_null() {
            return String::new();
        }
        // SAFETY: `self.0` is non-null and points to a NUL-terminated UTF-16 buffer owned by this guard.
        unsafe { String::from_utf16_lossy(self.0.as_wide()) }
    }

    pub(crate) fn to_path_buf(&self) -> Option<PathBuf> {
        if self.0.is_null() {
            return None;
        }
        // SAFETY: `self.0` is non-null and points to a NUL-terminated UTF-16 buffer owned by this guard.
        let wide = unsafe { self.0.as_wide() };
        (!wide.is_empty()).then(|| PathBuf::from(OsString::from_wide(wide)))
    }
}

impl Drop for PwstrGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was allocated via COM task allocator (`CoTaskMemAlloc`) and is freed once.
            unsafe {
                CoTaskMemFree(Some(self.0.as_ptr().cast::<c_void>()));
            }
        }
    }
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
            strip_extended_prefix(Path::new(r"\\?\unc\server\share\lock.jpg")),
            r"\\server\share\lock.jpg"
        );
        assert_eq!(
            strip_extended_prefix(Path::new(r"\\?\Volume{abc}\lock.jpg")),
            r"\\?\Volume{abc}\lock.jpg"
        );
        assert_eq!(
            strip_extended_prefix(Path::new(r"C:\Users\demo\lock.jpg")),
            r"C:\Users\demo\lock.jpg"
        );
        assert_eq!(strip_extended_prefix(Path::new(r"C:\壁纸")), r"C:\壁纸");
        assert_eq!(strip_extended_prefix(Path::new(r"D:\图片")), r"D:\图片");
        assert_eq!(
            strip_extended_prefix(Path::new(r"C:\下载\walldeck.exe")),
            r"C:\下载\walldeck.exe"
        );
        assert_eq!(
            strip_extended_prefix(Path::new(r"\\?\UNC\server\share\壁纸.jpg")),
            r"\\server\share\壁纸.jpg"
        );
        assert_eq!(
            strip_extended_prefix(Path::new(r"\\?\C:\壁纸\a.jpg")),
            r"C:\壁纸\a.jpg"
        );
    }
}
