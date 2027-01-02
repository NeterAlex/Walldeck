use windows::Win32::Foundation::{GetLastError, HWND, NO_ERROR, SetLastError};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW,
    DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWINDOWATTRIBUTE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetWindowLongW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SetWindowLongW, SetWindowPos, WS_SYSMENU,
};

use crate::PlatformError;
use crate::util::{hwnd_from_raw, win32_err};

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

fn set_dwm_attr<T>(
    hwnd_raw: isize,
    attr: DWMWINDOWATTRIBUTE,
    value: &T,
    context: &'static str,
) -> Result<HWND, PlatformError> {
    if hwnd_raw == 0 {
        return Err(PlatformError::InvalidWindowHandle);
    }
    let hwnd = hwnd_from_raw(hwnd_raw);
    let size = u32::try_from(size_of::<T>()).map_err(|_| PlatformError::Win32 {
        context,
        message: "DWM attribute size exceeds u32".to_string(),
    })?;
    // SAFETY: Win32 validates the caller-supplied `hwnd` handle (invoke on the owning UI thread),
    // and `value` points to an initialized `T` matching `size` bytes.
    unsafe { DwmSetWindowAttribute(hwnd, attr, std::ptr::from_ref(value).cast(), size) }
        .map_err(|err| win32_err(context, err))?;
    Ok(hwnd)
}

fn window_long_checked(label: &'static str, op: impl FnOnce() -> i32) -> Option<i32> {
    // SAFETY: Clears calling thread's last-error state immediately before a `Get/SetWindowLongW` call.
    unsafe { SetLastError(NO_ERROR) };
    let value = op();
    // SAFETY: Reads calling thread's last-error state immediately after the call.
    let err = unsafe { GetLastError() };
    if value == 0 && err != NO_ERROR {
        tracing::warn!(code = err.0, "{label} failed");
        return None;
    }
    Some(value)
}

/// Applies a Windows 11 system backdrop via `DwmExtendFrameIntoClientArea` and
/// `DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)`.
///
/// Clears `WS_SYSMENU` for transparent system backdrops so DWM stops painting its own
/// duplicate caption buttons (`— □ ×`) behind our custom client-side controls, and
/// restores `WS_SYSMENU` when switching back to `BackdropKind::None`.
/// Callers should invoke this on the window's owning UI thread.
pub fn apply_system_backdrop(hwnd_raw: isize, kind: BackdropKind) -> Result<(), PlatformError> {
    let value = kind.to_win32();
    let hwnd = set_dwm_attr(
        hwnd_raw,
        DWMWA_SYSTEMBACKDROP_TYPE,
        &value,
        "DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)",
    )?;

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
    // SAFETY: Win32 validates `hwnd` and `&margins` is initialized for the duration of the call.
    unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) }
        .map_err(|err| win32_err("DwmExtendFrameIntoClientArea", err))
}

/// Syncs Windows 11 native title bar dark/light mode with the app theme.
/// Callers should invoke this on the window's owning UI thread.
pub fn set_immersive_dark_mode(hwnd_raw: isize, dark: bool) -> Result<(), PlatformError> {
    let value: i32 = i32::from(dark);
    set_dwm_attr(
        hwnd_raw,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &value,
        "DwmSetWindowAttribute(DWMWA_USE_IMMERSIVE_DARK_MODE)",
    )?;
    Ok(())
}

/// Toggles `WS_SYSMENU` while keeping `WS_CAPTION` so Win11 retains rounded corners,
/// native shadow, and snap behaviors without drawing ghost caption buttons behind
/// transparent backdrop surfaces.
fn set_native_caption_buttons_visible(hwnd: HWND, visible: bool) {
    let Some(style) = window_long_checked("GetWindowLongW(GWL_STYLE)", || {
        // SAFETY: Win32 validates `hwnd` when reading window style bits.
        unsafe { GetWindowLongW(hwnd, GWL_STYLE) }
    }) else {
        return;
    };
    let sysmenu = WS_SYSMENU.0.cast_signed();
    let next_style = if visible {
        style | sysmenu
    } else {
        style & !sysmenu
    };
    if next_style == style {
        return;
    }
    if window_long_checked("SetWindowLongW(GWL_STYLE)", || {
        // SAFETY: Updates `GWL_STYLE` on `hwnd` prior to forcing a non-client frame refresh.
        unsafe { SetWindowLongW(hwnd, GWL_STYLE, next_style) }
    })
    .is_none()
    {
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
