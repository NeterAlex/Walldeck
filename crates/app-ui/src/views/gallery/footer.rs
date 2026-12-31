use app_core::BING_ARCHIVE_MIN_YM;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px,
};

use crate::theme::FluentTokens;
use crate::views::main_window::{MainWindow, NavTab};

use super::FOOTER_ROW_HEIGHT_PX;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_footer_row(
    tab: NavTab,
    has_more: bool,
    is_loading_more: bool,
    load_more_error: Option<&str>,
    total_item_count: usize,
    bing_is_searching: bool,
    bing_next_ym: Option<(i32, u32)>,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let inner = if is_loading_more {
        let label: SharedString = if let Some((y, m)) = bing_next_ym {
            format!("正在加载 {y} 年 {m} 月...").into()
        } else {
            "正在加载更多...".into()
        };
        div()
            .id("gallery-footer-loading")
            .test_support()
            .aria_label(label.clone())
            .h(px(30.0))
            .px_4()
            .rounded(px(999.0))
            .bg(tokens.segment_track)
            .border_1()
            .border_color(tokens.border)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .text_size(px(12.0))
            .text_color(tokens.muted)
            .child(
                Icon::default()
                    .path("icons/loader.svg")
                    .xsmall()
                    .text_color(tokens.muted),
            )
            .child(label)
    } else if let Some(err) = load_more_error {
        let msg: SharedString = format!("加载失败：{err}").into();
        div()
            .id("gallery-footer-error")
            .test_support()
            .aria_label(msg.clone())
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .max_w(px(360.0))
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(tokens.muted)
                    .child(msg),
            )
            .child(
                div()
                    .id("gallery-footer-retry")
                    .role(Role::Button)
                    .test_support()
                    .aria_label("重试")
                    .tab_index(0)
                    .h(px(28.0))
                    .px_4()
                    .rounded(px(999.0))
                    .bg(tokens.segment_track)
                    .border_1()
                    .border_color(tokens.border)
                    .hover(|style| style.bg(tokens.hover))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.text)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.retry_load_more(tab, cx);
                    }))
                    .child("重试"),
            )
    } else if has_more {
        let label: SharedString = if let Some((y, m)) = bing_next_ym {
            format!("加载 {y} 年 {m} 月").into()
        } else {
            "继续加载更多".into()
        };
        div()
            .id("load-more-btn")
            .role(Role::Button)
            .test_support()
            .aria_label(label.clone())
            .tab_index(0)
            .h(px(30.0))
            .px_5()
            .rounded(px(999.0))
            .bg(tokens.segment_track)
            .border_1()
            .border_color(tokens.border)
            .hover(|style| style.bg(tokens.hover))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(tokens.text)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.retry_load_more(tab, cx);
            }))
            .child(label)
    } else {
        let label: SharedString = if tab == NavTab::Bing {
            if bing_is_searching {
                format!("当月共匹配 {total_item_count} 张壁纸").into()
            } else {
                format!(
                    "已到达 Bing 归档最早月份（{} 年 {} 月）",
                    BING_ARCHIVE_MIN_YM.0, BING_ARCHIVE_MIN_YM.1
                )
                .into()
            }
        } else {
            format!("已加载全部 {total_item_count} 张壁纸").into()
        };
        div()
            .id("gallery-footer-end")
            .test_support()
            .aria_label(label.clone())
            .text_size(px(11.5))
            .text_color(tokens.muted)
            .child(label)
    };

    div()
        .id("gallery-footer-row")
        .w_full()
        .h(px(FOOTER_ROW_HEIGHT_PX))
        .flex()
        .items_center()
        .justify_center()
        .child(inner)
}
