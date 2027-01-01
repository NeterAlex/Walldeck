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
        theme.colors.input = palette.control_border;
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
        theme.colors.ring = palette.ring;
        if is_dark {
            theme.colors.success = gpui_kit::rgba(0x6ccb5fff).into();
            theme.colors.info = gpui_kit::rgba(0x60cdffff).into();
            theme.colors.warning = gpui_kit::rgba(0xfce100ff).into();
            theme.colors.danger = gpui_kit::rgba(0xff99a4ff).into();
            theme.colors.accent_foreground = gpui_kit::rgba(0x0f172aff).into();
        } else {
            theme.colors.success = gpui_kit::rgba(0x0f7b0fff).into();
            theme.colors.info = gpui_kit::rgba(0x0067c0ff).into();
            theme.colors.warning = gpui_kit::rgba(0x9d5d00ff).into();
            theme.colors.danger = gpui_kit::rgba(0xc42b1cff).into();
            theme.colors.accent_foreground = gpui_kit::rgba(0xffffffff).into();
        }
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
        WindowBackdropMode::Mica | WindowBackdropMode::MicaAlt => base.alpha(0.18),
        WindowBackdropMode::Acrylic => base.alpha(0.24),
    }
}

pub fn sidebar_bg_with_backdrop(base: Hsla, mode: WindowBackdropMode) -> Hsla {
    match mode {
        WindowBackdropMode::None => base,
        // Keep sufficient tint over DWM backdrops so muted sidebar labels retain AA contrast
        // even against pure black or pure white desktop wallpaper behind the window.
        WindowBackdropMode::Mica | WindowBackdropMode::MicaAlt => base.alpha(0.84),
        WindowBackdropMode::Acrylic => base.alpha(0.84),
    }
}

pub fn panel_bg_with_backdrop(base: Hsla, mode: WindowBackdropMode) -> Hsla {
    match mode {
        WindowBackdropMode::None => base,
        WindowBackdropMode::Mica | WindowBackdropMode::MicaAlt => base.alpha(0.90),
        WindowBackdropMode::Acrylic => base.alpha(0.86),
    }
}

/// Semantic colors used across the unified frame, elevated content panel, gallery, and settings.
#[derive(Debug, Clone, Copy)]
pub struct FluentTokens {
    pub sidebar: Hsla,
    pub canvas: Hsla,
    pub surface: Hsla,
    pub border: Hsla,
    pub control_border: Hsla,
    pub hover: Hsla,
    pub segment_track: Hsla,
    pub segment_active: Hsla,
    pub primary_bg: Hsla,
    pub primary_fg: Hsla,
    pub accent: Hsla,
    pub ring: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub window_close_hover_bg: Hsla,
    pub window_close_hover_fg: Hsla,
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
        pill_dark: gpui_kit::rgba(0x101216cc).into(),
        pill_current: gpui_kit::rgba(0x18181bd9).into(),
        pill_lock: gpui_kit::rgba(0x065f46eb).into(),
        current_bg: gpui_kit::rgba(0x3b82f644).into(),
        current_border: gpui_kit::rgba(0x60a5fa88).into(),
        current_fg: gpui_kit::rgba(0xeff6ffff).into(),
        lock_bg: gpui_kit::rgba(0x10b98133).into(),
        lock_border: gpui_kit::rgba(0x34d39977).into(),
        lock_fg: gpui_kit::rgba(0xecfdf5ff).into(),
        loading_bg: gpui_kit::rgba(0x1e2430d9).into(),
        error_bg: gpui_kit::rgba(0x7f1d1dcc).into(),
        error_border: gpui_kit::rgba(0xf8717166).into(),
        error_fg: gpui_kit::rgba(0xfee2e2ff).into(),
        error_icon: gpui_kit::rgba(0xfca5a5ff).into(),
        border_subtle: gpui_kit::rgba(0xffffff24).into(),
        border: gpui_kit::rgba(0xffffff2c).into(),
        border_faint: gpui_kit::rgba(0xffffff1f).into(),
        action_bg: gpui_kit::rgba(0x26303bd9).into(),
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
        text_meta: gpui_kit::rgba(0xf8fafadc).into(),
        text_muted: gpui_kit::rgba(0xcbd5e1ff).into(),
        text_muted_dim: gpui_kit::rgba(0xcbd5e1e0).into(),
        text_soft: gpui_kit::rgba(0xe2e8f0ff).into(),
        nav_hover: gpui_kit::rgba(0x334155e6).into(),
        star_active: gpui_kit::rgba(0xfbbf24ff).into(),
    }
}

/// Derives `FluentTokens` directly from `gpui-component`'s global `Theme`.
pub fn fluent_tokens_from_theme(theme: &Theme) -> FluentTokens {
    FluentTokens {
        sidebar: theme.colors.sidebar,
        canvas: theme.colors.background,
        surface: theme.colors.popover,
        border: theme.colors.border,
        control_border: theme.colors.input,
        hover: theme.colors.list_hover,
        segment_track: theme.colors.muted,
        segment_active: theme.colors.list_active,
        primary_bg: theme.colors.primary,
        primary_fg: theme.colors.primary_foreground,
        accent: theme.colors.accent,
        ring: theme.colors.ring,
        text: theme.colors.foreground,
        muted: theme.colors.muted_foreground,
        window_close_hover_bg: gpui_kit::rgba(0xe81123ff).into(),
        window_close_hover_fg: gpui_kit::rgba(0xffffffff).into(),
    }
}

pub fn fluent_tokens_for_dark(is_dark: bool) -> FluentTokens {
    if is_dark {
        FluentTokens {
            sidebar: gpui_kit::rgba(0x141416ff).into(),
            canvas: gpui_kit::rgba(0x1c1c1fff).into(),
            surface: gpui_kit::rgba(0x252529ff).into(),
            border: gpui_kit::rgba(0xffffff14).into(),
            control_border: gpui_kit::rgba(0x7c8594ff).into(),
            hover: gpui_kit::rgba(0xffffff0e).into(),
            segment_track: gpui_kit::rgba(0xffffff10).into(),
            segment_active: gpui_kit::rgba(0x34343aff).into(),
            primary_bg: gpui_kit::rgba(0xf4f4f5ff).into(),
            primary_fg: gpui_kit::rgba(0x18181bff).into(),
            accent: gpui_kit::rgba(0x60cdffff).into(),
            ring: gpui_kit::rgba(0x60cdffff).into(),
            text: gpui_kit::rgba(0xf4f4f5ff).into(),
            muted: gpui_kit::rgba(0xb0b7c3ff).into(),
            window_close_hover_bg: gpui_kit::rgba(0xe81123ff).into(),
            window_close_hover_fg: gpui_kit::rgba(0xffffffff).into(),
        }
    } else {
        FluentTokens {
            sidebar: gpui_kit::rgba(0xf0f1f4ff).into(),
            canvas: gpui_kit::rgba(0xfafbfcff).into(),
            surface: gpui_kit::rgba(0xffffffff).into(),
            border: gpui_kit::rgba(0x00000012).into(),
            control_border: gpui_kit::rgba(0x767f8eff).into(),
            hover: gpui_kit::rgba(0x0000000b).into(),
            segment_track: gpui_kit::rgba(0x0000000e).into(),
            segment_active: gpui_kit::rgba(0xffffffff).into(),
            primary_bg: gpui_kit::rgba(0x18181bff).into(),
            primary_fg: gpui_kit::rgba(0xffffffff).into(),
            accent: gpui_kit::rgba(0x0067c0ff).into(),
            ring: gpui_kit::rgba(0x0067c0ff).into(),
            text: gpui_kit::rgba(0x18181bff).into(),
            muted: gpui_kit::rgba(0x4b5563ff).into(),
            window_close_hover_bg: gpui_kit::rgba(0xe81123ff).into(),
            window_close_hover_fg: gpui_kit::rgba(0xffffffff).into(),
        }
    }
}

pub fn fluent_tokens(mode: ThemeMode) -> FluentTokens {
    fluent_tokens_for_dark(resolve_is_dark(mode))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_rgb(color: Hsla) -> (f32, f32, f32, f32) {
        let rgba: gpui_kit::Rgba = color.into();
        (rgba.r, rgba.g, rgba.b, rgba.a)
    }

    fn blend(fg: Hsla, bg: Hsla) -> (f32, f32, f32) {
        let (fr, fg_, fb, fa) = to_rgb(fg);
        let (br, bg_, bb, _) = to_rgb(bg);
        (
            fr * fa + br * (1.0 - fa),
            fg_ * fa + bg_ * (1.0 - fa),
            fb * fa + bb * (1.0 - fa),
        )
    }

    fn rel_luminance((r, g, b): (f32, f32, f32)) -> f32 {
        let lin = |c: f32| {
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
    }

    fn contrast(fg: Hsla, bg_rgb: (f32, f32, f32)) -> f32 {
        let (fr, fg_, fb, fa) = to_rgb(fg);
        let fg_rgb = (
            fr * fa + bg_rgb.0 * (1.0 - fa),
            fg_ * fa + bg_rgb.1 * (1.0 - fa),
            fb * fa + bg_rgb.2 * (1.0 - fa),
        );
        let l1 = rel_luminance(fg_rgb);
        let l2 = rel_luminance(bg_rgb);
        (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
    }

    #[test]
    fn wcag_contrast_meets_aa_for_static_palettes() {
        for is_dark in [false, true] {
            let t = fluent_tokens_for_dark(is_dark);
            let bgs = [
                ("canvas", blend(t.canvas, t.canvas)),
                ("surface", blend(t.surface, t.surface)),
                ("sidebar", blend(t.sidebar, t.sidebar)),
                ("segment_active", blend(t.segment_active, t.segment_active)),
                ("seg_track@sidebar", blend(t.segment_track, t.sidebar)),
                ("seg_track@canvas", blend(t.segment_track, t.canvas)),
                ("seg_track@surface", blend(t.segment_track, t.surface)),
                ("hover@sidebar", blend(t.hover, t.sidebar)),
            ];
            for (bg_name, bg_rgb) in bgs {
                let text_ratio = contrast(t.text, bg_rgb);
                assert!(
                    text_ratio >= 4.5,
                    "is_dark={is_dark} text on {bg_name}: {text_ratio:.2}"
                );
                let muted_ratio = contrast(t.muted, bg_rgb);
                assert!(
                    muted_ratio >= 4.5,
                    "is_dark={is_dark} muted on {bg_name}: {muted_ratio:.2}"
                );
            }
            let primary_ratio = contrast(t.primary_fg, blend(t.primary_bg, t.primary_bg));
            assert!(
                primary_ratio >= 4.5,
                "is_dark={is_dark} primary_fg/bg: {primary_ratio:.2}"
            );
            let ring_ratio = contrast(t.ring, blend(t.surface, t.surface));
            assert!(
                ring_ratio >= 4.5,
                "is_dark={is_dark} ring on surface: {ring_ratio:.2}"
            );
            // WCAG 1.4.11 non-text contrast for interactive control boundaries.
            let ctrl_surface = contrast(t.control_border, blend(t.surface, t.surface));
            assert!(
                ctrl_surface >= 3.0,
                "is_dark={is_dark} control_border on surface: {ctrl_surface:.2}"
            );
            let ctrl_seg = contrast(t.control_border, blend(t.segment_track, t.surface));
            assert!(
                ctrl_seg >= 3.0,
                "is_dark={is_dark} control_border on seg_track@surface: {ctrl_seg:.2}"
            );
        }

        let ov = overlay_palette();
        let white: Hsla = gpui_kit::rgba(0xffffffff).into();
        let meta_on_white = contrast(ov.text_meta, blend(ov.action_bg, white));
        assert!(
            meta_on_white >= 4.5,
            "overlay text_meta/action_bg on white: {meta_on_white:.2}"
        );
        let muted_on_white = contrast(ov.text_muted_dim, blend(ov.loading_bg, white));
        assert!(
            muted_on_white >= 4.5,
            "overlay text_muted_dim/loading_bg on white: {muted_on_white:.2}"
        );
        let lock_on_white = contrast(ov.lock_fg, blend(ov.pill_lock, white));
        assert!(
            lock_on_white >= 4.5,
            "overlay lock_fg/pill_lock on white: {lock_on_white:.2}"
        );
        let star_on_white = contrast(ov.star_active, blend(ov.pill_dark, white));
        assert!(
            star_on_white >= 3.0,
            "overlay star_active/pill_dark on white: {star_on_white:.2}"
        );
        let win_close = contrast(
            fluent_tokens_for_dark(false).window_close_hover_fg,
            blend(
                fluent_tokens_for_dark(false).window_close_hover_bg,
                fluent_tokens_for_dark(false).window_close_hover_bg,
            ),
        );
        assert!(win_close >= 4.5, "window close hover: {win_close:.2}");
    }

    #[test]
    fn wcag_contrast_meets_aa_for_translucent_backdrops() {
        let white: Hsla = gpui_kit::rgba(0xffffffff).into();
        let black: Hsla = gpui_kit::rgba(0x000000ff).into();
        for is_dark in [false, true] {
            let t = fluent_tokens_for_dark(is_dark);
            let extreme = if is_dark { white } else { black };
            for mode in [
                WindowBackdropMode::Mica,
                WindowBackdropMode::MicaAlt,
                WindowBackdropMode::Acrylic,
            ] {
                let panel_rgb = blend(panel_bg_with_backdrop(t.canvas, mode), extreme);
                let panel_text = contrast(t.text, panel_rgb);
                let panel_muted = contrast(t.muted, panel_rgb);
                assert!(
                    panel_text >= 4.5,
                    "is_dark={is_dark} {mode:?} panel text: {panel_text:.2}"
                );
                assert!(
                    panel_muted >= 4.5,
                    "is_dark={is_dark} {mode:?} panel muted: {panel_muted:.2}"
                );
                let side_rgb = blend(sidebar_bg_with_backdrop(t.sidebar, mode), extreme);
                let side_text = contrast(t.text, side_rgb);
                let side_muted = contrast(t.muted, side_rgb);
                assert!(
                    side_text >= 4.5,
                    "is_dark={is_dark} {mode:?} sidebar text: {side_text:.2}"
                );
                assert!(
                    side_muted >= 4.5,
                    "is_dark={is_dark} {mode:?} sidebar muted: {side_muted:.2}"
                );
            }
        }
    }
}
