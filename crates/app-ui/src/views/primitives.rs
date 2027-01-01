use std::time::Duration;

use gpui_kit::base::Button as BaseButton;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyView, App, ClickEvent, Div, ElementId, Hsla, InteractiveElement as _,
    MouseButton, ParentElement as _, Rems, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, px, rems, transparent_black,
};

use crate::theme::{FluentTokens, overlay_palette};

/// Fixed width of the expanded main navigation sidebar in logical pixels at 16px root rem.
pub(crate) const SIDEBAR_WIDTH_PX: f32 = 184.0;

pub(crate) const MOTION_HOVER: Duration = Duration::from_millis(140);
pub(crate) const MOTION_MEDIA_FADE: Duration = Duration::from_millis(180);
pub(crate) const MOTION_POPOVER_ENTER: Duration = Duration::from_millis(150);
pub(crate) const MOTION_OVERLAY_ENTER: Duration = Duration::from_millis(180);
pub(crate) const MOTION_BANNER_ENTER: Duration = Duration::from_millis(160);
pub(crate) const MOTION_TOAST_ENTER: Duration = Duration::from_millis(180);
pub(crate) const MOTION_TOAST_EXIT: Duration = Duration::from_millis(160);
pub(crate) const TOAST_AUTOHIDE_DELAY: Duration = Duration::from_secs(4);
pub(crate) const TOAST_UNDO_AUTOHIDE_DELAY: Duration = Duration::from_secs(6);

/// Converts a design pixel value (authored against a 16px root rem) into relative `Rems`.
pub(crate) const fn rem_px(px_val: f32) -> Rems {
    rems(px_val / 16.0)
}

/// Returns the current `window.rem_size()` scale factor relative to the 16px baseline.
pub(crate) fn rem_scale(window: &Window) -> f32 {
    (f32::from(window.rem_size()) / 16.0).max(0.5)
}

/// Maps a provider identifier to its human-readable display label.
pub(crate) fn provider_label(provider_id: &str) -> &str {
    provider_label_or(provider_id, provider_id)
}

/// Maps a provider identifier to its display label, using `fallback` for unknown identifiers.
pub(crate) fn provider_label_or<'a>(provider_id: &'a str, fallback: &'a str) -> &'a str {
    match provider_id {
        "bing" | "bing-archive" => "Bing",
        "wallhaven" => "Wallhaven",
        "pexels" => "Pexels",
        "unsplash" => "Unsplash",
        "konachan" => "Konachan",
        "local" => "本地图库",
        _ => fallback,
    }
}

/// Applies a zero-layout-shift keyboard focus ring (caller must already reserve `border_1()`).
pub(crate) fn focus_ring_visible<E: InteractiveElement>(el: E, ring: Hsla) -> E {
    el.focus_visible(move |style| style.border_color(ring))
}

/// Shared keyboard-shortcut hint chip so Topbar (`Ctrl K`) and Settings (`Ctrl F`) stay uniform.
pub(crate) fn shortcut_hint_badge(label: &'static str, tokens: FluentTokens) -> Div {
    div()
        .px(rem_px(5.0))
        .py(px(1.0))
        .rounded(rem_px(4.0))
        .bg(tokens.surface)
        .border_1()
        .border_color(tokens.border)
        .text_size(rem_px(10.5))
        .text_color(tokens.muted)
        .child(label)
}

/// Shared floating card shell for popovers (filter panel, search suggestions, archive picker).
pub(crate) fn popover_card(tokens: FluentTokens) -> Div {
    div()
        .rounded(rem_px(12.0))
        .bg(tokens.surface)
        .border_1()
        .border_color(tokens.border)
        .shadow_md()
}

pub(crate) type TooltipBuilder = Box<dyn Fn(&mut Window, &mut App) -> AnyView + 'static>;

pub(crate) struct OverlayButtonProps {
    pub(crate) id: ElementId,
    pub(crate) aria_label: SharedString,
    pub(crate) size_px: f32,
    pub(crate) radius_px: f32,
    pub(crate) disabled: bool,
    pub(crate) danger: bool,
    pub(crate) tooltip: Option<TooltipBuilder>,
    pub(crate) stop_mouse_down: bool,
}

/// Shared circular/square dark-scrim icon button backed by `gpui_kit::base::Button`.
pub(crate) fn overlay_icon_button(
    props: OverlayButtonProps,
    icon: AnyElement,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> BaseButton {
    let overlay = overlay_palette();
    let hover_bg = if props.danger {
        overlay.action_danger_hover
    } else {
        overlay.action_hover
    };
    let radius: gpui_kit::AbsoluteLength = if props.radius_px >= 999.0 {
        px(props.radius_px).into()
    } else {
        rem_px(props.radius_px).into()
    };
    focus_ring_visible(
        BaseButton::new(props.id)
            .accessibility_label(props.aria_label)
            .disabled(props.disabled)
            .size(rem_px(props.size_px))
            .rounded(radius)
            .bg(overlay.action_bg)
            .border_1()
            .border_color(transparent_black())
            .when(!props.disabled, |b| b.hover(move |s| s.bg(hover_bg)))
            .when(props.disabled, |b| b.opacity(0.55))
            .when_some(props.tooltip, |b, tip| b.tooltip(tip))
            .when(props.stop_mouse_down, |b| {
                b.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            })
            .on_click(on_click)
            .child(icon),
        overlay.text_bright,
    )
}

/// Shared dark-scrim pill action button (icon + label) backed by `gpui_kit::base::Button`.
pub(crate) fn overlay_pill_button(
    id: impl Into<ElementId>,
    aria_label: impl Into<SharedString>,
    disabled: bool,
    danger: bool,
    primary: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> BaseButton {
    let overlay = overlay_palette();
    let (bg, hover_bg, fg) = if primary {
        (
            overlay.preview_primary_bg,
            overlay.preview_primary_hover,
            overlay.preview_primary_fg,
        )
    } else {
        (
            overlay.action_bg_alt,
            if danger {
                overlay.action_danger_hover
            } else {
                overlay.action_hover_alt
            },
            overlay.text_bright,
        )
    };
    focus_ring_visible(
        BaseButton::new(id)
            .accessibility_label(aria_label)
            .disabled(disabled)
            .h(rem_px(30.0))
            .px_3()
            .rounded(rem_px(6.0))
            .bg(bg)
            .border_1()
            .border_color(transparent_black())
            .text_size(rem_px(12.0))
            .text_color(fg)
            .flex()
            .flex_row()
            .items_center()
            .gap(rem_px(6.0))
            .when(!disabled, |b| b.hover(move |s| s.bg(hover_bg)))
            .when(disabled, |b| b.opacity(0.55))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(on_click),
        overlay.text_bright,
    )
}
