use app_domain::{
    AppConfig, AspectFilter, CollectionSortMode, ColorSwatch, LocalSortMode, OrientationFilter,
    ResolutionTier, UnsplashOrder, WallhavenTopRange,
};
use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px,
    rgba,
};

use crate::theme::FluentTokens;
use crate::views::main_window::{MainWindow, NavTab, ui_tooltip, ui_tooltip_text};
use crate::views::primitives::popover_card;

use super::section_label;
use super::state::CollectionSourceFilter;

fn filter_pill(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    active: bool,
    tokens: FluentTokens,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    filter_pill_with_tooltip(id, label, active, None, tokens, on_click)
}

fn filter_pill_with_tooltip(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    active: bool,
    tooltip: Option<String>,
    tokens: FluentTokens,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    let label = label.into();
    BaseButton::new(id.into())
        .accessibility_label(label.clone())
        .selected(active)
        .h(crate::views::primitives::rem_px(26.0))
        .px(crate::views::primitives::rem_px(10.0))
        .rounded(crate::views::primitives::rem_px(7.0))
        .bg(if active {
            tokens.primary_bg
        } else {
            tokens.segment_track
        })
        .border_1()
        .border_color(if active {
            tokens.primary_bg
        } else {
            tokens.border
        })
        .when(!active, |d| d.hover(|style| style.bg(tokens.hover)))
        .text_size(crate::views::primitives::rem_px(11.5))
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
        .when_some(tooltip, |d, tip| d.tooltip(ui_tooltip_text(tip)))
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

fn render_pill_group(
    title: &'static str,
    pills: Vec<AnyElement>,
    tokens: FluentTokens,
) -> AnyElement {
    let mut row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(crate::views::primitives::rem_px(5.0));
    for p in pills {
        row = row.child(p);
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(crate::views::primitives::rem_px(6.0))
        .child(section_label(title, tokens))
        .child(row)
        .into_any_element()
}

fn render_color_palette(
    tab: NavTab,
    selected: Option<ColorSwatch>,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> AnyElement {
    let mut row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(crate::views::primitives::rem_px(6.0));
    for swatch in ColorSwatch::ALL {
        let s = *swatch;
        let active = selected == Some(s);
        let fill = rgba(s.preview_rgba());
        row = row.child(
            BaseButton::new(SharedString::from(format!("filter-color-{s:?}")))
                .accessibility_label(s.label())
                .selected(active)
                .size(crate::views::primitives::rem_px(24.0))
                .rounded(px(999.0))
                .border_2()
                .border_color(if active {
                    tokens.primary_bg
                } else {
                    gpui_kit::transparent_black()
                })
                .tooltip(ui_tooltip(s.label()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_color_filter(tab, s, cx);
                }))
                .child(
                    div()
                        .size(crate::views::primitives::rem_px(17.0))
                        .rounded(px(999.0))
                        .bg(fill)
                        .border_1()
                        .border_color(tokens.border),
                ),
        );
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(crate::views::primitives::rem_px(6.0))
        .child(section_label("主色调", tokens))
        .child(row)
        .into_any_element()
}

pub(crate) fn render_filter_popover(
    view: &MainWindow,
    cfg: &AppConfig,
    window: &gpui_kit::Window,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> AnyElement {
    let tab = view.active_tab;
    let f = &view.tab_filters;
    let wh_is_toplist = view.wallhaven_sorting == app_domain::WallhavenSorting::Toplist;
    let active_count = f.active_count(tab, wh_is_toplist);
    let scale = crate::views::primitives::rem_scale(window);
    let max_body_h = (f32::from(window.viewport_size().height) - 128.0 * scale).max(160.0 * scale);

    let mut body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(crate::views::primitives::rem_px(12.0));
    match tab {
        NavTab::Bing => {
            body = body.child(
                div()
                    .text_size(crate::views::primitives::rem_px(12.0))
                    .text_color(tokens.muted)
                    .child("Bing 搜索仅匹配当前所选年月（支持空格多词组合）。如需浏览更多壁纸，请点击左上角年份/月份切换。"),
            );
        }
        NavTab::Wallhaven => {
            let res_pills = ResolutionTier::ALL
                .iter()
                .map(|tier| {
                    let t = *tier;
                    filter_pill(
                        format!("filter-res-{t:?}"),
                        t.label(),
                        f.wh_resolution == t,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_resolution_filter(tab, t, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("分辨率", res_pills, tokens));

            let aspect_pills = AspectFilter::ALL
                .iter()
                .map(|aspect| {
                    let a = *aspect;
                    filter_pill(
                        format!("filter-aspect-{a:?}"),
                        a.label(),
                        f.wh_aspect == a,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_wh_aspect_filter(a, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("屏幕比例", aspect_pills, tokens));

            let cat_bytes = f.wh_categories.as_bytes();
            let cat_pills = [(0usize, "常规"), (1usize, "动漫"), (2usize, "人物")]
                .into_iter()
                .map(|(bit, label)| {
                    let active = cat_bytes.get(bit).copied() == Some(b'1');
                    filter_pill(
                        format!("filter-cat-{bit}"),
                        label,
                        active,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.toggle_wh_category_bit(bit, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("分类", cat_pills, tokens));

            if wh_is_toplist {
                let tr_pills = WallhavenTopRange::ALL
                    .iter()
                    .map(|tr| {
                        let range = *tr;
                        filter_pill(
                            format!("filter-toprange-{range:?}"),
                            range.label(),
                            f.wh_top_range == range,
                            tokens,
                            cx.listener(move |this, _, _, cx| this.set_wh_top_range(range, cx)),
                        )
                    })
                    .collect();
                body = body.child(render_pill_group("榜单时间", tr_pills, tokens));
            }

            body = body.child(render_color_palette(tab, f.wh_color, tokens, cx));
        }
        NavTab::Pexels => {
            let res_pills = ResolutionTier::ALL
                .iter()
                .map(|tier| {
                    let t = *tier;
                    filter_pill(
                        format!("filter-res-{t:?}"),
                        t.label(),
                        f.px_resolution == t,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_resolution_filter(tab, t, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("分辨率", res_pills, tokens));

            let ori_pills = OrientationFilter::ALL
                .iter()
                .map(|ori| {
                    let o = *ori;
                    filter_pill(
                        format!("filter-ori-{o:?}"),
                        o.label(),
                        f.px_orientation == o,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_orientation_filter(tab, o, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("方向", ori_pills, tokens));
            body = body.child(render_color_palette(tab, f.px_color, tokens, cx));
        }
        NavTab::Unsplash => {
            let res_pills = ResolutionTier::ALL
                .iter()
                .map(|tier| {
                    let t = *tier;
                    filter_pill(
                        format!("filter-res-{t:?}"),
                        t.label(),
                        f.us_resolution == t,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_resolution_filter(tab, t, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("分辨率", res_pills, tokens));

            let ori_pills = OrientationFilter::ALL
                .iter()
                .map(|ori| {
                    let o = *ori;
                    filter_pill(
                        format!("filter-ori-{o:?}"),
                        o.label(),
                        f.us_orientation == o,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_orientation_filter(tab, o, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("方向", ori_pills, tokens));

            let order_pills = UnsplashOrder::ALL
                .iter()
                .map(|order| {
                    let o = *order;
                    filter_pill(
                        format!("filter-us-order-{o:?}"),
                        o.label(),
                        f.us_order == o,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_unsplash_order(o, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("排序", order_pills, tokens));
            body = body.child(render_color_palette(tab, f.us_color, tokens, cx));
        }
        NavTab::Konachan => {
            let res_pills = ResolutionTier::ALL
                .iter()
                .map(|tier| {
                    let t = *tier;
                    filter_pill(
                        format!("filter-res-{t:?}"),
                        t.label(),
                        f.kc_resolution == t,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_resolution_filter(tab, t, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("分辨率", res_pills, tokens));

            let ori_pills = OrientationFilter::ALL
                .iter()
                .map(|ori| {
                    let o = *ori;
                    filter_pill(
                        format!("filter-ori-{o:?}"),
                        o.label(),
                        f.kc_orientation == o,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_orientation_filter(tab, o, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("方向", ori_pills, tokens));
            body = body.child(div().text_size(crate::views::primitives::rem_px(11.0)).text_color(tokens.muted).child(
                "来源：konachan.net（已严格锁定全年龄 rating:safe，搜索支持最多 2 个英文标签）",
            ));
        }
        NavTab::Local => {
            let res_pills = ResolutionTier::ALL
                .iter()
                .map(|tier| {
                    let t = *tier;
                    filter_pill(
                        format!("filter-res-{t:?}"),
                        t.label(),
                        f.local_resolution == t,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_resolution_filter(tab, t, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("分辨率", res_pills, tokens));

            let ori_pills = OrientationFilter::ALL
                .iter()
                .map(|ori| {
                    let o = *ori;
                    filter_pill(
                        format!("filter-ori-{o:?}"),
                        o.label(),
                        f.local_orientation == o,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_orientation_filter(tab, o, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("方向", ori_pills, tokens));

            let folders = cfg.local_folder_paths.clone();
            if folders.len() > 1 {
                let mut folder_pills = vec![filter_pill(
                    "filter-local-dir-all",
                    "全部",
                    f.local_folder.is_none(),
                    tokens,
                    cx.listener(|this, _, _, cx| this.set_local_folder_filter(None, cx)),
                )];
                for folder in folders {
                    let name = folder
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("目录")
                        .to_string();
                    let tip = folder.display().to_string();
                    let id = format!("filter-local-dir-{}", app_core::stable_hash_hex(&tip));
                    let active = f.local_folder.as_ref() == Some(&folder);
                    folder_pills.push(filter_pill_with_tooltip(
                        id,
                        name,
                        active,
                        Some(tip),
                        tokens,
                        cx.listener(move |this, _, _, cx| {
                            this.set_local_folder_filter(Some(folder.clone()), cx);
                        }),
                    ));
                }
                body = body.child(render_pill_group("目录", folder_pills, tokens));
            }

            let sort_pills = LocalSortMode::ALL
                .iter()
                .map(|mode| {
                    let m = *mode;
                    filter_pill(
                        format!("filter-local-sort-{m:?}"),
                        m.label(),
                        f.local_sort == m,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_local_sort_mode(m, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("排序", sort_pills, tokens));
        }
        NavTab::Favorites | NavTab::History => {
            let (cur_source, cur_res, cur_sort) = if tab == NavTab::Favorites {
                (f.fav_source, f.fav_resolution, f.fav_sort)
            } else {
                (f.hist_source, f.hist_resolution, f.hist_sort)
            };

            let src_pills = CollectionSourceFilter::ALL
                .iter()
                .map(|src| {
                    let s = *src;
                    filter_pill(
                        format!("filter-col-src-{s:?}"),
                        s.label(),
                        cur_source == s,
                        tokens,
                        cx.listener(move |this, _, _, cx| {
                            this.set_collection_source_filter(tab, s, cx)
                        }),
                    )
                })
                .collect();
            body = body.child(render_pill_group("图源", src_pills, tokens));

            let res_pills = ResolutionTier::COLLECTION_ALL
                .iter()
                .map(|tier| {
                    let t = *tier;
                    filter_pill(
                        format!("filter-res-{t:?}"),
                        t.label(),
                        cur_res == t,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_resolution_filter(tab, t, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("分辨率", res_pills, tokens));

            let sort_pills = CollectionSortMode::ALL
                .iter()
                .map(|mode| {
                    let m = *mode;
                    filter_pill(
                        format!("filter-col-sort-{m:?}"),
                        m.label(),
                        cur_sort == m,
                        tokens,
                        cx.listener(move |this, _, _, cx| {
                            this.set_collection_sort_mode(tab, m, cx)
                        }),
                    )
                })
                .collect();
            body = body.child(render_pill_group("排序", sort_pills, tokens));
        }
        NavTab::Settings => {}
    }

    let mut header = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(crate::views::primitives::rem_px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.text)
                .child("筛选"),
        );
    if active_count > 0 {
        header = header.child(
            BaseButton::new("filter-popover-reset-btn")
                .accessibility_label("重置筛选")
                .px(crate::views::primitives::rem_px(8.0))
                .py(crate::views::primitives::rem_px(3.0))
                .rounded(crate::views::primitives::rem_px(6.0))
                .hover(|style| style.bg(tokens.hover))
                .text_size(crate::views::primitives::rem_px(11.5))
                .text_color(tokens.muted)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.reset_tab_filters(tab, cx);
                }))
                .child("重置"),
        );
    }

    div()
        .id("filter-popover-layer")
        .absolute()
        .top(crate::views::primitives::rem_px(46.0))
        .left_0()
        .right_0()
        .bottom_0()
        .on_click(cx.listener(|this, _, _, cx| {
            this.filter_popover_open = false;
            cx.notify();
        }))
        .child(
            div()
                .id("filter-popover-panel")
                .role(Role::Dialog)
                .test_support()
                .aria_label("筛选条件")
                .track_focus(&view.filter_focus)
                .absolute()
                .top(px(0.0))
                .right(crate::views::primitives::rem_px(14.0))
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                }))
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
                            .w(crate::views::primitives::rem_px(320.0))
                            .p(crate::views::primitives::rem_px(14.0))
                            .flex()
                            .flex_col()
                            .gap(crate::views::primitives::rem_px(12.0))
                            .child(header)
                            .child(
                                div()
                                    .w_full()
                                    .max_h(px(max_body_h))
                                    .overflow_y_scrollbar()
                                    .id("filter-popover-body")
                                    .pr(crate::views::primitives::rem_px(2.0))
                                    .child(body),
                            ),
                        "filter-popover-enter",
                    ),
                ),
        )
        .into_any_element()
}
