use std::rc::Rc;

use app_core::WallpaperItem;
use gpui_kit::base::v_virtual_list;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, MouseButton, ObjectFit, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    TestSupportExt as _, Window, div, img, px, rgba, size,
};

use crate::theme::FluentTokens;
use crate::views::main_window::{MainWindow, NavTab, ui_tooltip};

const SIDEBAR_WIDTH_PX: f32 = 184.0;
const PANEL_MARGIN_EXPANDED_PX: f32 = 8.0;
const PANEL_MARGIN_COLLAPSED_PX: f32 = 16.0;
const CONTENT_PADDING_PX: f32 = 32.0;
const CARD_GAP_PX: f32 = 12.0;
const MIN_CARD_WIDTH_PX: f32 = 260.0;
const FOOTER_ROW_HEIGHT_PX: f32 = 56.0;

pub fn render_gallery(
    view: &mut MainWindow,
    window: &mut Window,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let sidebar_w = if view.sidebar_collapsed {
        0.0
    } else {
        SIDEBAR_WIDTH_PX
    };
    let panel_margin = if view.sidebar_collapsed {
        PANEL_MARGIN_COLLAPSED_PX
    } else {
        PANEL_MARGIN_EXPANDED_PX
    };
    let available_w =
        (f32::from(window.viewport_size().width) - sidebar_w - panel_margin - CONTENT_PADDING_PX)
            .max(MIN_CARD_WIDTH_PX);
    let cols = (((available_w + CARD_GAP_PX) / (MIN_CARD_WIDTH_PX + CARD_GAP_PX)).floor() as usize)
        .clamp(1, 5);
    let card_w =
        ((available_w - CARD_GAP_PX * (cols as f32 - 1.0)) / cols as f32).max(MIN_CARD_WIDTH_PX);
    let aspect = view.target_card_aspect();
    let img_h = (card_w / aspect).round();

    let tab = view.active_tab;
    let items_rc = view.visible_items_rc();
    if items_rc.is_empty() {
        if view.is_loading_initial(tab) && tab.is_feed() {
            return render_skeleton_grid(cols, img_h, tokens);
        }
        return render_empty_state(view, tokens, cx);
    }

    let row_h = img_h + CARD_GAP_PX;
    let row_count = items_rc.len().div_ceil(cols);
    let has_more = view.has_more_for(tab);
    let is_loading_more = view.is_loading_more(tab);
    let load_more_error = view.load_more_error(tab).map(str::to_string);
    let show_footer = tab.is_feed() && tab != NavTab::Local;
    let total_rows = row_count + usize::from(show_footer);
    let total_item_count = items_rc.len();
    let bing_is_searching = tab == NavTab::Bing && !view.active_search_term().trim().is_empty();
    let bing_next_ym = (tab == NavTab::Bing)
        .then(|| view.bing_next_archive_ym())
        .flatten();

    // Precompute row sizes for `v_virtual_list` (including trailing status/load-more row).
    let mut sizes = Vec::with_capacity(total_rows);
    sizes.resize(row_count, size(px(available_w), px(row_h)));
    if show_footer {
        sizes.push(size(px(available_w), px(FOOTER_ROW_HEIGHT_PX)));
    }
    let row_sizes = Rc::new(sizes);
    let total_content_h = row_count as f32 * row_h
        + if show_footer {
            FOOTER_ROW_HEIGHT_PX
        } else {
            0.0
        };

    let scroll_handle = view.scroll_handle(tab);
    let scroll_handle_for_closure = scroll_handle.clone();
    let load_more_error_rc: Option<Rc<str>> = load_more_error.map(Rc::from);

    let list_el = v_virtual_list(
        cx.entity(),
        "gallery-virtual-grid",
        row_sizes,
        move |this, range, window, cx| {
            // `VirtualList::measure_item` probes `0..1` during `request_layout`;
            // avoid triggering thumbnail fetches or auto-pagination from the probe pass.
            let is_measure_probe = range.start == 0 && range.end == 1 && total_rows > 1;
            if !is_measure_probe && show_footer {
                let base = scroll_handle_for_closure.base_handle();
                let offset_y = f32::from(base.offset().y);
                let measured_vp_h = f32::from(base.bounds().size.height);
                let viewport_h = if measured_vp_h > 0.0 {
                    measured_vp_h
                } else {
                    (f32::from(window.viewport_size().height) - 96.0).max(0.0)
                };
                let is_scrollable = viewport_h > 0.0 && total_content_h > viewport_h + 1.0;
                let remaining_px = total_content_h - viewport_h + offset_y;
                let trigger_px = (row_h * 1.5).max(280.0);
                let near_end =
                    range.end >= row_count || (is_scrollable && remaining_px <= trigger_px);
                if near_end {
                    this.queue_auto_load_more(tab, offset_y, is_scrollable, window, cx);
                }
            }

            let mut rows = Vec::with_capacity(range.len());
            for row_ix in range {
                if row_ix >= row_count {
                    rows.push(render_footer_row(
                        tab,
                        has_more,
                        is_loading_more,
                        load_more_error_rc.as_deref(),
                        total_item_count,
                        bing_is_searching,
                        bing_next_ym,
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
                    for item in slice {
                        this.request_thumbnail_if_needed(item, cx);
                    }
                }

                let mut row_div = div()
                    .id(("gallery-row", row_ix))
                    .w_full()
                    .h(px(row_h))
                    .pb(px(CARD_GAP_PX))
                    .flex()
                    .flex_row()
                    .gap(px(CARD_GAP_PX));

                for (offset, item) in slice.iter().enumerate() {
                    let is_fav = this.is_favorite(&item.key);
                    let is_current = this.is_current(&item.key);
                    let is_lock_screen = this.is_lock_screen(&item.key);
                    let history_idx = (tab == NavTab::History).then_some(start + offset);
                    row_div = row_div.child(render_card(
                        this,
                        item,
                        history_idx,
                        card_w,
                        img_h,
                        is_fav,
                        is_current,
                        is_lock_screen,
                        tokens,
                        cx,
                    ));
                }
                // Fill trailing empty slots so cards keep uniform widths.
                for pad in slice.len()..cols {
                    row_div = row_div.child(div().id(("gallery-pad", row_ix * 10 + pad)).flex_1());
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
        .px_4()
        .pt_2()
        .pb_3()
        .child(list_el)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_footer_row(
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
                "已到达 Bing 归档最早月份（2016 年 3 月）".into()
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

fn render_skeleton_grid(cols: usize, img_h: f32, tokens: FluentTokens) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let rows = 2usize;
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
        .gap(px(CARD_GAP_PX));

    for r in 0..rows {
        let mut row = div()
            .w_full()
            .h(px(img_h))
            .flex()
            .flex_row()
            .gap(px(CARD_GAP_PX));
        for c in 0..cols {
            row = row.child(
                div()
                    .id(("skeleton-card", r * 10 + c))
                    .flex_1()
                    .h_full()
                    .rounded(px(12.0))
                    .bg(tokens.segment_track)
                    .border_1()
                    .border_color(tokens.border),
            );
        }
        grid = grid.child(row);
    }

    grid.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_card(
    view: &MainWindow,
    item: &WallpaperItem,
    history_idx: Option<usize>,
    card_w: f32,
    img_h: f32,
    is_fav: bool,
    is_current: bool,
    is_lock_screen: bool,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let is_lock_applying = view.lock_screen_applying;
    let is_downloading = view.is_downloading(&item.key);
    let thumb_path = view.thumb_path(&item.key).cloned();
    let thumb_failed = view.thumb_failed.contains(&item.key);
    let badge = match item.resolution_badge() {
        "UWQHD" => "超宽",
        "HD" => "",
        resolution => resolution,
    };
    let dims = item.dimensions_label();
    let key = item.key.clone();
    let id_key = match history_idx {
        Some(idx) => format!("hist-{idx}-{key}"),
        None => key.clone(),
    };
    let item_for_preview = item.clone();
    let item_for_apply = item.clone();
    let item_for_lock = item.clone();
    let item_for_download = item.clone();
    let item_for_fav = item.clone();
    let key_for_ban = key;
    let border_color = if is_current {
        tokens.primary_bg
    } else {
        tokens.border
    };

    let preview = if let Some(path) = thumb_path {
        div()
            .relative()
            .w_full()
            .h(px(img_h))
            .bg(tokens.segment_track)
            .overflow_hidden()
            .child(
                img(path)
                    .image_cache(&view.l1_cache)
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Cover),
            )
    } else if thumb_failed {
        div()
            .relative()
            .w_full()
            .h(px(img_h))
            .bg(tokens.segment_track)
            .overflow_hidden()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.0))
            .child(
                Icon::new(IconName::TriangleAlert)
                    .small()
                    .text_color(tokens.muted),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(tokens.muted)
                    .child("缩略图加载失败"),
            )
    } else {
        div()
            .relative()
            .w_full()
            .h(px(img_h))
            .bg(tokens.segment_track)
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(IconName::Loader).small().text_color(tokens.muted))
    };

    let apply_id = SharedString::from(format!("apply-{id_key}"));
    let fav_id = SharedString::from(format!("fav-{id_key}"));
    let ban_id = SharedString::from(format!("ban-{id_key}"));
    let card_id = SharedString::from(format!("card-{id_key}"));
    let mut card = div()
        .relative()
        .group("wallpaper-card")
        .id(card_id)
        .w(px(card_w))
        .h(px(img_h))
        .flex_1()
        .min_w_0()
        .rounded(px(12.0))
        .border_1()
        .border_color(border_color)
        .bg(tokens.surface)
        .overflow_hidden()
        .test_support()
        .hover(|style| style.border_color(tokens.muted))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_preview_at(item_for_preview.clone(), history_idx, window, cx);
        }))
        .child(preview);

    // Keep wallpaper surfaces pure by default; show resolution pill softly on hover.
    if !badge.is_empty() {
        card = card.child(
            div()
                .absolute()
                .top_2()
                .left_2()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(999.0))
                .bg(rgba(0x10121699))
                .text_size(px(10.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(0xf8fafcff))
                .opacity(0.0)
                .group_hover("wallpaper-card", |style| style.opacity(1.0))
                .child(badge),
        );
    }

    if is_fav || is_current || is_lock_screen {
        let mut status_pills = div()
            .absolute()
            .top_2()
            .right_2()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0));
        if is_current {
            status_pills = status_pills.child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(999.0))
                    .bg(rgba(0x18181bcc))
                    .text_size(px(10.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(0xf8fafcff))
                    .child("当前"),
            );
        }
        if is_lock_screen {
            status_pills = status_pills.child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(999.0))
                    .bg(rgba(0x065f46cc))
                    .text_size(px(10.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(0xd1fae5ff))
                    .child("锁屏"),
            );
        }
        if is_fav {
            status_pills = status_pills.child(
                div()
                    .size(px(20.0))
                    .rounded(px(999.0))
                    .bg(rgba(0x10121699))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::StarFill)
                            .xsmall()
                            .text_color(rgba(0xf59e0bff)),
                    ),
            );
        }
        card = card.child(status_pills);
    }

    let mut details = div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(48.0))
        .px(px(8.0))
        .bg(gpui_kit::linear_gradient(
            180.0,
            gpui_kit::linear_color_stop(rgba(0x090b1000), 0.0),
            gpui_kit::linear_color_stop(rgba(0x090b10e6), 1.0),
        ))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .opacity(0.0)
        .group_hover("wallpaper-card", |style| style.opacity(1.0));

    let mut metadata = div().flex().flex_col().min_w_0().gap(px(1.0)).child(
        div()
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgba(0xf8fafae8))
            .truncate()
            .child(dims),
    );
    if let Some(author) = item.author_name.clone() {
        let provider = match item.provider_id.as_str() {
            "pexels" => "Pexels",
            "unsplash" => "Unsplash",
            _ => item.provider_id.as_str(),
        };
        let attribution = format!("Photo by {author} · {provider}");
        metadata = metadata.child(
            div()
                .id(SharedString::from(format!("attr-{id_key}")))
                .text_size(px(10.0))
                .text_color(rgba(0xf8fafab8))
                .truncate()
                .test_support()
                .aria_label(attribution.clone())
                .child(attribution),
        );
    }

    let apply = div()
        .id(apply_id)
        .role(Role::Button)
        .test_support()
        .aria_label("设为壁纸")
        .h(px(24.0))
        .px(px(9.0))
        .rounded(px(999.0))
        .bg(rgba(0xffffffff))
        .hover(|style| style.bg(rgba(0xe5e7ebff)))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgba(0x18181bff))
        .tooltip(ui_tooltip("设为壁纸"))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.on_click_apply_item(item_for_apply.clone(), cx);
        }))
        .child(Icon::default().path("icons/monitor.svg").xsmall())
        .child("应用");

    let download_action = div()
        .id(SharedString::from(format!("download-{id_key}")))
        .role(Role::Button)
        .test_support()
        .aria_label(if is_downloading {
            "正在下载图片"
        } else {
            "下载原图"
        })
        .size(px(24.0))
        .rounded(px(999.0))
        .bg(rgba(0x26303bcc))
        .hover(|style| style.bg(rgba(0x3f4c5cf2)))
        .opacity(if is_downloading { 0.55 } else { 1.0 })
        .flex()
        .items_center()
        .justify_center()
        .tooltip(ui_tooltip(if is_downloading {
            "正在下载"
        } else {
            "下载原图"
        }))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            if !is_downloading {
                this.download_wallpaper(item_for_download.clone(), cx);
            }
        }))
        .child(
            Icon::default()
                .path(if is_downloading {
                    "icons/loader.svg"
                } else {
                    "icons/download.svg"
                })
                .xsmall()
                .text_color(rgba(0xf8fafaff)),
        );

    let fav_action = div()
        .id(fav_id)
        .role(Role::Button)
        .test_support()
        .aria_label(if is_fav { "取消收藏" } else { "收藏" })
        .size(px(24.0))
        .rounded(px(999.0))
        .bg(rgba(0x26303bcc))
        .hover(|style| style.bg(rgba(0x3f4c5cf2)))
        .flex()
        .items_center()
        .justify_center()
        .tooltip(ui_tooltip(if is_fav { "取消收藏" } else { "收藏" }))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.toggle_favorite_item(item_for_fav.clone(), cx);
        }))
        .child(
            Icon::new(if is_fav {
                IconName::StarFill
            } else {
                IconName::Star
            })
            .xsmall()
            .text_color(if is_fav {
                rgba(0xf59e0bff)
            } else {
                rgba(0xf8fafaff)
            }),
        );

    let ban_action = div()
        .id(ban_id)
        .role(Role::Button)
        .test_support()
        .aria_label("拉黑壁纸")
        .size(px(24.0))
        .rounded(px(999.0))
        .bg(rgba(0x26303bcc))
        .hover(|style| style.bg(rgba(0x7f1d1de6)))
        .flex()
        .items_center()
        .justify_center()
        .tooltip(ui_tooltip("拉黑"))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.blacklist_item(&key_for_ban, cx);
        }))
        .child(
            Icon::new(IconName::Ban)
                .xsmall()
                .text_color(rgba(0xf8fafaff)),
        );

    let lock_action = div()
        .id(SharedString::from(format!("lockscreen-{id_key}")))
        .role(Role::Button)
        .test_support()
        .aria_label(if is_lock_applying {
            "正在设置锁屏"
        } else {
            "设为锁屏"
        })
        .size(px(24.0))
        .rounded(px(999.0))
        .bg(rgba(0x26303bcc))
        .when(!is_lock_applying, |d| {
            d.hover(|style| style.bg(rgba(0x3f4c5cf2)))
        })
        .opacity(if is_lock_applying { 0.55 } else { 1.0 })
        .flex()
        .items_center()
        .justify_center()
        .tooltip(ui_tooltip(if is_lock_applying {
            "正在设置锁屏"
        } else {
            "设为锁屏"
        }))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            if !is_lock_applying {
                this.apply_lock_screen_item(item_for_lock.clone(), cx);
            }
        }))
        .child(
            Icon::default()
                .path(if is_lock_applying {
                    "icons/loader.svg"
                } else {
                    "icons/lock.svg"
                })
                .xsmall()
                .text_color(rgba(0xf8fafaff)),
        );

    let mut actions = div()
        .flex()
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .child(apply)
        .child(lock_action)
        .child(download_action)
        .child(fav_action)
        .child(ban_action);
    let source_url = (!item.page_url.is_empty())
        .then(|| item.page_url.clone())
        .or_else(|| item.author_url.clone());
    if let Some(url) = source_url {
        actions = actions.child(
            div()
                .id(SharedString::from(format!("source-{id_key}")))
                .role(Role::Button)
                .test_support()
                .aria_label("查看出处")
                .size(px(24.0))
                .rounded(px(999.0))
                .bg(rgba(0x26303bcc))
                .hover(|style| style.bg(rgba(0x3f4c5cf2)))
                .flex()
                .items_center()
                .justify_center()
                .tooltip(ui_tooltip("查看出处"))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_attribution_url(&url, cx);
                }))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgba(0xf8fafaff))
                        .child("↗"),
                ),
        );
    }

    details = details.child(metadata).child(actions);
    card = card.child(details);
    card.into_any_element()
}

fn render_empty_state(
    view: &MainWindow,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let muted_fg = tokens.muted;
    let fg = tokens.text;
    let cfg = view.config_snapshot();
    let has_search = !view.active_search_term().trim().is_empty();
    let filter_count = view.tab_filters.active_count(
        view.active_tab,
        view.wallhaven_sorting == app_domain::WallhavenSorting::Toplist,
    );
    let missing_api_key = (view.active_tab == NavTab::Pexels
        && cfg.pexels_api_key.trim().is_empty())
        || (view.active_tab == NavTab::Unsplash && cfg.unsplash_access_key.trim().is_empty());
    let is_filtered = (has_search || filter_count > 0) && !missing_api_key;
    let (title, desc, action_label, action_tab, clear_filters) = if is_filtered {
        (
            "未找到匹配的壁纸",
            "当前搜索词或筛选条件下没有匹配结果，可尝试放宽或重置条件",
            Some("清空筛选与搜索"),
            None,
            true,
        )
    } else {
        match view.active_tab {
            NavTab::Bing => (
                "暂无 Bing 壁纸",
                "可调整搜索关键词、切换其他年份或月份，或检查网络与代理设置后重试",
                Some("重新加载"),
                None,
                false,
            ),
            NavTab::Wallhaven => (
                "未找到匹配的壁纸",
                "可以尝试更换搜索关键词、关闭屏幕筛选或检查代理设置",
                Some("重新加载"),
                None,
                false,
            ),
            NavTab::Pexels => (
                "尚未加载 Pexels 壁纸",
                "请先在设置中填写个人 Pexels API Key",
                Some("前往设置填写 Key"),
                Some(NavTab::Settings),
                false,
            ),
            NavTab::Unsplash => (
                "尚未加载 Unsplash 壁纸",
                "请先在设置中填写个人 Unsplash Access Key",
                Some("前往设置填写 Key"),
                Some(NavTab::Settings),
                false,
            ),
            NavTab::Konachan => (
                "未找到匹配的 Konachan 壁纸",
                "可尝试放宽分辨率或方向筛选，或使用英文标签重新搜索",
                Some("重新加载"),
                None,
                false,
            ),
            NavTab::Local => (
                "尚未添加本地壁纸",
                "前往设置添加本地壁纸目录，自动按分辨率筛选图片",
                Some("前往设置添加目录"),
                Some(NavTab::Settings),
                false,
            ),
            NavTab::Favorites => (
                "收藏夹还是空的",
                "浏览图库时点击「收藏」即可保存到这里",
                Some("浏览 Bing"),
                Some(NavTab::Bing),
                false,
            ),
            NavTab::History => (
                "暂无应用历史",
                "应用过壁纸后，最近 50 条记录会保留在这里以便快速回退",
                Some("浏览 Bing"),
                Some(NavTab::Bing),
                false,
            ),
            NavTab::Settings => ("", "", None, None, false),
        }
    };

    div()
        .id("gallery-empty-state")
        .flex_1()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
        .test_support()
        .aria_label(title)
        .child(
            div()
                .size(px(40.0))
                .rounded(px(999.0))
                .bg(tokens.segment_track)
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(IconName::Info).small().text_color(muted_fg)),
        )
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .child(title),
        )
        .child(div().text_sm().text_color(muted_fg).child(desc))
        .when_some(action_label, |d, label| {
            d.child(
                div()
                    .id("empty-action-btn")
                    .role(Role::Button)
                    .test_support()
                    .aria_label(label)
                    .h(px(32.0))
                    .px_4()
                    .rounded(px(999.0))
                    .bg(tokens.primary_bg)
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.primary_fg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if clear_filters {
                            this.clear_search_and_filters(window, cx);
                        } else if let Some(tab) = action_tab {
                            this.switch_tab_with_window(tab, window, cx);
                        } else {
                            this.reload_active_tab(cx);
                        }
                    }))
                    .child(label),
            )
        })
        .into_any_element()
}

trait FluentWhenExt: Sized {
    fn when(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }

    fn when_some<T>(self, opt: Option<T>, f: impl FnOnce(Self, T) -> Self) -> Self {
        if let Some(v) = opt { f(self, v) } else { self }
    }
}

impl<T> FluentWhenExt for T {}
