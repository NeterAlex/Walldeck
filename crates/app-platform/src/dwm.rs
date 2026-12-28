use std::ffi::c_void;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW,
    DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DwmSetWindowAttribute,
};

use crate::PlatformError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropKind {
    None,
    Mica,
    Acrylic,
    Tabbed,
}

impl BackdropKind {
    fn to_win32(self) -> DWM_SYSTEMBACKDROP_TYPE {
        match self {
            Self::None => DWMSBT_NONE,
            Self::Mica => DWMSBT_MAINWINDOW,
            Self::Acrylic => DWMSBT_TRANSIENTWINDOW,
            Self::Tabbed => DWMSBT_TABBEDWINDOW,
        }
    }
}

/// Applies a Windows 11 system backdrop via `DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)`.
/// Reserved for Phase 2 visual enhancement.
pub fn apply_system_backdrop(hwnd_raw: isize, kind: BackdropKind) -> Result<(), PlatformError> {
    if hwnd_raw == 0 {
        return Err(PlatformError::InvalidWindowHandle);
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    let value = kind.to_win32();
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&value as *const DWM_SYSTEMBACKDROP_TYPE).cast(),
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        )
    }
    .map_err(|e| PlatformError::Win32 {
        context: "DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)",
        message: e.to_string(),
    })
}

/// Syncs Windows 11 native title bar dark/light mode with the app theme.
pub fn set_immersive_dark_mode(hwnd_raw: isize, dark: bool) -> Result<(), PlatformError> {
    if hwnd_raw == 0 {
        return Err(PlatformError::InvalidWindowHandle);
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    let value: i32 = i32::from(dark);
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&value as *const i32).cast(),
            size_of::<i32>() as u32,
        )
    }
    .map_err(|e| PlatformError::Win32 {
        context: "DwmSetWindowAttribute(DWMWA_USE_IMMERSIVE_DARK_MODE)",
        message: e.to_string(),
    })
}
