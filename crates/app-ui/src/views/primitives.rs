use gpui_kit::base::Button as BaseButton;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyView, App, ClickEvent, Div, ElementId, InteractiveElement as _,
    IntoElement as _, MouseButton, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use crate::theme::{FluentTokens, overlay_palette};

/// Fixed width of the expanded main navigation sidebar in logical pixels.
pub(crate) const SIDEBAR_WIDTH_PX: f32 = 184.0;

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

/// Shared floating card shell for popovers (filter panel, search suggestions, archive picker).
pub(crate) fn popover_card(tokens: FluentTokens) -> Div {
    div()
        .rounded(px(12.0))
        .bg(tokens.surface)
        .border_1()
        .border_color(tokens.border)
        .shadow_md()
}

pub(crate) struct OverlayButtonProps {
    pub(crate) id: ElementId,
    pub(crate) aria_label: SharedString,
    pub(crate) size_px: f32,
    pub(crate) radius_px: f32,
    pub(crate) disabled: bool,
    pub(crate) danger: bool,
    pub(crate) tooltip: Option<Box<dyn Fn(&mut Window, &mut App) -> AnyView + 'static>>,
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
    BaseButton::new(props.id)
        .accessibility_label(props.aria_label)
        .disabled(props.disabled)
        .size(px(props.size_px))
        .rounded(px(props.radius_px))
        .bg(overlay.action_bg)
        .when(!props.disabled, |b| b.hover(move |s| s.bg(hover_bg)))
        .when(props.disabled, |b| b.opacity(0.55))
        .when_some(props.tooltip, |b, tip| b.tooltip(tip))
        .when(props.stop_mouse_down, |b| {
            b.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        })
        .on_click(on_click)
        .child(icon)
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
    BaseButton::new(id)
        .accessibility_label(aria_label)
        .disabled(disabled)
        .h(px(30.0))
        .px_3()
        .rounded(px(6.0))
        .bg(bg)
        .text_size(px(12.0))
        .text_color(fg)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .when(!disabled, |b| b.hover(move |s| s.bg(hover_bg)))
        .when(disabled, |b| b.opacity(0.55))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(on_click)
}
