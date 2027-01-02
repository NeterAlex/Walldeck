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
use gpui_kit::base::Button as BaseButton;
use gpui_kit::div;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::transparent_black;

use crate::theme::FluentTokens;
use crate::views::primitives::{
    FONT_CAPTION_PX, RADIUS_MD_PX, TOPBAR_HEIGHT_PX, focus_ring_visible, popover_card, rem_px,
    rem_scale,
};

use super::ArchivePickerKind;
use super::MainWindow;

// Matches Topbar leading inset: pl_4 (16) + title (~36) + gap (10) = 62;
// when sidebar is collapsed, add expand-btn (30) + gap (10) = 102.
const ARCHIVE_PICKER_LEFT_EXPANDED_PX: f32 = 62.0;
const ARCHIVE_PICKER_LEFT_COLLAPSED_PX: f32 = 102.0;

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
            rem_px(ARCHIVE_PICKER_LEFT_COLLAPSED_PX)
        } else {
            rem_px(ARCHIVE_PICKER_LEFT_EXPANDED_PX)
        };
        let dialog_label = match kind {
            ArchivePickerKind::Year => "选择年份",
            ArchivePickerKind::Month => "选择月份",
        };

        let grid = match kind {
            ArchivePickerKind::Year => {
                let years: Vec<i32> = (BING_ARCHIVE_MIN_YM.0..=max_ym.0).rev().collect();
                render_archive_grid(
                    years.into_iter().map(|year| {
                        let active = year == self.archive_year;
                        ArchiveCell {
                            id: format!("archive-pick-year-{year}"),
                            aria_label: format!("{year}年"),
                            text: format!("{year}"),
                            active,
                            enabled: true,
                            width_px: 58.0,
                            year: Some(year),
                            month: None,
                        }
                    }),
                    tokens,
                    cx,
                )
            }
            ArchivePickerKind::Month => {
                let cur_year = self.archive_year;
                let cur_month = self.archive_month;
                render_archive_grid(
                    (1u32..=12).map(|month| {
                        let ym = (cur_year, month);
                        let enabled = ym >= BING_ARCHIVE_MIN_YM && ym <= max_ym;
                        let active = month == cur_month;
                        ArchiveCell {
                            id: format!("archive-pick-month-{month}"),
                            aria_label: format!("{month}月"),
                            text: format!("{month}月"),
                            active,
                            enabled,
                            width_px: 52.0,
                            year: None,
                            month: Some(month),
                        }
                    }),
                    tokens,
                    cx,
                )
            }
        };

        div()
            .id("archive-picker-layer")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _, window, cx| {
                this.archive_picker = None;
                this.main_focus.focus(window, cx);
                cx.notify();
            }))
            .child(
                div()
                    .id("archive-picker-popover")
                    .role(Role::Dialog)
                    .test_support()
                    .aria_label(dialog_label)
                    .absolute()
                    .top(rem_px(TOPBAR_HEIGHT_PX))
                    .left(left_offset)
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                    }))
                    .child(
                        gpui_kit::base::animation::EffectTransition::new(
                            crate::views::primitives::MOTION_POPOVER_ENTER,
                        )
                        .fade(0.15, 1.0)
                        .slide_y(gpui_kit::px(-6.0 * rem_scale(window)), gpui_kit::px(0.0))
                        .apply(
                            popover_card(tokens).relative().p(rem_px(8.0)).child(grid),
                            "archive-picker-enter",
                        ),
                    ),
            )
    }
}

struct ArchiveCell {
    id: String,
    aria_label: String,
    text: String,
    active: bool,
    enabled: bool,
    width_px: f32,
    year: Option<i32>,
    month: Option<u32>,
}

fn render_archive_grid(
    cells: impl IntoIterator<Item = ArchiveCell>,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::Div {
    let mut grid = div().flex().flex_col().gap(rem_px(4.0));
    let mut row_div = div().flex().flex_row().gap(rem_px(4.0));
    let mut col = 0usize;
    for cell in cells {
        let selected = cell.active && cell.enabled;
        let pick_year = cell.year;
        let pick_month = cell.month;
        row_div = row_div.child(focus_ring_visible(
            BaseButton::new(SharedString::from(cell.id))
                .accessibility_label(cell.aria_label)
                .selected(selected)
                .disabled(!cell.enabled)
                .w(rem_px(cell.width_px))
                .h(rem_px(30.0))
                .rounded(rem_px(RADIUS_MD_PX))
                .opacity(if cell.enabled { 1.0 } else { 0.35 })
                .bg(if selected {
                    tokens.primary_bg
                } else {
                    transparent_black()
                })
                .border_1()
                .border_color(transparent_black())
                .when(cell.enabled && !cell.active, |d| {
                    d.hover(|style| style.bg(tokens.hover))
                })
                .text_size(rem_px(FONT_CAPTION_PX))
                .font_weight(if cell.active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if selected {
                    tokens.primary_fg
                } else {
                    tokens.text
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    let year = pick_year.unwrap_or(this.archive_year);
                    let month = pick_month.unwrap_or(this.archive_month);
                    this.set_archive_year_month(year, month, cx);
                    this.main_focus.focus(window, cx);
                }))
                .child(cell.text),
            tokens.ring,
        ));
        col += 1;
        if col == 4 {
            grid = grid.child(row_div);
            row_div = div().flex().flex_row().gap(rem_px(4.0));
            col = 0;
        }
    }
    if col > 0 {
        grid = grid.child(row_div);
    }
    grid
}
