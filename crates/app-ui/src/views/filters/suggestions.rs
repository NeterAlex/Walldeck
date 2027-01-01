use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px,
};

use crate::theme::FluentTokens;
use crate::views::main_window::{MainWindow, NavTab};
use crate::views::primitives::popover_card;

use super::section_label;

const ONLINE_INSPIRATION_TAGS: &[&str] = &[
    "minimal",
    "nature",
    "space",
    "cyberpunk",
    "dark",
    "mountain",
    "ocean",
    "architecture",
    "anime",
];

const ANIME_INSPIRATION_TAGS: &[&str] = &[
    "scenery", "sky", "sunset", "night", "city", "forest", "ocean", "clouds", "minimal", "original",
];

pub(crate) fn render_search_suggestions(
    view: &MainWindow,
    window: &gpui_kit::Window,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> Option<AnyElement> {
    let tab = view.active_tab;
    let is_online = tab.is_online_tag_feed();
    let recent = view.service.recent_searches();
    if recent.is_empty() && !is_online {
        return None;
    }

    let mut content = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(crate::views::primitives::rem_px(10.0));

    if !recent.is_empty() {
        let head = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(section_label("最近搜索", tokens))
            .child(
                BaseButton::new("recent-searches-clear")
                    .accessibility_label("清空最近搜索")
                    .px(crate::views::primitives::rem_px(6.0))
                    .py(crate::views::primitives::rem_px(2.0))
                    .rounded(crate::views::primitives::rem_px(5.0))
                    .hover(|style| style.bg(tokens.hover))
                    .text_size(crate::views::primitives::rem_px(11.0))
                    .text_color(tokens.muted)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.clear_recent_searches(cx);
                    }))
                    .child("清空"),
            );
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(crate::views::primitives::rem_px(5.0));
        for term in recent {
            let term_hash = app_core::stable_hash_hex(&term);
            let term_apply = term.clone();
            let term_remove = term.clone();
            row = row.child(
                div()
                    .h(crate::views::primitives::rem_px(24.0))
                    .pl(crate::views::primitives::rem_px(2.0))
                    .pr(crate::views::primitives::rem_px(4.0))
                    .rounded(px(999.0))
                    .bg(tokens.segment_track)
                    .border_1()
                    .border_color(tokens.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(crate::views::primitives::rem_px(2.0))
                    .child(
                        BaseButton::new(SharedString::from(format!("recent-search-{term_hash}")))
                            .accessibility_label(term.clone())
                            .h_full()
                            .px(crate::views::primitives::rem_px(7.0))
                            .rounded(px(999.0))
                            .hover(|style| style.bg(tokens.hover))
                            .text_size(crate::views::primitives::rem_px(11.5))
                            .text_color(tokens.text)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.apply_search_suggestion(&term_apply, window, cx);
                            }))
                            .child(term),
                    )
                    .child(
                        BaseButton::new(SharedString::from(format!(
                            "recent-search-del-{term_hash}"
                        )))
                        .accessibility_label("删除搜索记录")
                        .size(crate::views::primitives::rem_px(16.0))
                        .rounded(px(999.0))
                        .hover(|style| style.bg(tokens.border))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.remove_recent_search(&term_remove, cx);
                        }))
                        .child(Icon::new(IconName::Close).xsmall().text_color(tokens.muted)),
                    ),
            );
        }
        content = content.child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(crate::views::primitives::rem_px(6.0))
                .child(head)
                .child(row),
        );
    }

    if is_online {
        let tags = if tab == NavTab::Konachan {
            ANIME_INSPIRATION_TAGS
        } else {
            ONLINE_INSPIRATION_TAGS
        };
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(crate::views::primitives::rem_px(5.0));
        for tag in tags {
            let tag_str = (*tag).to_string();
            row = row.child(
                BaseButton::new(SharedString::from(format!("suggest-tag-{tag}")))
                    .accessibility_label(*tag)
                    .h(crate::views::primitives::rem_px(24.0))
                    .px(crate::views::primitives::rem_px(9.0))
                    .rounded(px(999.0))
                    .bg(tokens.segment_track)
                    .border_1()
                    .border_color(tokens.border)
                    .hover(|style| style.bg(tokens.hover))
                    .text_size(crate::views::primitives::rem_px(11.5))
                    .text_color(tokens.text)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.apply_search_suggestion(&tag_str, window, cx);
                    }))
                    .child(*tag),
            );
        }
        content = content.child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(crate::views::primitives::rem_px(6.0))
                .child(section_label("灵感标签", tokens))
                .child(row),
        );
    }

    Some(
        div()
            .id("search-suggest-layer")
            .absolute()
            .top(crate::views::primitives::rem_px(46.0))
            .left_0()
            .right_0()
            .bottom_0()
            .on_click(cx.listener(|this, _, _, cx| {
                this.search_suggest_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("search-suggest-panel")
                    .role(Role::Dialog)
                    .test_support()
                    .aria_label("搜索建议")
                    .absolute()
                    .top(px(0.0))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        gpui_kit::base::animation::EffectTransition::new(
                            crate::views::primitives::MOTION_POPOVER_ENTER,
                        )
                        .fade(0.15, 1.0)
                        .slide_y(
                            px(-6.0 * crate::views::primitives::rem_scale(window)),
                            px(0.0),
                        )
                        .apply(
                            popover_card(tokens)
                                .relative()
                                .id("search-suggest-card")
                                .w(crate::views::primitives::rem_px(360.0))
                                .p(crate::views::primitives::rem_px(12.0))
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.stop_propagation();
                                }))
                                .child(content),
                            "search-suggest-enter",
                        ),
                    ),
            )
            .into_any_element(),
    )
}
