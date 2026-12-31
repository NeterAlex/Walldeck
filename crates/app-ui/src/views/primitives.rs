use gpui_kit::Div;
use gpui_kit::Styled as _;
use gpui_kit::div;
use gpui_kit::px;

use crate::theme::FluentTokens;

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
