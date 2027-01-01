use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::{
    AnyElement, InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, relative,
};

use crate::theme::FluentTokens;
use crate::views::main_window::ui_tooltip_text;
use crate::views::primitives::{
    FONT_BODY_SM_PX, FONT_CAPTION_PX, RADIUS_LG_PX, RADIUS_MD_PX, SegmentButtonProps, rem_px,
    segmented_button, segmented_container,
};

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
        .size(rem_px(28.0))
        .rounded(rem_px(RADIUS_MD_PX))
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
                        .gap(rem_px(2.0))
                        .child(
                            div()
                                .text_size(rem_px(FONT_BODY_SM_PX))
                                .text_color(tokens.text)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(rem_px(FONT_CAPTION_PX))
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
        .gap(rem_px(2.0))
        .child(
            div()
                .text_size(rem_px(FONT_BODY_SM_PX))
                .text_color(tokens.text)
                .child(title),
        );
    if !subtitle.is_empty() {
        text_col = text_col.child(
            div()
                .text_size(rem_px(FONT_CAPTION_PX))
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
        .gap(rem_px(2.0))
        .child(
            div()
                .text_size(rem_px(FONT_BODY_SM_PX))
                .text_color(tokens.text)
                .child(title),
        );
    if !subtitle.is_empty() {
        text_col = text_col.child(
            div()
                .text_size(rem_px(FONT_CAPTION_PX))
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
        .child(div().pl(rem_px(40.0)).w_full().child(body))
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
        .rounded(rem_px(RADIUS_LG_PX))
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
                .text_size(rem_px(FONT_CAPTION_PX))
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
        .gap(rem_px(6.0))
        .child(heading)
        .child(card)
        .into_any_element()
}

pub(super) type SegmentClickHandler =
    Box<dyn Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static>;

pub(super) struct SegmentOption {
    pub(super) id: SharedString,
    pub(super) label: &'static str,
    pub(super) active: bool,
    pub(super) on_click: SegmentClickHandler,
}

pub(super) fn render_segmented_group(
    options: Vec<SegmentOption>,
    tokens: FluentTokens,
) -> AnyElement {
    let total = options.len();
    let mut track = segmented_container(tokens);
    for (idx, opt) in options.into_iter().enumerate() {
        let on_click = opt.on_click;
        track = track.child(segmented_button(
            SegmentButtonProps {
                id: opt.id.into(),
                label: opt.label,
                active: opt.active,
                idx,
                total,
                height_px: 26.0,
                px_pad: 11.0,
            },
            tokens,
            move |ev, win, cx| on_click(ev, win, cx),
        ));
    }
    track.into_any_element()
}
