use app_core::BING_ARCHIVE_MIN_YM;
use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px,
};

use crate::theme::FluentTokens;
use crate::views::main_window::{MainWindow, NavTab};

use super::FOOTER_ROW_HEIGHT_PX;

pub(super) struct FooterProps<'a> {
    pub(super) tab: NavTab,
    pub(super) has_more: bool,
    pub(super) is_loading_more: bool,
    pub(super) load_more_error: Option<&'a str>,
    pub(super) total_item_count: usize,
    pub(super) bing_is_searching: bool,
    pub(super) bing_next_ym: Option<(i32, u32)>,
}

pub(super) fn render_footer_row(
    props: FooterProps<'_>,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let FooterProps {
        tab,
        has_more,
        is_loading_more,
        load_more_error,
        total_item_count,
        bing_is_searching,
        bing_next_ym,
    } = props;
    let inner = if is_loading_more {
        let label: SharedString = if let Some((y, m)) = bing_next_ym {
            format!("正在加载 {y} 年 {m} 月…").into()
        } else {
            "正在加载更多…".into()
        };
        div()
            .id("gallery-footer-loading")
            .test_support()
            .aria_label(label.clone())
            .h(crate::views::primitives::rem_px(30.0))
            .px_4()
            .rounded(px(999.0))
            .bg(tokens.segment_track)
            .border_1()
            .border_color(tokens.border)
            .flex()
            .flex_row()
            .items_center()
            .gap(crate::views::primitives::rem_px(6.0))
            .text_size(crate::views::primitives::rem_px(12.0))
            .text_color(tokens.muted)
            .child(
                Icon::default()
                    .path("icons/loader.svg")
                    .xsmall()
                    .text_color(tokens.muted),
            )
            .child(label)
            .into_any_element()
    } else if let Some(err) = load_more_error {
        let msg: SharedString = format!("加载失败：{err}").into();
        div()
            .id("gallery-footer-error")
            .test_support()
            .aria_label(msg.clone())
            .flex()
            .flex_row()
            .items_center()
            .gap(crate::views::primitives::rem_px(8.0))
            .child(
                div()
                    .max_w(crate::views::primitives::rem_px(360.0))
                    .truncate()
                    .text_size(crate::views::primitives::rem_px(12.0))
                    .text_color(tokens.muted)
                    .child(msg),
            )
            .child(
                BaseButton::new("gallery-footer-retry")
                    .accessibility_label("重试")
                    .h(crate::views::primitives::rem_px(28.0))
                    .px_4()
                    .rounded(px(999.0))
                    .bg(tokens.segment_track)
                    .border_1()
                    .border_color(tokens.border)
                    .hover(|style| style.bg(tokens.hover))
                    .text_size(crate::views::primitives::rem_px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.text)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.retry_load_more(tab, cx);
                    }))
                    .child("重试"),
            )
            .into_any_element()
    } else if has_more {
        let label: SharedString = if let Some((y, m)) = bing_next_ym {
            format!("加载 {y} 年 {m} 月").into()
        } else {
            "继续加载更多".into()
        };
        BaseButton::new("load-more-btn")
            .accessibility_label(label.clone())
            .h(crate::views::primitives::rem_px(30.0))
            .px_5()
            .rounded(px(999.0))
            .bg(tokens.segment_track)
            .border_1()
            .border_color(tokens.border)
            .hover(|style| style.bg(tokens.hover))
            .text_size(crate::views::primitives::rem_px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(tokens.text)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.retry_load_more(tab, cx);
            }))
            .child(label)
            .into_any_element()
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
            .text_size(crate::views::primitives::rem_px(11.5))
            .text_color(tokens.muted)
            .child(label)
            .into_any_element()
    };

    div()
        .id("gallery-footer-row")
        .w_full()
        .h(crate::views::primitives::rem_px(FOOTER_ROW_HEIGHT_PX))
        .flex()
        .items_center()
        .justify_center()
        .child(inner)
}
