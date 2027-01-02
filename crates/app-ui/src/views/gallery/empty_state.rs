use app_domain::AppConfig;
use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px, relative,
    transparent_black,
};

use crate::theme::FluentTokens;
use crate::views::main_window::{MainWindow, NavTab};
use crate::views::primitives::{
    FONT_BODY_SM_PX, FONT_CAPTION_PX, FONT_TITLE_PX, RADIUS_FULL_PX, focus_ring_visible, rem_px,
};
use crate::views::settings::SettingsCategory;

#[derive(Clone, Copy)]
enum EmptyAction {
    ClearFilters,
    Reload,
    OpenTab(NavTab),
    OpenSettings(SettingsCategory),
}

pub(super) fn render_empty_state(
    view: &MainWindow,
    cfg: &AppConfig,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    let muted_fg = tokens.muted;
    let fg = tokens.text;
    let has_search = !view.active_search_term().trim().is_empty();
    let filter_count = view.tab_filters.active_count(
        view.active_tab,
        view.cached_config.wallhaven_sorting == app_domain::WallhavenSorting::Toplist,
    );
    let missing_api_key = (view.active_tab == NavTab::Pexels
        && cfg.pexels_api_key.trim().is_empty())
        || (view.active_tab == NavTab::Unsplash && cfg.unsplash_access_key.trim().is_empty());
    let is_filtered = (has_search || filter_count > 0) && !missing_api_key;
    let (icon_path, title, desc, action_label, action) = if is_filtered {
        (
            "icons/search.svg",
            "未找到匹配的壁纸",
            "当前搜索词或筛选条件下没有匹配结果，可尝试放宽或重置条件",
            Some("清空筛选与搜索"),
            Some(EmptyAction::ClearFilters),
        )
    } else {
        match view.active_tab {
            NavTab::Bing => (
                "icons/images.svg",
                "暂无 Bing 壁纸",
                "可调整搜索关键词、切换其他年份或月份，或检查网络与代理设置后重试",
                Some("重新加载"),
                Some(EmptyAction::Reload),
            ),
            NavTab::Wallhaven => (
                "icons/images.svg",
                "暂无 Wallhaven 壁纸",
                "可以尝试更换搜索关键词、关闭屏幕筛选或检查代理设置",
                Some("重新加载"),
                Some(EmptyAction::Reload),
            ),
            NavTab::Pexels => (
                "icons/eye-off.svg",
                "尚未加载 Pexels 壁纸",
                "请先在设置中填写个人 Pexels API Key",
                Some("前往设置填写 Key"),
                Some(EmptyAction::OpenSettings(SettingsCategory::Sources)),
            ),
            NavTab::Unsplash => (
                "icons/eye-off.svg",
                "尚未加载 Unsplash 壁纸",
                "请先在设置中填写个人 Unsplash Access Key",
                Some("前往设置填写 Key"),
                Some(EmptyAction::OpenSettings(SettingsCategory::Sources)),
            ),
            NavTab::Konachan => (
                "icons/images.svg",
                "暂无 Konachan 壁纸",
                "可尝试放宽分辨率或方向筛选，或使用英文标签重新搜索",
                Some("重新加载"),
                Some(EmptyAction::Reload),
            ),
            NavTab::Local => (
                "icons/folder.svg",
                "尚未添加本地壁纸",
                "前往设置添加本地壁纸目录，自动按分辨率筛选图片",
                Some("前往设置添加目录"),
                Some(EmptyAction::OpenSettings(SettingsCategory::Local)),
            ),
            NavTab::Favorites => (
                "icons/heart.svg",
                "收藏夹还是空的",
                "浏览图库时点击「收藏」即可保存到这里",
                Some("浏览 Bing"),
                Some(EmptyAction::OpenTab(NavTab::Bing)),
            ),
            NavTab::History => (
                "icons/clock.svg",
                "暂无应用历史",
                "应用过壁纸后，最近 50 条记录会保留在这里以便快速回退",
                Some("浏览 Bing"),
                Some(EmptyAction::OpenTab(NavTab::Bing)),
            ),
            NavTab::Settings => ("icons/info.svg", "", "", None, None),
        }
    };

    div()
        .id("gallery-empty-state")
        .flex_1()
        .w_full()
        .px_6()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
        .test_support()
        .aria_label(title)
        .child(
            div()
                .size(rem_px(44.0))
                .rounded(px(RADIUS_FULL_PX))
                .bg(tokens.segment_track)
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::default().path(icon_path).small().text_color(muted_fg)),
        )
        .child(
            div()
                .text_size(rem_px(FONT_TITLE_PX))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .child(title),
        )
        .child(
            div()
                .max_w(rem_px(420.0))
                .text_center()
                .text_size(rem_px(FONT_BODY_SM_PX))
                .line_height(relative(1.6))
                .text_color(muted_fg)
                .child(desc),
        )
        .when_some(action_label.zip(action), |d, (label, act)| {
            d.child(focus_ring_visible(
                BaseButton::new("empty-action-btn")
                    .accessibility_label(label)
                    .h(rem_px(32.0))
                    .px_4()
                    .rounded(px(RADIUS_FULL_PX))
                    .bg(tokens.primary_bg)
                    .border_1()
                    .border_color(transparent_black())
                    .hover(|style| style.opacity(0.9))
                    .text_size(rem_px(FONT_CAPTION_PX))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.primary_fg)
                    .on_click(cx.listener(move |this, _, window, cx| match act {
                        EmptyAction::ClearFilters => {
                            this.clear_search_and_filters(window, cx);
                        }
                        EmptyAction::Reload => {
                            this.reload_active_tab(cx);
                        }
                        EmptyAction::OpenTab(tab) => {
                            this.switch_tab_with_window(tab, window, cx);
                        }
                        EmptyAction::OpenSettings(category) => {
                            this.open_settings_category(category, window, cx);
                        }
                    }))
                    .child(label),
                tokens.ring,
            ))
        })
        .into_any_element()
}
