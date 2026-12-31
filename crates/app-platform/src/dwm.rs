use std::ffi::c_void;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW,
    DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetWindowLongW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SetWindowLongW, SetWindowPos, WS_SYSMENU,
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

/// Applies a Windows 11 system backdrop via `DwmExtendFrameIntoClientArea` and
/// `DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)`.
///
/// Clears `WS_SYSMENU` on the frameless window so DWM stops painting its own
/// duplicate caption buttons (`— □ ×`) behind our custom client-side controls
/// when the `Root` surface is transparent.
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
    })?;

    if kind != BackdropKind::None {
        hide_native_caption_buttons(hwnd);
    }
    let margins = if kind == BackdropKind::None {
        // Keep a 1px top inset so frameless Win11 windows retain native shadow/rounding.
        MARGINS {
            cxLeftWidth: 0,
            cxRightWidth: 0,
            cyTopHeight: 1,
            cyBottomHeight: 0,
        }
    } else {
        MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        }
    };
    unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) }.map_err(|e| PlatformError::Win32 {
        context: "DwmExtendFrameIntoClientArea",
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

/// Removes `WS_SYSMENU` while keeping `WS_CAPTION` so Win11 retains rounded
/// corners, native shadow, and snap behaviors without drawing ghost caption buttons.
fn hide_native_caption_buttons(hwnd: HWND) {
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) };
    let sysmenu = WS_SYSMENU.0 as i32;
    if style & sysmenu == 0 {
        return;
    }
    unsafe {
        SetWindowLongW(hwnd, GWL_STYLE, style & !sysmenu);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}
