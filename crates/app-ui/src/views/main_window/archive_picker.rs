use app_core::BING_ARCHIVE_MIN_YM;
use app_domain::current_year_month;
use gpui_kit::Context;
use gpui_kit::FontWeight;
use gpui_kit::InteractiveElement as _;
use gpui_kit::IntoElement;
use gpui_kit::ParentElement as _;
use gpui_kit::Role;
use gpui_kit::SharedString;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::Styled as _;
use gpui_kit::TestSupportExt as _;
use gpui_kit::div;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::rgba;

use crate::theme::FluentTokens;
use crate::views::primitives::popover_card;

use super::ArchivePickerKind;
use super::MainWindow;

impl MainWindow {
    pub(super) fn render_archive_picker(
        &self,
        kind: ArchivePickerKind,
        window: &gpui_kit::Window,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let max_ym = current_year_month();
        let left_offset = if self.sidebar_collapsed {
            crate::views::primitives::rem_px(100.0)
        } else {
            crate::views::primitives::rem_px(60.0)
        };
        let dialog_label = match kind {
            ArchivePickerKind::Year => "选择年份",
            ArchivePickerKind::Month => "选择月份",
        };

        let mut grid = div()
            .flex()
            .flex_col()
            .gap(crate::views::primitives::rem_px(4.0));
        match kind {
            ArchivePickerKind::Year => {
                let years: Vec<i32> = (BING_ARCHIVE_MIN_YM.0..=max_ym.0).rev().collect();
                for row in years.chunks(4) {
                    let mut row_div = div()
                        .flex()
                        .flex_row()
                        .gap(crate::views::primitives::rem_px(4.0));
                    for &year in row {
                        let active = year == self.archive_year;
                        row_div = row_div.child(
                            div()
                                .id(SharedString::from(format!("archive-pick-year-{year}")))
                                .role(Role::Button)
                                .test_support()
                                .aria_label(format!("{year}年"))
                                .tab_index(0)
                                .w(crate::views::primitives::rem_px(58.0))
                                .h(crate::views::primitives::rem_px(30.0))
                                .rounded(crate::views::primitives::rem_px(8.0))
                                .bg(if active {
                                    tokens.primary_bg
                                } else {
                                    rgba(0x00000000).into()
                                })
                                .when(!active, |d| d.hover(|style| style.bg(tokens.hover)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(crate::views::primitives::rem_px(12.0))
                                .font_weight(if active {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if active {
                                    tokens.primary_fg
                                } else {
                                    tokens.text
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_archive_year_month(year, this.archive_month, cx);
                                }))
                                .child(format!("{year}")),
                        );
                    }
                    grid = grid.child(row_div);
                }
            }
            ArchivePickerKind::Month => {
                let months: [u32; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
                for row in months.chunks(4) {
                    let mut row_div = div()
                        .flex()
                        .flex_row()
                        .gap(crate::views::primitives::rem_px(4.0));
                    for &month in row {
                        let ym = (self.archive_year, month);
                        let enabled = ym >= BING_ARCHIVE_MIN_YM && ym <= max_ym;
                        let active = month == self.archive_month;
                        row_div = row_div.child(
                            div()
                                .id(SharedString::from(format!("archive-pick-month-{month}")))
                                .role(Role::Button)
                                .test_support()
                                .aria_label(format!("{month}月"))
                                .when(enabled, |d| d.tab_index(0))
                                .w(crate::views::primitives::rem_px(52.0))
                                .h(crate::views::primitives::rem_px(30.0))
                                .rounded(crate::views::primitives::rem_px(8.0))
                                .opacity(if enabled { 1.0 } else { 0.35 })
                                .bg(if active && enabled {
                                    tokens.primary_bg
                                } else {
                                    rgba(0x00000000).into()
                                })
                                .when(enabled && !active, |d| {
                                    d.hover(|style| style.bg(tokens.hover))
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(crate::views::primitives::rem_px(12.0))
                                .font_weight(if active {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if active && enabled {
                                    tokens.primary_fg
                                } else {
                                    tokens.text
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if enabled {
                                        this.set_archive_year_month(this.archive_year, month, cx);
                                    }
                                }))
                                .child(format!("{month}月")),
                        );
                    }
                    grid = grid.child(row_div);
                }
            }
        }

        div()
            .id("archive-picker-layer")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _, _, cx| {
                this.archive_picker = None;
                cx.notify();
            }))
            .child(
                div()
                    .id("archive-picker-popover")
                    .role(Role::Dialog)
                    .test_support()
                    .aria_label(dialog_label)
                    .absolute()
                    .top(crate::views::primitives::rem_px(46.0))
                    .left(left_offset)
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                    }))
                    .child(
                        gpui_kit::base::animation::EffectTransition::new(
                            crate::views::primitives::MOTION_POPOVER_ENTER,
                        )
                        .fade(0.15, 1.0)
                        .slide_y(
                            gpui_kit::px(-6.0 * crate::views::primitives::rem_scale(window)),
                            gpui_kit::px(0.0),
                        )
                        .apply(
                            popover_card(tokens)
                                .relative()
                                .p(crate::views::primitives::rem_px(8.0))
                                .child(grid),
                            "archive-picker-enter",
                        ),
                    ),
            )
    }
}
