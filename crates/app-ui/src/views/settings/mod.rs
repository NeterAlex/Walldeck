mod primitives;
mod sections_appearance;
mod sections_rotation;
mod sections_sources;
mod sections_system;

use app_domain::AppConfig;
use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    div, transparent_black,
};

use crate::theme::FluentTokens;
use crate::views::main_window::{MainWindow, ui_tooltip};
use crate::views::primitives::{
    FONT_BODY_SM_PX, FONT_CAPTION_PX, FONT_PAGE_TITLE_PX, RADIUS_LG_PX, RADIUS_MD_PX, RADIUS_SM_PX,
    focus_ring_visible, rem_px, rem_scale, shortcut_hint_badge,
};

use self::primitives::{SettingsQuery, render_section_card_with_action};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsCategory {
    #[default]
    Appearance,
    Rotation,
    Sources,
    Local,
    Network,
    Storage,
    System,
    About,
}

impl SettingsCategory {
    pub const ALL: &'static [Self] = &[
        Self::Appearance,
        Self::Rotation,
        Self::Sources,
        Self::Local,
        Self::Network,
        Self::Storage,
        Self::System,
        Self::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Appearance => "外观",
            Self::Rotation => "轮换",
            Self::Sources => "图源",
            Self::Local => "本地",
            Self::Network => "网络",
            Self::Storage => "存储",
            Self::System => "系统",
            Self::About => "关于",
        }
    }

    pub fn id_str(self) -> &'static str {
        match self {
            Self::Appearance => "settings-nav-appearance",
            Self::Rotation => "settings-nav-rotation",
            Self::Sources => "settings-nav-sources",
            Self::Local => "settings-nav-local",
            Self::Network => "settings-nav-network",
            Self::Storage => "settings-nav-storage",
            Self::System => "settings-nav-system",
            Self::About => "settings-nav-about",
        }
    }

    pub fn icon_path(self) -> &'static str {
        match self {
            Self::Appearance => "icons/palette.svg",
            Self::Rotation => "icons/clock.svg",
            Self::Sources => "icons/images.svg",
            Self::Local => "icons/folder.svg",
            Self::Network => "icons/globe.svg",
            Self::Storage => "icons/hard-drive.svg",
            Self::System => "icons/settings.svg",
            Self::About => "icons/info.svg",
        }
    }
}

pub(crate) fn render_settings(
    view: &MainWindow,
    cfg: &AppConfig,
    window: &Window,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> AnyElement {
    let active_category = view.settings_category;
    let search_query = view.settings_search_input.read(cx).value().to_string();
    let query = SettingsQuery::new(&search_query);
    let is_searching = query.is_searching();

    let mut sections = Vec::new();
    if is_searching || active_category == SettingsCategory::Appearance {
        sections_appearance::append(view, cfg, tokens, &query, cx, &mut sections);
    }
    if is_searching || active_category == SettingsCategory::Rotation {
        sections_rotation::append(view, cfg, tokens, &query, cx, &mut sections);
    }
    if is_searching || active_category == SettingsCategory::Sources {
        sections_sources::append_sources(view, cfg, tokens, &query, cx, &mut sections);
    }
    if is_searching || active_category == SettingsCategory::Local {
        sections_sources::append_local(view, cfg, tokens, &query, cx, &mut sections);
    }
    if is_searching || active_category == SettingsCategory::Network {
        sections_sources::append_network(view, cfg, tokens, &query, cx, &mut sections);
    }
    if is_searching || active_category == SettingsCategory::Storage {
        sections_system::append_storage(view, cfg, tokens, &query, cx, &mut sections);
    }
    if is_searching || active_category == SettingsCategory::System {
        sections_system::append_system(view, cfg, tokens, &query, cx, &mut sections);
    }
    if is_searching || active_category == SettingsCategory::About {
        sections_system::append_about(view, tokens, &query, cx, &mut sections);
    }

    // --- Build left settings rail ---
    let mut search_bar = div()
        .h(rem_px(32.0))
        .w_full()
        .px(rem_px(8.0))
        .rounded(rem_px(RADIUS_MD_PX))
        .bg(tokens.surface)
        .border_1()
        .border_color(tokens.control_border)
        .flex()
        .flex_row()
        .items_center()
        .gap(rem_px(6.0))
        .child(Icon::new(IconName::Search).small().text_color(tokens.muted))
        .child(
            div().flex_1().min_w_0().child(
                Input::new(&view.settings_search_input)
                    .appearance(false)
                    .xsmall()
                    .aria_label("搜索设置"),
            ),
        );
    if is_searching {
        search_bar = search_bar.child(focus_ring_visible(
            BaseButton::new("settings-search-clear")
                .accessibility_label("清空搜索")
                .size(rem_px(24.0))
                .rounded(rem_px(RADIUS_SM_PX))
                .border_1()
                .border_color(transparent_black())
                .hover(|style| style.bg(tokens.hover))
                .tooltip(ui_tooltip("清空搜索"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.settings_search_input.update(cx, |input, cx| {
                        input.set_value("", window, cx);
                    });
                    cx.notify();
                }))
                .child(Icon::new(IconName::Close).xsmall().text_color(tokens.muted)),
            tokens.ring,
        ));
    } else {
        search_bar = search_bar.child(shortcut_hint_badge("Ctrl F", tokens));
    }

    let mut nav_items = div().flex().flex_col().gap(rem_px(2.0));
    for category in SettingsCategory::ALL {
        let cat = *category;
        let active = !is_searching && active_category == cat;
        nav_items = nav_items.child(focus_ring_visible(
            BaseButton::new(cat.id_str())
                .role(Role::Tab)
                .accessibility_label(cat.label())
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
                .when(!active, |d| d.hover(|style| style.bg(tokens.hover)))
                .flex()
                .flex_row()
                .items_center()
                .justify_start()
                .gap(rem_px(9.0))
                .text_size(rem_px(FONT_BODY_SM_PX))
                .text_color(if active { tokens.text } else { tokens.muted })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_settings_category(cat, window, cx);
                }))
                .child(
                    Icon::default()
                        .path(cat.icon_path())
                        .small()
                        .text_color(if active { tokens.text } else { tokens.muted }),
                )
                .child(cat.label()),
            tokens.ring,
        ));
    }

    // Narrow the settings rail on compact windows or high root rem scaling so content keeps breathing room.
    let rail_width_px = if f32::from(window.viewport_size().width) < 1040.0 * rem_scale(window) {
        168.0
    } else {
        220.0
    };
    let rail = div()
        .id("settings-nav-rail")
        .w(rem_px(rail_width_px))
        .h_full()
        .flex_none()
        .border_r_1()
        .border_color(tokens.border)
        .px_3()
        .pt_1()
        .pb_4()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .id("active-tab-title")
                .role(Role::Heading)
                .test_support()
                .aria_label("设置")
                .px_1()
                .text_size(rem_px(FONT_PAGE_TITLE_PX))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.text)
                .child("设置"),
        )
        .child(search_bar)
        .child(nav_items);

    // --- Build right content pane ---
    let mut content = div()
        .w_full()
        .max_w(rem_px(780.0))
        .pt_2()
        .pb_8()
        .pr_6()
        .pl_2()
        .flex()
        .flex_col()
        .gap_5();

    let matched_any = !sections.is_empty();
    for section in sections {
        let heading = if is_searching {
            SharedString::from(format!("{} · {}", section.category.label(), section.title))
        } else {
            SharedString::from(section.title)
        };
        content = content.child(render_section_card_with_action(
            heading,
            section.header_action,
            section.rows,
            tokens,
        ));
    }

    if !matched_any {
        content = content.child(
            div()
                .id("settings-search-empty")
                .test_support()
                .aria_label("未找到匹配的设置")
                .w_full()
                .py_12()
                .rounded(rem_px(RADIUS_LG_PX))
                .bg(tokens.surface)
                .border_1()
                .border_color(tokens.border)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(Icon::new(IconName::Search).small().text_color(tokens.muted))
                .child(
                    div()
                        .text_size(rem_px(FONT_CAPTION_PX))
                        .text_color(tokens.muted)
                        .child("未找到匹配的设置"),
                ),
        );
    }

    let pane = div()
        .id("settings-scroll")
        .flex_1()
        .h_full()
        .min_w_0()
        .min_h_0()
        .test_support()
        .overflow_y_scrollbar()
        .child(content);

    div()
        .id("settings-page")
        .flex_1()
        .w_full()
        .min_h_0()
        .flex()
        .flex_row()
        .child(rail)
        .child(pane)
        .into_any_element()
}
