use std::ffi::c_void;

use windows::Win32::Foundation::{GetLastError, HWND, NO_ERROR, SetLastError};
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
use crate::util::win32_err;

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
/// Clears `WS_SYSMENU` for transparent system backdrops so DWM stops painting its own
/// duplicate caption buttons (`— □ ×`) behind our custom client-side controls, and
/// restores `WS_SYSMENU` when switching back to `BackdropKind::None`.
pub fn apply_system_backdrop(hwnd_raw: isize, kind: BackdropKind) -> Result<(), PlatformError> {
    if hwnd_raw == 0 {
        return Err(PlatformError::InvalidWindowHandle);
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    let value = kind.to_win32();
    // SAFETY: `hwnd` is non-null and `&value` points to a valid `DWM_SYSTEMBACKDROP_TYPE` matching `size_of`.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&value as *const DWM_SYSTEMBACKDROP_TYPE).cast(),
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        )
    }
    .map_err(|err| win32_err("DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)", err))?;

    set_native_caption_buttons_visible(hwnd, kind == BackdropKind::None);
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
    // SAFETY: `hwnd` is non-null and `&margins` is initialized and lives for the call.
    unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) }
        .map_err(|err| win32_err("DwmExtendFrameIntoClientArea", err))
}

/// Syncs Windows 11 native title bar dark/light mode with the app theme.
pub fn set_immersive_dark_mode(hwnd_raw: isize, dark: bool) -> Result<(), PlatformError> {
    if hwnd_raw == 0 {
        return Err(PlatformError::InvalidWindowHandle);
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    let value: i32 = i32::from(dark);
    // SAFETY: `hwnd` is non-null and `&value` points to a valid `BOOL`-sized `i32` matching `size_of`.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&value as *const i32).cast(),
            size_of::<i32>() as u32,
        )
    }
    .map_err(|err| win32_err("DwmSetWindowAttribute(DWMWA_USE_IMMERSIVE_DARK_MODE)", err))
}

/// Toggles `WS_SYSMENU` while keeping `WS_CAPTION` so Win11 retains rounded corners,
/// native shadow, and snap behaviors without drawing ghost caption buttons behind
/// transparent backdrop surfaces.
fn set_native_caption_buttons_visible(hwnd: HWND, visible: bool) {
    // SAFETY: Clears thread error state and reads window style bits for the valid non-null `hwnd`.
    let (style, get_err) = unsafe {
        SetLastError(NO_ERROR);
        let style = GetWindowLongW(hwnd, GWL_STYLE);
        (style, GetLastError())
    };
    if style == 0 && get_err != NO_ERROR {
        tracing::warn!(code = get_err.0, "GetWindowLongW(GWL_STYLE) failed");
        return;
    }
    let sysmenu = WS_SYSMENU.0 as i32;
    let next_style = if visible {
        style | sysmenu
    } else {
        style & !sysmenu
    };
    if next_style == style {
        return;
    }
    // SAFETY: Updates `GWL_STYLE` on `hwnd` and forces a non-client frame refresh.
    let (prev, set_err) = unsafe {
        SetLastError(NO_ERROR);
        let prev = SetWindowLongW(hwnd, GWL_STYLE, next_style);
        (prev, GetLastError())
    };
    if prev == 0 && set_err != NO_ERROR {
        tracing::warn!(code = set_err.0, "SetWindowLongW(GWL_STYLE) failed");
        return;
    }
    // SAFETY: Triggers frame recalculation without moving, resizing, activating, or reordering `hwnd`.
    if let Err(err) = unsafe {
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    } {
        tracing::warn!(error = %err, "SetWindowPos(SWP_FRAMECHANGED) failed");
    }
}
