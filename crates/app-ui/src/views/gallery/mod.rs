mod card;
mod empty_state;
mod footer;

use std::rc::Rc;

use app_domain::{AppConfig, MonitorInfo};
use gpui_kit::base::v_virtual_list;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _, Window,
    div, px, size,
};

use crate::theme::FluentTokens;
use crate::views::main_window::{MainWindow, NavTab, RowSizesCache};
use crate::views::primitives::{RADIUS_LG_PX, SIDEBAR_WIDTH_PX, rem_px, rem_scale};

use self::card::{CardProps, render_card};
use self::empty_state::render_empty_state;
use self::footer::{FooterProps, render_footer_row};

const PANEL_MARGIN_EXPANDED_PX: f32 = 8.0;
const PANEL_MARGIN_COLLAPSED_PX: f32 = 16.0;
const PANEL_BORDER_WIDTH_PX: f32 = 2.0;
const CONTENT_PADDING_PX: f32 = 32.0;
const CARD_GAP_PX: f32 = 12.0;
const MIN_CARD_WIDTH_PX: f32 = 260.0;
pub(super) const FOOTER_ROW_HEIGHT_PX: f32 = 56.0;

pub fn render_gallery(
    view: &mut MainWindow,
    cfg: &AppConfig,
    monitors: &[MonitorInfo],
    is_maximized: bool,
    window: &mut Window,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    let scale = rem_scale(window);
    let sidebar_w = if view.sidebar_collapsed {
        0.0
    } else {
        SIDEBAR_WIDTH_PX * scale
    };
    let panel_margin = if is_maximized {
        0.0
    } else if view.sidebar_collapsed {
        PANEL_MARGIN_COLLAPSED_PX * scale + PANEL_BORDER_WIDTH_PX
    } else {
        PANEL_MARGIN_EXPANDED_PX * scale + PANEL_BORDER_WIDTH_PX
    };
    let content_padding = CONTENT_PADDING_PX * scale;
    let card_gap = CARD_GAP_PX * scale;
    let min_card_w = MIN_CARD_WIDTH_PX * scale;
    let footer_row_h = FOOTER_ROW_HEIGHT_PX * scale;
    let available_w =
        (f32::from(window.viewport_size().width) - sidebar_w - panel_margin - content_padding)
            .max(min_card_w);
    // Quotient is positive and clamped to 1..=5 immediately afterward.
    #[allow(clippy::cast_possible_truncation)]
    let cols = (((available_w + card_gap) / (min_card_w + card_gap)).floor() as usize).clamp(1, 5);
    let card_w = ((available_w - card_gap * (cols as f32 - 1.0)) / cols as f32).max(min_card_w);
    let aspect = view.target_card_aspect(monitors);
    let img_h = (card_w / aspect).round();

    let tab = view.active_tab;
    let items_rc = view.visible_items_cached();
    if items_rc.is_empty() {
        if view.is_loading_initial(tab) && tab.is_feed() {
            return render_skeleton_grid(cols, img_h, card_gap, tokens);
        }
        return render_empty_state(view, cfg, tokens, cx);
    }

    let row_h = img_h + card_gap;
    let row_count = items_rc.len().div_ceil(cols);
    let has_more = view.has_more_for(tab);
    let is_loading_more = view.is_loading_more(tab);
    let load_more_error = view.load_more_error(tab);
    let show_footer = tab.is_feed() && tab != NavTab::Local;
    let total_rows = row_count + usize::from(show_footer);
    let total_item_count = items_rc.len();
    let bing_is_searching = tab == NavTab::Bing && !view.active_search_term().trim().is_empty();
    let bing_next_ym = (tab == NavTab::Bing)
        .then(|| view.bing_next_archive_ym())
        .flatten();

    // Reuse precomputed row sizes when geometry, row count, and rem scale are unchanged.
    let available_w_bits = available_w.to_bits();
    let row_h_bits = row_h.to_bits();
    let rem_size_bits = f32::from(window.rem_size()).to_bits();
    let row_sizes = match view.row_sizes_cache.as_ref() {
        Some(cached)
            if cached.row_count == row_count
                && cached.show_footer == show_footer
                && cached.available_w_bits == available_w_bits
                && cached.row_h_bits == row_h_bits
                && cached.rem_size_bits == rem_size_bits =>
        {
            Rc::clone(&cached.sizes)
        }
        _ => {
            let mut sizes = Vec::with_capacity(total_rows);
            sizes.resize(
                row_count,
                size(px(available_w + content_padding), px(row_h)),
            );
            if show_footer {
                sizes.push(size(px(available_w + content_padding), px(footer_row_h)));
            }
            let built = Rc::new(sizes);
            view.row_sizes_cache = Some(RowSizesCache {
                row_count,
                show_footer,
                available_w_bits,
                row_h_bits,
                rem_size_bits,
                sizes: Rc::clone(&built),
            });
            built
        }
    };
    let total_content_h = row_count as f32 * row_h + if show_footer { footer_row_h } else { 0.0 };

    let scroll_handle = view.scroll_handle(tab);
    let scroll_handle_for_closure = scroll_handle.clone();

    let list_el = v_virtual_list(
        cx.entity(),
        "gallery-virtual-grid",
        row_sizes,
        move |this, range, window, cx| {
            let base = scroll_handle_for_closure.base_handle();
            let measured_vp_h = f32::from(base.bounds().size.height);
            // `VirtualList::measure_item` probes `0..1` before first layout when bounds are zero;
            // once laid out (`measured_vp_h > 0`), short viewports showing 1 row still load thumbs.
            let is_measure_probe =
                range.start == 0 && range.end == 1 && total_rows > 1 && measured_vp_h <= 0.0;
            if !is_measure_probe && show_footer {
                let offset_y = f32::from(base.offset().y);
                let viewport_h = if measured_vp_h > 0.0 {
                    measured_vp_h
                } else {
                    (f32::from(window.viewport_size().height) - 96.0 * scale).max(0.0)
                };
                let is_scrollable = viewport_h > 0.0 && total_content_h > viewport_h + 1.0;
                let remaining_px = total_content_h - viewport_h + offset_y;
                let trigger_px = (row_h * 1.5).max(280.0 * scale);
                let near_end =
                    range.end >= row_count || (is_scrollable && remaining_px <= trigger_px);
                if near_end {
                    this.queue_auto_load_more(tab, offset_y, is_scrollable, window, cx);
                }
            }

            let stride = cols;
            let mut rows = Vec::with_capacity(range.len());
            for row_ix in range {
                if row_ix >= row_count {
                    rows.push(render_footer_row(
                        FooterProps {
                            tab,
                            has_more,
                            is_loading_more,
                            load_more_error: load_more_error.as_deref(),
                            total_item_count,
                            bing_is_searching,
                            bing_next_ym,
                        },
                        tokens,
                        cx,
                    ));
                    continue;
                }

                let start = row_ix * cols;
                let end = (start + cols).min(items_rc.len());
                let slice = &items_rc[start..end];

                // Lazily trigger L2 thumbnail loads ONLY for currently visible rows.
                if !is_measure_probe {
                    for display in slice {
                        this.request_thumbnail_if_needed(&display.item, cx);
                    }
                }

                let mut row_div = div()
                    .id(("gallery-row", row_ix))
                    .w_full()
                    .px_4()
                    .h(px(row_h))
                    .pb(px(card_gap))
                    .flex()
                    .flex_row()
                    .gap(px(card_gap));

                for (offset, display) in slice.iter().enumerate() {
                    let is_fav = this.is_favorite(&display.key);
                    let is_current = this.is_current(&display.key);
                    let is_lock_screen = this.is_lock_screen(&display.key);
                    let history_idx = (tab == NavTab::History).then_some(start + offset);
                    row_div = row_div.child(render_card(
                        this,
                        CardProps {
                            display,
                            history_idx,
                            card_w,
                            img_h,
                            is_fav,
                            is_current,
                            is_lock_screen,
                        },
                        tokens,
                        window,
                        cx,
                    ));
                }
                // Fill trailing empty slots so cards keep uniform widths.
                for pad in slice.len()..cols {
                    row_div =
                        row_div.child(div().id(("gallery-pad", row_ix * stride + pad)).flex_1());
                }

                rows.push(row_div);
            }
            rows
        },
    )
    .track_scroll(&scroll_handle)
    .flex_1()
    .size_full();

    div()
        .id("gallery-container")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        .pt_2()
        .pb_3()
        .child(list_el)
        .vertical_scrollbar(scroll_handle.base_handle())
        .into_any_element()
}

fn render_skeleton_grid(
    cols: usize,
    img_h: f32,
    card_gap: f32,
    tokens: FluentTokens,
) -> gpui_kit::AnyElement {
    let rows = 2usize;
    let stride = cols.max(1);
    let mut grid = div()
        .id("gallery-skeleton")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        .px_4()
        .pt_2()
        .pb_3()
        .gap(px(card_gap));

    for r in 0..rows {
        let mut row = div()
            .w_full()
            .h(px(img_h))
            .flex()
            .flex_row()
            .gap(px(card_gap));
        for c in 0..cols {
            row = row.child(
                div()
                    .id(("skeleton-card", r * stride + c))
                    .flex_1()
                    .h_full()
                    .rounded(rem_px(RADIUS_LG_PX))
                    .border_1()
                    .border_color(tokens.border)
                    .overflow_hidden()
                    .child(Skeleton::new().size_full().rounded(rem_px(RADIUS_LG_PX))),
            );
        }
        grid = grid.child(row);
    }

    grid.into_any_element()
}
