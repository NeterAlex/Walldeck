use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use app_domain::{MotionMode, ThemeMode, WindowBackdropMode};
use app_platform::{
    BackdropKind, apply_system_backdrop, read_apps_use_light_theme, set_immersive_dark_mode,
};
use gpui_kit::base::{ReduceMotionPreference, set_reduce_motion_preference};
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

/// Applies the selected `ThemeMode` onto `gpui-component`'s global `Theme`
/// and syncs the Windows 11 Fluent palette onto `Theme::colors` so `cx.theme()`
/// is the single source of truth across components and app views.
pub fn apply_theme(mode: ThemeMode, cx: &mut App) {
    let is_dark = resolve_is_dark(mode);
    let target = if is_dark {
        ComponentThemeMode::Dark
    } else {
        ComponentThemeMode::Light
    };
    Theme::change(target, None, cx);
    let palette = fluent_tokens_for_dark(is_dark);
    Theme::update(cx, |theme| {
        theme.colors.sidebar = palette.sidebar;
        theme.colors.sidebar_border = palette.border;
        theme.colors.sidebar_foreground = palette.text;
        theme.colors.sidebar_accent = palette.hover;
        theme.colors.sidebar_accent_foreground = palette.text;
        theme.colors.background = palette.canvas;
        theme.colors.popover = palette.surface;
        theme.colors.popover_foreground = palette.text;
        theme.colors.border = palette.border;
        theme.colors.list_hover = palette.hover;
        theme.colors.muted = palette.segment_track;
        theme.colors.list_active = palette.segment_active;
        theme.colors.secondary = palette.segment_track;
        theme.colors.secondary_foreground = palette.text;
        theme.colors.primary = palette.primary_bg;
        theme.colors.primary_foreground = palette.primary_fg;
        theme.colors.accent = palette.accent;
        theme.colors.foreground = palette.text;
        theme.colors.muted_foreground = palette.muted;
    });
}

/// Applies the user's `MotionMode` preference onto `gpui-base`'s global reduced-motion state.
pub fn apply_motion_preference(mode: MotionMode, cx: &mut App) {
    let preference = match mode {
        MotionMode::System => ReduceMotionPreference::System,
        MotionMode::On => ReduceMotionPreference::Allow,
        MotionMode::Reduced => ReduceMotionPreference::Reduce,
    };
    set_reduce_motion_preference(preference, cx);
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

/// Centralized palette for wallpaper-overlay scrims, pills, and preview controls.
/// These intentionally stay high-contrast dark/light regardless of app theme mode.
#[derive(Debug, Clone, Copy)]
pub struct OverlayPalette {
    pub modal_backdrop: Hsla,
    pub preview_backdrop: Hsla,
    pub scrim_top: Hsla,
    pub scrim_bottom: Hsla,
    pub surface: Hsla,
    pub surface_strong: Hsla,
    pub stage_panel: Hsla,
    pub pill_dark: Hsla,
    pub pill_current: Hsla,
    pub pill_lock: Hsla,
    pub current_bg: Hsla,
    pub current_border: Hsla,
    pub current_fg: Hsla,
    pub lock_bg: Hsla,
    pub lock_border: Hsla,
    pub lock_fg: Hsla,
    pub loading_bg: Hsla,
    pub error_bg: Hsla,
    pub error_border: Hsla,
    pub error_fg: Hsla,
    pub error_icon: Hsla,
    pub border_subtle: Hsla,
    pub border: Hsla,
    pub border_faint: Hsla,
    pub action_bg: Hsla,
    pub action_bg_alt: Hsla,
    pub action_hover: Hsla,
    pub action_hover_alt: Hsla,
    pub action_danger_hover: Hsla,
    pub primary_bg: Hsla,
    pub primary_hover: Hsla,
    pub primary_fg: Hsla,
    pub preview_primary_bg: Hsla,
    pub preview_primary_hover: Hsla,
    pub preview_primary_fg: Hsla,
    pub text: Hsla,
    pub text_bright: Hsla,
    pub text_dim: Hsla,
    pub text_meta: Hsla,
    pub text_muted: Hsla,
    pub text_muted_dim: Hsla,
    pub text_soft: Hsla,
    pub nav_hover: Hsla,
    pub star_active: Hsla,
}

pub fn overlay_palette() -> OverlayPalette {
    OverlayPalette {
        modal_backdrop: gpui_kit::rgba(0x00000088).into(),
        preview_backdrop: gpui_kit::rgba(0x090b10d9).into(),
        scrim_top: gpui_kit::rgba(0x090b1000).into(),
        scrim_bottom: gpui_kit::rgba(0x090b10e6).into(),
        surface: gpui_kit::rgba(0x141820cc).into(),
        surface_strong: gpui_kit::rgba(0x141820e6).into(),
        stage_panel: gpui_kit::rgba(0x181c24cc).into(),
        pill_dark: gpui_kit::rgba(0x10121699).into(),
        pill_current: gpui_kit::rgba(0x18181bcc).into(),
        pill_lock: gpui_kit::rgba(0x065f46cc).into(),
        current_bg: gpui_kit::rgba(0x3b82f644).into(),
        current_border: gpui_kit::rgba(0x60a5fa88).into(),
        current_fg: gpui_kit::rgba(0xeff6ffff).into(),
        lock_bg: gpui_kit::rgba(0x10b98133).into(),
        lock_border: gpui_kit::rgba(0x34d39977).into(),
        lock_fg: gpui_kit::rgba(0xd1fae5ff).into(),
        loading_bg: gpui_kit::rgba(0x1e2430cc).into(),
        error_bg: gpui_kit::rgba(0x7f1d1dcc).into(),
        error_border: gpui_kit::rgba(0xf8717166).into(),
        error_fg: gpui_kit::rgba(0xfee2e2ff).into(),
        error_icon: gpui_kit::rgba(0xfca5a5ff).into(),
        border_subtle: gpui_kit::rgba(0xffffff1a).into(),
        border: gpui_kit::rgba(0xffffff22).into(),
        border_faint: gpui_kit::rgba(0xffffff1f).into(),
        action_bg: gpui_kit::rgba(0x26303bcc).into(),
        action_bg_alt: gpui_kit::rgba(0x26303bd9).into(),
        action_hover: gpui_kit::rgba(0x3f4c5cf2).into(),
        action_hover_alt: gpui_kit::rgba(0x394653f2).into(),
        action_danger_hover: gpui_kit::rgba(0x7f1d1de6).into(),
        primary_bg: gpui_kit::rgba(0xffffffff).into(),
        primary_hover: gpui_kit::rgba(0xe5e7ebff).into(),
        primary_fg: gpui_kit::rgba(0x18181bff).into(),
        preview_primary_bg: gpui_kit::rgba(0xf8fafcff).into(),
        preview_primary_hover: gpui_kit::rgba(0xe2e8f0ff).into(),
        preview_primary_fg: gpui_kit::rgba(0x0f172aff).into(),
        text: gpui_kit::rgba(0xf8fafaff).into(),
        text_bright: gpui_kit::rgba(0xf8fafcff).into(),
        text_dim: gpui_kit::rgba(0xf8fafae8).into(),
        text_meta: gpui_kit::rgba(0xf8fafab8).into(),
        text_muted: gpui_kit::rgba(0xcbd5e1ff).into(),
        text_muted_dim: gpui_kit::rgba(0xcbd5e1cc).into(),
        text_soft: gpui_kit::rgba(0xe2e8f0ff).into(),
        nav_hover: gpui_kit::rgba(0x334155e6).into(),
        star_active: gpui_kit::rgba(0xf59e0bff).into(),
    }
}

/// Derives `FluentTokens` directly from `gpui-component`'s global `Theme`.
pub fn fluent_tokens_from_theme(theme: &Theme) -> FluentTokens {
    FluentTokens {
        sidebar: theme.colors.sidebar,
        canvas: theme.colors.background,
        surface: theme.colors.popover,
        border: theme.colors.border,
        hover: theme.colors.list_hover,
        segment_track: theme.colors.muted,
        segment_active: theme.colors.list_active,
        primary_bg: theme.colors.primary,
        primary_fg: theme.colors.primary_foreground,
        accent: theme.colors.accent,
        text: theme.colors.foreground,
        muted: theme.colors.muted_foreground,
    }
}

pub fn fluent_tokens_for_dark(is_dark: bool) -> FluentTokens {
    if is_dark {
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

pub fn fluent_tokens(mode: ThemeMode) -> FluentTokens {
    fluent_tokens_for_dark(resolve_is_dark(mode))
}
