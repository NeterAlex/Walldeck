use app_platform::{BackdropKind, apply_system_backdrop, read_apps_use_light_theme, set_immersive_dark_mode};
use app_store::{ThemeMode, WindowBackdropMode};
use gpui_kit::component::theme::{Theme, ThemeMode as ComponentThemeMode};
use gpui_kit::{App, Hsla, Window, WindowBackgroundAppearance};
use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};

/// Resolves whether the UI should render in dark mode.
pub fn resolve_is_dark(mode: ThemeMode) -> bool {
    match mode {
        ThemeMode::System => !read_apps_use_light_theme(),
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
    }
}

/// Applies the selected `ThemeMode` onto `gpui-component`'s global `Theme`.
pub fn apply_theme(mode: ThemeMode, cx: &mut App) {
    let target = if resolve_is_dark(mode) {
        ComponentThemeMode::Dark
    } else {
        ComponentThemeMode::Light
    };
    Theme::change(target, None, cx);
}

pub fn backdrop_to_window_bg(mode: WindowBackdropMode) -> WindowBackgroundAppearance {
    match mode {
        WindowBackdropMode::None => WindowBackgroundAppearance::Opaque,
        WindowBackdropMode::Mica => WindowBackgroundAppearance::MicaBackdrop,
        WindowBackdropMode::MicaAlt => WindowBackgroundAppearance::MicaAltBackdrop,
        // Use Transparent so GPUI does not invoke legacy SetWindowCompositionAttribute;
        // official Win11 DWM Acrylic (`DWMSBT_TRANSIENTWINDOW`) is set right below.
        WindowBackdropMode::Acrylic => WindowBackgroundAppearance::Transparent,
    }
}

/// Applies Windows 11 system backdrop material and dark-mode title bar attribute.
/// Safe no-op in headless test windows where `HasWindowHandle` returns `Err`.
pub fn apply_window_backdrop(mode: WindowBackdropMode, is_dark: bool, window: &mut Window) {
    window.set_background_appearance(backdrop_to_window_bg(mode));
    let Ok(handle) = window.window_handle() else {
        return;
    };
    if let RawWindowHandle::Win32(win32) = handle.as_raw() {
        let hwnd = win32.hwnd.get();
        let _ = set_immersive_dark_mode(hwnd, is_dark);
        match mode {
            WindowBackdropMode::Acrylic => {
                if let Err(err) = apply_system_backdrop(hwnd, BackdropKind::Acrylic) {
                    tracing::warn!(error = %err, "failed to enable Acrylic backdrop");
                }
            }
            WindowBackdropMode::None => {
                let _ = apply_system_backdrop(hwnd, BackdropKind::None);
            }
            WindowBackdropMode::Mica => {
                let _ = apply_system_backdrop(hwnd, BackdropKind::Mica);
            }
            WindowBackdropMode::MicaAlt => {
                let _ = apply_system_backdrop(hwnd, BackdropKind::Tabbed);
            }
        }
    }
}

pub fn root_bg_with_backdrop(base: Hsla, mode: WindowBackdropMode) -> Hsla {
    match mode {
        WindowBackdropMode::None => base,
        WindowBackdropMode::Mica | WindowBackdropMode::MicaAlt => base.alpha(0.72),
        WindowBackdropMode::Acrylic => base.alpha(0.56),
    }
}

pub fn sidebar_bg_with_backdrop(base: Hsla, mode: WindowBackdropMode) -> Hsla {
    match mode {
        WindowBackdropMode::None => base,
        WindowBackdropMode::Mica | WindowBackdropMode::MicaAlt => base.alpha(0.58),
        WindowBackdropMode::Acrylic => base.alpha(0.45),
    }
}
