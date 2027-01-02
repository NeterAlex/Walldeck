mod chips;
mod popover;
mod state;
mod suggestions;

use gpui_kit::base::Button as BaseButton;
use gpui_kit::{
    AnyElement, App, ClickEvent, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Styled as _, Window, div, px, transparent_black,
};

use crate::theme::FluentTokens;
use crate::views::primitives::{FONT_CAPTION_PX, focus_ring_visible, rem_px};

pub(crate) use self::chips::render_active_filter_chips;
pub(crate) use self::popover::render_filter_popover;
pub use self::state::CollectionSourceFilter;
pub(crate) use self::state::{FilterChipKind, TabFilterState};
pub(crate) use self::suggestions::render_search_suggestions;

pub(super) fn section_label(text: &'static str, tokens: FluentTokens) -> AnyElement {
    div()
        .text_size(rem_px(FONT_CAPTION_PX))
        .font_weight(FontWeight::MEDIUM)
        .text_color(tokens.muted)
        .child(text)
        .into_any_element()
}

pub(super) fn ghost_caption_button(
    id: &'static str,
    label: &'static str,
    aria_label: &'static str,
    radius_px: f32,
    tokens: FluentTokens,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> BaseButton {
    let radius: gpui_kit::AbsoluteLength = if radius_px >= crate::views::primitives::RADIUS_FULL_PX
    {
        px(radius_px).into()
    } else {
        rem_px(radius_px).into()
    };
    focus_ring_visible(
        BaseButton::new(id)
            .accessibility_label(aria_label)
            .rounded(radius)
            .border_1()
            .border_color(transparent_black())
            .hover(|style| style.bg(tokens.hover))
            .text_size(rem_px(FONT_CAPTION_PX))
            .text_color(tokens.muted)
            .on_click(on_click)
            .child(label),
        tokens.ring,
    )
}
