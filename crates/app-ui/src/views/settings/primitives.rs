use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::slider::{Slider, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _};
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    relative,
};

use crate::theme::FluentTokens;
use crate::views::main_window::{MainWindow, ui_tooltip_text};
use crate::views::primitives::{
    FONT_BODY_SM_PX, FONT_CAPTION_PX, RADIUS_LG_PX, RADIUS_MD_PX, numeric_text, rem_px,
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

fn row_header(
    icon_path: &'static str,
    title: &'static str,
    subtitle: SharedString,
    truncate_subtitle: bool,
    tokens: FluentTokens,
) -> gpui_kit::Div {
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
        let mut sub_el = div()
            .text_size(rem_px(FONT_CAPTION_PX))
            .text_color(tokens.muted);
        if truncate_subtitle {
            sub_el = sub_el.truncate();
        } else {
            sub_el = sub_el.line_height(relative(1.45));
        }
        text_col = text_col.child(sub_el.child(subtitle));
    }
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .flex_1()
        .min_w_0()
        .child(icon_badge(icon_path, tokens))
        .child(text_col)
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
            row_header(icon_path, title, subtitle, true, tokens)
                .id(id.into())
                .tooltip(ui_tooltip_text(tip)),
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
    div()
        .w_full()
        .px_4()
        .py_3()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .child(row_header(icon_path, title, subtitle.into(), false, tokens))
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
    let mut header = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .child(row_header(icon_path, title, subtitle.into(), false, tokens));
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

pub(super) struct SwitchRowProps {
    pub(super) id: &'static str,
    pub(super) icon_path: &'static str,
    pub(super) title: &'static str,
    pub(super) subtitle: &'static str,
    pub(super) checked: bool,
}

pub(super) fn render_switch_row(
    props: SwitchRowProps,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
    on_toggle: fn(&mut MainWindow, bool, &mut Context<MainWindow>),
) -> AnyElement {
    render_row(
        props.icon_path,
        props.title,
        props.subtitle,
        Switch::new(props.id)
            .accessibility_label(props.title)
            .checked(props.checked)
            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                on_toggle(this, *checked, cx);
            }))
            .into_any_element(),
        tokens,
    )
}

pub(super) fn render_slider_row(
    icon_path: &'static str,
    title: &'static str,
    subtitle: &'static str,
    value_mb: u64,
    slider: &Entity<SliderState>,
    tokens: FluentTokens,
    cx: &App,
) -> AnyElement {
    render_stacked_row(
        icon_path,
        title,
        subtitle,
        Some(
            numeric_text(format!("{value_mb} MB"), cx)
                .text_size(rem_px(FONT_CAPTION_PX))
                .text_color(tokens.muted)
                .into_any_element(),
        ),
        Slider::new(slider)
            .horizontal()
            .accessibility_label(title)
            .into_any_element(),
        tokens,
    )
}

pub(super) fn render_open_dir_row(
    row_id: &'static str,
    btn_id: &'static str,
    icon_path: &'static str,
    title: &'static str,
    path_text: String,
    tokens: FluentTokens,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    render_row_with_tooltip(
        row_id,
        icon_path,
        title,
        path_text,
        Button::new(btn_id)
            .outline()
            .small()
            .label("打开目录")
            .on_click(on_click)
            .into_any_element(),
        tokens,
    )
}

pub(super) struct ApiKeyRowProps<'a> {
    pub(super) title: &'static str,
    pub(super) subtitle: &'static str,
    pub(super) save_btn_id: &'static str,
    pub(super) input: &'a Entity<InputState>,
    pub(super) saved_value: &'a str,
    pub(super) aria_label: &'static str,
}

pub(super) fn render_api_key_row(
    props: ApiKeyRowProps<'_>,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
    on_save: fn(&mut MainWindow, &mut Context<MainWindow>),
) -> AnyElement {
    let dirty = props.input.read(cx).value().trim() != props.saved_value.trim();
    render_stacked_row(
        "icons/eye-off.svg",
        props.title,
        props.subtitle,
        Some(
            Button::new(props.save_btn_id)
                .primary()
                .small()
                .label("保存")
                .disabled(!dirty)
                .on_click(cx.listener(move |this, _, _, cx| {
                    on_save(this, cx);
                }))
                .into_any_element(),
        ),
        Input::new(props.input)
            .small()
            .mask_toggle()
            .aria_label(props.aria_label)
            .into_any_element(),
        tokens,
    )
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
