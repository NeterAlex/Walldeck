mod chips;
mod popover;
mod state;
mod suggestions;

use gpui_kit::{AnyElement, FontWeight, IntoElement as _, ParentElement as _, Styled as _, div};

use crate::theme::FluentTokens;
use crate::views::primitives::{FONT_CAPTION_PX, rem_px};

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
