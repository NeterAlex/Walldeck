use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use app_domain::{ThemeMode, WindowBackdropMode};
use app_platform::{
    BackdropKind, apply_system_backdrop, read_apps_use_light_theme, set_immersive_dark_mode,
};
use gpui_kit::component::theme::{Theme, ThemeMode as ComponentThemeMode};
use gpui_kit::{App, Hsla, Styled as _, Window, WindowBackgroundAppearance, transparent_black};
use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};

static SYSTEM_IS_LIGHT: OnceLock<AtomicBool> = OnceLock::new();

fn system_is_light_cell() -> &'static AtomicBool {
    SYSTEM_IS_LIGHT.get_or_init(|| AtomicBool::new(read_apps_use_light_theme()))
}

/// Updates the cached system light/dark preference when the OS theme watcher fires.
pub fn set_cached_system_is_light(is_light: bool) {
    let cell = SYSTEM_IS_LIGHT.get_or_init(|| AtomicBool::new(is_light));
    cell.store(is_light, Ordering::Release);
}

/// Resolves whether the UI should render in dark mode.
pub fn resolve_is_dark(mode: ThemeMode) -> bool {
    match mode {
        ThemeMode::System => !system_is_light_cell().load(Ordering::Acquire),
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
        // Use `MicaBackdrop` (not `Transparent`) so GPUI keeps the premultiplied
        // DirectComposition swapchain without calling legacy
        // `SetWindowCompositionAttribute(ACCENT_ENABLE_TRANSPARENTGRADIENT)`, which
        // overrides `DWMSBT_TRANSIENTWINDOW` (system Acrylic) set immediately below.
        WindowBackdropMode::Acrylic => WindowBackgroundAppearance::MicaBackdrop,
    }
}

/// Applies Windows 11 system backdrop material, clears `gpui-component`'s opaque
/// `Root` background when a backdrop is active, and syncs title bar dark mode.
/// Safe no-op for the Win32 calls in headless test windows where `HasWindowHandle` returns `Err`.
pub fn apply_window_backdrop(
    mode: WindowBackdropMode,
    is_dark: bool,
    window: &mut Window,
    cx: &mut App,
) {
    window.set_background_appearance(backdrop_to_window_bg(mode));
    if let Some(root) = window.root::<gpui_kit::base::Root>().flatten() {
        root.update(cx, |root, cx| {
            // `gpui-component`'s `RootPlugin::style` paints an opaque `tokens.background`
            // behind our content; overriding `Root`'s own style runs after plugins and lets
            // the DWM backdrop show through without mutating global theme tokens used by overlays.
            root.style().background = if mode == WindowBackdropMode::None {
                None
            } else {
                Some(transparent_black().into())
            };
            cx.notify();
        });
    }
    let Ok(handle) = window.window_handle() else {
        return;
    };
    if let RawWindowHandle::Win32(win32) = handle.as_raw() {
        let hwnd = win32.hwnd.get();
        if let Err(err) = set_immersive_dark_mode(hwnd, is_dark) {
            tracing::warn!(error = %err, is_dark, "failed to set immersive dark mode");
        }
        let backdrop_kind = match mode {
            WindowBackdropMode::Acrylic => BackdropKind::Acrylic,
            WindowBackdropMode::None => BackdropKind::None,
            WindowBackdropMode::Mica => BackdropKind::Mica,
            WindowBackdropMode::MicaAlt => BackdropKind::Tabbed,
        };
        if let Err(err) = apply_system_backdrop(hwnd, backdrop_kind) {
            tracing::warn!(error = %err, ?mode, "failed to apply system backdrop");
        }
    }
}

pub fn root_bg_with_backdrop(base: Hsla, mode: WindowBackdropMode) -> Hsla {
    match mode {
        WindowBackdropMode::None => base,
        WindowBackdropMode::Mica | WindowBackdropMode::MicaAlt => base.alpha(0.08),
        WindowBackdropMode::Acrylic => base.alpha(0.08),
    }
}

pub fn sidebar_bg_with_backdrop(base: Hsla, mode: WindowBackdropMode) -> Hsla {
    match mode {
        WindowBackdropMode::None => base,
        WindowBackdropMode::Mica | WindowBackdropMode::MicaAlt => base.alpha(0.0),
        WindowBackdropMode::Acrylic => base.alpha(0.0),
    }
}

pub fn panel_bg_with_backdrop(base: Hsla, mode: WindowBackdropMode) -> Hsla {
    match mode {
        WindowBackdropMode::None => base,
        WindowBackdropMode::Mica | WindowBackdropMode::MicaAlt => base.alpha(0.52),
        WindowBackdropMode::Acrylic => base.alpha(0.36),
    }
}

/// Semantic colors used across the unified frame, elevated content panel, gallery, and settings.
#[derive(Debug, Clone, Copy)]
pub struct FluentTokens {
    pub sidebar: Hsla,
    pub canvas: Hsla,
    pub surface: Hsla,
    pub border: Hsla,
    pub hover: Hsla,
    pub segment_track: Hsla,
    pub segment_active: Hsla,
    pub primary_bg: Hsla,
    pub primary_fg: Hsla,
    pub accent: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
}

pub fn fluent_tokens(mode: ThemeMode) -> FluentTokens {
    if resolve_is_dark(mode) {
        FluentTokens {
            sidebar: gpui_kit::rgba(0x141416ff).into(),
            canvas: gpui_kit::rgba(0x1c1c1fff).into(),
            surface: gpui_kit::rgba(0x252529ff).into(),
            border: gpui_kit::rgba(0xffffff14).into(),
            hover: gpui_kit::rgba(0xffffff0e).into(),
            segment_track: gpui_kit::rgba(0xffffff10).into(),
            segment_active: gpui_kit::rgba(0x34343aff).into(),
            primary_bg: gpui_kit::rgba(0xf4f4f5ff).into(),
            primary_fg: gpui_kit::rgba(0x18181bff).into(),
            accent: gpui_kit::rgba(0x60cdffff).into(),
            text: gpui_kit::rgba(0xf4f4f5ff).into(),
            muted: gpui_kit::rgba(0x9ca3afff).into(),
        }
    } else {
        FluentTokens {
            sidebar: gpui_kit::rgba(0xf0f1f4ff).into(),
            canvas: gpui_kit::rgba(0xfafbfcff).into(),
            surface: gpui_kit::rgba(0xffffffff).into(),
            border: gpui_kit::rgba(0x00000012).into(),
            hover: gpui_kit::rgba(0x0000000b).into(),
            segment_track: gpui_kit::rgba(0x0000000e).into(),
            segment_active: gpui_kit::rgba(0xffffffff).into(),
            primary_bg: gpui_kit::rgba(0x18181bff).into(),
            primary_fg: gpui_kit::rgba(0xffffffff).into(),
            accent: gpui_kit::rgba(0x0067c0ff).into(),
            text: gpui_kit::rgba(0x18181bff).into(),
            muted: gpui_kit::rgba(0x6b7280ff).into(),
        }
    }
}
