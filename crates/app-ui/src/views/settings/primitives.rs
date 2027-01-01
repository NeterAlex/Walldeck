use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, InteractiveElement as _, IntoElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, relative, transparent_black,
};

use crate::theme::FluentTokens;
use crate::views::main_window::ui_tooltip_text;
use crate::views::primitives::focus_ring_visible;

use super::SettingsCategory;

pub(super) struct SettingSection {
    pub(super) category: SettingsCategory,
    pub(super) title: &'static str,
    pub(super) header_action: Option<AnyElement>,
    pub(super) rows: Vec<AnyElement>,
}

pub(super) struct SettingsQuery {
    terms: Vec<String>,
}

impl SettingsQuery {
    pub(super) fn new(raw: &str) -> Self {
        let terms = raw
            .split_whitespace()
            .map(str::to_lowercase)
            .collect::<Vec<_>>();
        Self { terms }
    }

    pub(super) fn is_searching(&self) -> bool {
        !self.terms.is_empty()
    }

    pub(super) fn matches(&self, haystack: &str) -> bool {
        if self.terms.is_empty() {
            return true;
        }
        let lower = haystack.to_lowercase();
        self.terms.iter().all(|term| lower.contains(term))
    }
}

pub(super) fn push_section_if_non_empty(
    sections: &mut Vec<SettingSection>,
    category: SettingsCategory,
    title: &'static str,
    header_action: Option<AnyElement>,
    rows: Vec<AnyElement>,
) {
    if !rows.is_empty() {
        sections.push(SettingSection {
            category,
            title,
            header_action,
            rows,
        });
    }
}

fn icon_badge(icon_path: &'static str, tokens: FluentTokens) -> AnyElement {
    div()
        .size(crate::views::primitives::rem_px(28.0))
        .rounded(crate::views::primitives::rem_px(8.0))
        .bg(tokens.segment_track)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .child(
            Icon::default()
                .path(icon_path)
                .xsmall()
                .text_color(tokens.muted),
        )
        .into_any_element()
}

pub(super) fn render_row_with_tooltip(
    id: impl Into<SharedString>,
    icon_path: &'static str,
    title: &'static str,
    subtitle: impl Into<SharedString>,
    control: AnyElement,
    tokens: FluentTokens,
) -> AnyElement {
    let subtitle = subtitle.into();
    let tip = subtitle.clone();
    div()
        .w_full()
        .px_4()
        .py_3()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .id(id.into())
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .flex_1()
                .min_w_0()
                .tooltip(ui_tooltip_text(tip))
                .child(icon_badge(icon_path, tokens))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(crate::views::primitives::rem_px(2.0))
                        .child(
                            div()
                                .text_size(crate::views::primitives::rem_px(13.0))
                                .text_color(tokens.text)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(crate::views::primitives::rem_px(11.5))
                                .text_color(tokens.muted)
                                .truncate()
                                .child(subtitle),
                        ),
                ),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

pub(super) fn render_row(
    icon_path: &'static str,
    title: &'static str,
    subtitle: impl Into<SharedString>,
    control: AnyElement,
    tokens: FluentTokens,
) -> AnyElement {
    let subtitle = subtitle.into();
    let mut text_col = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(crate::views::primitives::rem_px(2.0))
        .child(
            div()
                .text_size(crate::views::primitives::rem_px(13.0))
                .text_color(tokens.text)
                .child(title),
        );
    if !subtitle.is_empty() {
        text_col = text_col.child(
            div()
                .text_size(crate::views::primitives::rem_px(11.5))
                .line_height(relative(1.45))
                .text_color(tokens.muted)
                .child(subtitle),
        );
    }

    div()
        .w_full()
        .px_4()
        .py_3()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .flex_1()
                .min_w_0()
                .child(icon_badge(icon_path, tokens))
                .child(text_col),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

pub(super) fn render_stacked_row(
    icon_path: &'static str,
    title: &'static str,
    subtitle: impl Into<SharedString>,
    trailing: Option<AnyElement>,
    body: AnyElement,
    tokens: FluentTokens,
) -> AnyElement {
    let subtitle = subtitle.into();
    let mut text_col = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(crate::views::primitives::rem_px(2.0))
        .child(
            div()
                .text_size(crate::views::primitives::rem_px(13.0))
                .text_color(tokens.text)
                .child(title),
        );
    if !subtitle.is_empty() {
        text_col = text_col.child(
            div()
                .text_size(crate::views::primitives::rem_px(11.5))
                .line_height(relative(1.45))
                .text_color(tokens.muted)
                .child(subtitle),
        );
    }

    let mut header = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .flex_1()
                .min_w_0()
                .child(icon_badge(icon_path, tokens))
                .child(text_col),
        );
    if let Some(trailing) = trailing {
        header = header.child(div().flex_none().child(trailing));
    }

    div()
        .w_full()
        .px_4()
        .py_3()
        .flex()
        .flex_col()
        .gap_2()
        .child(header)
        .child(
            div()
                .pl(crate::views::primitives::rem_px(40.0))
                .w_full()
                .child(body),
        )
        .into_any_element()
}

pub(super) fn render_section_card_with_action(
    title: SharedString,
    header_action: Option<AnyElement>,
    rows: Vec<AnyElement>,
    tokens: FluentTokens,
) -> AnyElement {
    let mut card = div()
        .w_full()
        .rounded(crate::views::primitives::rem_px(12.0))
        .bg(tokens.surface)
        .border_1()
        .border_color(tokens.border)
        .overflow_hidden()
        .flex()
        .flex_col();

    for (idx, row) in rows.into_iter().enumerate() {
        let mut wrapper = div().w_full();
        if idx > 0 {
            wrapper = wrapper.border_t_1().border_color(tokens.border);
        }
        card = card.child(wrapper.child(row));
    }

    let mut heading = div()
        .w_full()
        .px_1()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(crate::views::primitives::rem_px(12.0))
                .text_color(tokens.muted)
                .child(title),
        );
    if let Some(action) = header_action {
        heading = heading.child(action);
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(crate::views::primitives::rem_px(6.0))
        .child(heading)
        .child(card)
        .into_any_element()
}

pub(super) fn render_segmented_item(
    id: SharedString,
    label: &'static str,
    active: bool,
    tokens: FluentTokens,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    focus_ring_visible(
        BaseButton::new(id)
            .role(Role::Tab)
            .accessibility_label(label)
            .selected(active)
            .h(crate::views::primitives::rem_px(26.0))
            .px(crate::views::primitives::rem_px(11.0))
            .rounded(crate::views::primitives::rem_px(7.0))
            .bg(if active {
                tokens.segment_active
            } else {
                transparent_black()
            })
            .border_1()
            .border_color(if active {
                tokens.border
            } else {
                transparent_black()
            })
            .when(!active, |d| d.hover(|style| style.bg(tokens.hover)))
            .text_size(crate::views::primitives::rem_px(12.0))
            .text_color(if active { tokens.text } else { tokens.muted })
            .on_click(on_click)
            .child(label),
        tokens.ring,
    )
    .into_any_element()
}

pub(super) fn render_segmented_track(items: Vec<AnyElement>, tokens: FluentTokens) -> AnyElement {
    let mut track = div()
        .p(crate::views::primitives::rem_px(3.0))
        .rounded(crate::views::primitives::rem_px(9.0))
        .bg(tokens.segment_track)
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(crate::views::primitives::rem_px(2.0));
    for item in items {
        track = track.child(item);
    }
    track.into_any_element()
}
