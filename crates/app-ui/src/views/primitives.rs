use std::time::Duration;

use gpui_kit::base::Button as BaseButton;
use gpui_kit::base::Link as BaseLink;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyView, App, ClickEvent, Div, ElementId, FontWeight, Hsla, InteractiveElement,
    MouseButton, ParentElement as _, Rems, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, px, rems, transparent_black,
};

use crate::theme::{FluentTokens, overlay_palette};

/// Fixed width of the expanded main navigation sidebar in logical pixels at 16px root rem.
pub(crate) const SIDEBAR_WIDTH_PX: f32 = 184.0;
/// Fixed height of the top bar / titlebar drag strip at 16px root rem.
pub(crate) const TOPBAR_HEIGHT_PX: f32 = 48.0;

// 5-step typography scale (all scaled via `rem_px`).
pub(crate) const FONT_CAPTION_PX: f32 = 12.0;
pub(crate) const FONT_BODY_SM_PX: f32 = 13.0;
pub(crate) const FONT_BODY_PX: f32 = 14.0;
pub(crate) const FONT_TITLE_PX: f32 = 16.0;
pub(crate) const FONT_PAGE_TITLE_PX: f32 = 18.0;

// 4-step corner radius scale (concentric nesting: inner ≈ max(0, outer - gap)).
pub(crate) const RADIUS_SM_PX: f32 = 6.0;
pub(crate) const RADIUS_MD_PX: f32 = 8.0;
pub(crate) const RADIUS_LG_PX: f32 = 12.0;
pub(crate) const RADIUS_FULL_PX: f32 = 999.0;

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

/// Returns the preferred external attribution URL (page URL when non-empty, else author URL).
pub(crate) fn wallpaper_source_url<'a>(
    page_url: &'a str,
    author_url: Option<&'a str>,
) -> Option<&'a str> {
    if !page_url.is_empty() {
        Some(page_url)
    } else {
        author_url
    }
}

/// Applies a zero-layout-shift keyboard focus ring (caller must already reserve `border_1()`).
pub(crate) fn focus_ring_visible<E: InteractiveElement>(el: E, ring: Hsla) -> E {
    el.focus_visible(move |style| style.border_color(ring))
}

/// Renders an external link with `Role::Link`, pointing-hand cursor, and app-owned URL dispatch.
pub(crate) fn external_link_button(
    id: impl Into<ElementId>,
    aria_label: impl Into<SharedString>,
    href: impl Into<SharedString>,
    ring: Hsla,
    on_open: impl Fn(&str, &ClickEvent, &mut Window, &mut App) + 'static,
) -> BaseLink {
    focus_ring_visible(
        BaseLink::new(id)
            .href(href)
            .accessibility_label(aria_label)
            .cursor_pointer()
            .border_1()
            .border_color(transparent_black())
            .open_with(on_open),
        ring,
    )
}

/// Shared monochrome numeric container aligned via the theme's monospace font family.
pub(crate) fn numeric_text(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .font_family(cx.theme().mono_font_family.clone())
        .child(text.into())
}

/// Shared keyboard-shortcut hint chip so Topbar (`Ctrl K`) and Settings (`Ctrl F`) stay uniform.
pub(crate) fn shortcut_hint_badge(label: &'static str, tokens: FluentTokens) -> Div {
    div()
        .px(rem_px(6.0))
        .py(px(1.0))
        .rounded(rem_px(RADIUS_SM_PX))
        .bg(tokens.surface)
        .border_1()
        .border_color(tokens.border)
        .text_size(rem_px(FONT_CAPTION_PX))
        .text_color(tokens.muted)
        .child(label)
}

/// Shared floating card shell for popovers (filter panel, search suggestions, archive picker).
pub(crate) fn popover_card(tokens: FluentTokens) -> Div {
    div()
        .rounded(rem_px(RADIUS_LG_PX))
        .bg(tokens.surface)
        .border_1()
        .border_color(tokens.control_border)
        .shadow_md()
}

/// Shared unified segmented-control container (single outer silhouette, equal dividers).
pub(crate) fn segmented_container(tokens: FluentTokens) -> Div {
    div()
        .p(rem_px(2.0))
        .rounded(rem_px(RADIUS_MD_PX))
        .bg(tokens.segment_track)
        .border_1()
        .border_color(tokens.border)
        .flex()
        .flex_row()
        .items_center()
}

pub(crate) struct SegmentButtonProps {
    pub(crate) id: ElementId,
    pub(crate) label: &'static str,
    pub(crate) active: bool,
    pub(crate) idx: usize,
    pub(crate) total: usize,
    pub(crate) height_px: f32,
    pub(crate) px_pad: f32,
}

/// Shared segment button inside `segmented_container`: end items match inner corner radius,
/// middle items stay square with a single hairline divider between adjacent options.
pub(crate) fn segmented_button(
    props: SegmentButtonProps,
    tokens: FluentTokens,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let is_first = props.idx == 0;
    let is_last = props.idx + 1 == props.total;
    let inner_r = rem_px(RADIUS_SM_PX);
    let btn = focus_ring_visible(
        BaseButton::new(props.id)
            .role(Role::Tab)
            .accessibility_label(props.label)
            .selected(props.active)
            .h(rem_px(props.height_px))
            .px(rem_px(props.px_pad))
            .when(is_first, |b| b.rounded_l(inner_r))
            .when(is_last, |b| b.rounded_r(inner_r))
            .bg(if props.active {
                tokens.segment_active
            } else {
                transparent_black()
            })
            .border_1()
            .border_color(if props.active {
                tokens.control_border
            } else {
                transparent_black()
            })
            .when(!props.active, |b| b.hover(|style| style.bg(tokens.hover)))
            .text_size(rem_px(FONT_CAPTION_PX))
            .font_weight(if props.active {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .text_color(if props.active {
                tokens.text
            } else {
                tokens.muted
            })
            .on_click(on_click)
            .child(props.label),
        tokens.ring,
    );
    let mut slot = div().flex().flex_row().items_center();
    if props.idx > 0 {
        slot = slot.child(
            div()
                .w(px(1.0))
                .h(rem_px(props.height_px - 10.0))
                .bg(tokens.border),
        );
    }
    slot.child(btn)
}

pub(crate) struct SegmentedControlStyle {
    pub(crate) id_prefix: &'static str,
    pub(crate) height_px: f32,
    pub(crate) px_pad: f32,
}

/// Shared segmented-control group with zero heap allocations for options or handlers.
pub(crate) fn render_segmented_control<V: 'static, T: Copy + std::fmt::Debug + 'static>(
    items: impl IntoIterator<Item = (T, &'static str), IntoIter: ExactSizeIterator>,
    is_active: impl Fn(T) -> bool,
    style: SegmentedControlStyle,
    tokens: FluentTokens,
    cx: &mut gpui_kit::Context<V>,
    on_select: impl Fn(&mut V, T, &mut Window, &mut gpui_kit::Context<V>) + Copy + 'static,
) -> Div {
    let iter = items.into_iter();
    let total = iter.len();
    let mut track = segmented_container(tokens);
    for (idx, (value, label)) in iter.enumerate() {
        let active = is_active(value);
        track = track.child(segmented_button(
            SegmentButtonProps {
                id: SharedString::from(format!("{}-{value:?}", style.id_prefix)).into(),
                label,
                active,
                idx,
                total,
                height_px: style.height_px,
                px_pad: style.px_pad,
            },
            tokens,
            cx.listener(move |this, _, window, cx| {
                on_select(this, value, window, cx);
            }),
        ));
    }
    track
}

pub(crate) struct NavTabButtonProps {
    pub(crate) id: &'static str,
    pub(crate) label: &'static str,
    pub(crate) aria_label: SharedString,
    pub(crate) icon_path: &'static str,
    pub(crate) active: bool,
    pub(crate) active_medium: bool,
    pub(crate) badge_count: Option<usize>,
}

/// Shared sidebar/settings navigation tab button with consistent active pill and focus ring.
pub(crate) fn nav_tab_button(
    props: NavTabButtonProps,
    tokens: FluentTokens,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> BaseButton {
    use gpui_kit::component::{Icon, Sizable as _};

    let active = props.active;
    let icon_color = if active { tokens.text } else { tokens.muted };
    let mut row = focus_ring_visible(
        BaseButton::new(props.id)
            .role(Role::Tab)
            .accessibility_label(props.aria_label)
            .selected(active)
            .w_full()
            .h(rem_px(34.0))
            .px(rem_px(10.0))
            .rounded(rem_px(RADIUS_MD_PX))
            .bg(if active {
                tokens.segment_active
            } else {
                transparent_black()
            })
            .border_1()
            .border_color(if active {
                tokens.control_border
            } else {
                transparent_black()
            })
            .when(!active, |b| b.hover(|style| style.bg(tokens.hover)))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(rem_px(8.0))
            .on_click(on_click)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(rem_px(9.0))
                    .min_w_0()
                    .child(
                        Icon::default()
                            .path(props.icon_path)
                            .small()
                            .text_color(icon_color),
                    )
                    .child(
                        div()
                            .text_size(rem_px(FONT_BODY_SM_PX))
                            .when(props.active_medium, |d| {
                                d.font_weight(if active {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                            })
                            .text_color(icon_color)
                            .truncate()
                            .child(props.label),
                    ),
            ),
        tokens.ring,
    );
    if let Some(count) = props.badge_count {
        row = row.child(
            numeric_text(count.to_string(), cx)
                .text_size(rem_px(FONT_CAPTION_PX))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tokens.muted),
        );
    }
    row
}

pub(crate) type TooltipBuilder = Box<dyn Fn(&mut Window, &mut App) -> AnyView + 'static>;

pub(crate) struct OverlayButtonProps {
    pub(crate) id: ElementId,
    pub(crate) aria_label: SharedString,
    pub(crate) size_px: f32,
    pub(crate) radius_px: f32,
    pub(crate) tooltip: Option<TooltipBuilder>,
}

/// Shared dark-scrim icon button backed by `gpui_kit::base::Button`.
pub(crate) fn overlay_icon_button(
    props: OverlayButtonProps,
    icon: AnyElement,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> BaseButton {
    let overlay = overlay_palette();
    let radius: gpui_kit::AbsoluteLength = if props.radius_px >= RADIUS_FULL_PX {
        px(props.radius_px).into()
    } else {
        rem_px(props.radius_px).into()
    };
    focus_ring_visible(
        BaseButton::new(props.id)
            .accessibility_label(props.aria_label)
            .size(rem_px(props.size_px))
            .rounded(radius)
            .bg(overlay.action_bg)
            .border_1()
            .border_color(transparent_black())
            .hover(move |s| s.bg(overlay.action_hover))
            .when_some(props.tooltip, |b, tip| b.tooltip(tip))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
            .rounded(rem_px(RADIUS_SM_PX))
            .bg(bg)
            .border_1()
            .border_color(transparent_black())
            .text_size(rem_px(FONT_CAPTION_PX))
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
