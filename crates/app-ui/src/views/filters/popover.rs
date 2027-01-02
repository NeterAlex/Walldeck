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
use crate::views::primitives::{
    FONT_BODY_SM_PX, FONT_CAPTION_PX, RADIUS_FULL_PX, RADIUS_SM_PX, TOPBAR_HEIGHT_PX,
    focus_ring_visible, popover_card, rem_px,
};

use super::state::CollectionSourceFilter;
use super::{ghost_caption_button, section_label};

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
    focus_ring_visible(
        BaseButton::new(id.into())
            .accessibility_label(label.clone())
            .selected(active)
            .h(rem_px(26.0))
            .px(rem_px(10.0))
            .rounded(rem_px(RADIUS_SM_PX))
            .bg(if active {
                tokens.primary_bg
            } else {
                tokens.segment_track
            })
            .border_1()
            .border_color(if active {
                tokens.primary_bg
            } else {
                tokens.control_border
            })
            .when(!active, |d| d.hover(|style| style.bg(tokens.hover)))
            .text_size(rem_px(FONT_CAPTION_PX))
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
            .child(label),
        tokens.ring,
    )
    .into_any_element()
}

fn render_pill_group(
    title: &'static str,
    pills: impl IntoIterator<Item = AnyElement>,
    tokens: FluentTokens,
) -> AnyElement {
    let mut row = div().flex().flex_row().flex_wrap().gap(rem_px(6.0));
    for p in pills {
        row = row.child(p);
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(rem_px(6.0))
        .child(section_label(title, tokens))
        .child(row)
        .into_any_element()
}

struct EnumPillSpec<T> {
    title: &'static str,
    id_prefix: &'static str,
    label_of: fn(T) -> &'static str,
}

fn render_enum_pills<T: Copy + std::fmt::Debug + 'static>(
    spec: EnumPillSpec<T>,
    items: impl IntoIterator<Item = T>,
    is_active: impl Fn(T) -> bool,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
    on_select: impl Fn(&mut MainWindow, T, &mut Context<MainWindow>) + Copy + 'static,
) -> AnyElement {
    let mut row = div().flex().flex_row().flex_wrap().gap(rem_px(6.0));
    for value in items {
        row = row.child(filter_pill(
            format!("{}-{value:?}", spec.id_prefix),
            (spec.label_of)(value),
            is_active(value),
            tokens,
            cx.listener(move |this, _, _, cx| on_select(this, value, cx)),
        ));
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(rem_px(6.0))
        .child(section_label(spec.title, tokens))
        .child(row)
        .into_any_element()
}

fn render_resolution_group(
    tab: NavTab,
    tiers: &'static [ResolutionTier],
    current: ResolutionTier,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> AnyElement {
    render_enum_pills(
        EnumPillSpec {
            title: "分辨率",
            id_prefix: "filter-res",
            label_of: ResolutionTier::label,
        },
        tiers.iter().copied(),
        |t| t == current,
        tokens,
        cx,
        move |this, t, cx| this.set_resolution_filter(tab, t, cx),
    )
}

fn render_orientation_group(
    tab: NavTab,
    current: OrientationFilter,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> AnyElement {
    render_enum_pills(
        EnumPillSpec {
            title: "方向",
            id_prefix: "filter-ori",
            label_of: OrientationFilter::label,
        },
        OrientationFilter::ALL.iter().copied(),
        |o| o == current,
        tokens,
        cx,
        move |this, o, cx| this.set_orientation_filter(tab, o, cx),
    )
}

fn render_color_palette(
    tab: NavTab,
    selected: Option<ColorSwatch>,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> AnyElement {
    let mut row = div().flex().flex_row().flex_wrap().gap(rem_px(6.0));
    for swatch in ColorSwatch::ALL {
        let s = *swatch;
        let active = selected == Some(s);
        let fill = rgba(s.preview_rgba());
        row = row.child(focus_ring_visible(
            BaseButton::new(SharedString::from(format!("filter-color-{s:?}")))
                .accessibility_label(s.label())
                .selected(active)
                .size(rem_px(24.0))
                .rounded(px(RADIUS_FULL_PX))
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
                        .size(rem_px(17.0))
                        .rounded(px(RADIUS_FULL_PX))
                        .bg(fill)
                        .border_1()
                        .border_color(tokens.control_border),
                ),
            tokens.ring,
        ));
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(rem_px(6.0))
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
    let wh_is_toplist =
        view.cached_config.wallhaven_sorting == app_domain::WallhavenSorting::Toplist;
    let active_count = f.active_count(tab, wh_is_toplist);
    let scale = crate::views::primitives::rem_scale(window);
    let max_body_h = (f32::from(window.viewport_size().height) - 128.0 * scale).max(160.0 * scale);

    let mut body = div().w_full().flex().flex_col().gap(rem_px(12.0));
    match tab {
        NavTab::Bing => {
            body = body.child(
                div()
                    .text_size(rem_px(FONT_CAPTION_PX))
                    .text_color(tokens.muted)
                    .child("Bing 搜索仅匹配当前所选年月（支持空格多词组合）。如需浏览更多壁纸，请点击左上角年份/月份切换。"),
            );
        }
        NavTab::Wallhaven => {
            body = body
                .child(render_resolution_group(
                    tab,
                    ResolutionTier::ALL,
                    f.wh_resolution,
                    tokens,
                    cx,
                ))
                .child(render_enum_pills(
                    EnumPillSpec {
                        title: "屏幕比例",
                        id_prefix: "filter-aspect",
                        label_of: AspectFilter::label,
                    },
                    AspectFilter::ALL.iter().copied(),
                    |a| f.wh_aspect == a,
                    tokens,
                    cx,
                    |this, a, cx| this.set_wh_aspect_filter(a, cx),
                ));

            let cat_pills = [(0usize, "常规"), (1usize, "动漫"), (2usize, "人物")]
                .into_iter()
                .map(|(bit, label)| {
                    let active = (f.wh_categories & (1u8 << bit)) != 0;
                    filter_pill(
                        format!("filter-cat-{bit}"),
                        label,
                        active,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.toggle_wh_category_bit(bit, cx)),
                    )
                });
            body = body.child(render_pill_group("分类", cat_pills, tokens));

            if wh_is_toplist {
                body = body.child(render_enum_pills(
                    EnumPillSpec {
                        title: "榜单时间",
                        id_prefix: "filter-toprange",
                        label_of: WallhavenTopRange::label,
                    },
                    WallhavenTopRange::ALL.iter().copied(),
                    |r| f.wh_top_range == r,
                    tokens,
                    cx,
                    |this, r, cx| this.set_wh_top_range(r, cx),
                ));
            }
            body = body.child(render_color_palette(tab, f.wh_color, tokens, cx));
        }
        NavTab::Pexels => {
            body = body
                .child(render_resolution_group(
                    tab,
                    ResolutionTier::ALL,
                    f.px_resolution,
                    tokens,
                    cx,
                ))
                .child(render_orientation_group(tab, f.px_orientation, tokens, cx))
                .child(render_color_palette(tab, f.px_color, tokens, cx));
        }
        NavTab::Unsplash => {
            body = body
                .child(render_resolution_group(
                    tab,
                    ResolutionTier::ALL,
                    f.us_resolution,
                    tokens,
                    cx,
                ))
                .child(render_orientation_group(tab, f.us_orientation, tokens, cx))
                .child(render_enum_pills(
                    EnumPillSpec {
                        title: "排序",
                        id_prefix: "filter-us-order",
                        label_of: UnsplashOrder::label,
                    },
                    UnsplashOrder::ALL.iter().copied(),
                    |o| f.us_order == o,
                    tokens,
                    cx,
                    |this, o, cx| this.set_unsplash_order(o, cx),
                ))
                .child(render_color_palette(tab, f.us_color, tokens, cx));
        }
        NavTab::Konachan => {
            body = body
                .child(render_resolution_group(
                    tab,
                    ResolutionTier::ALL,
                    f.kc_resolution,
                    tokens,
                    cx,
                ))
                .child(render_orientation_group(tab, f.kc_orientation, tokens, cx))
                .child(div().text_size(rem_px(FONT_CAPTION_PX)).text_color(tokens.muted).child(
                    "来源：konachan.net（已严格锁定全年龄 rating:safe，搜索支持最多 2 个英文标签）",
                ));
        }
        NavTab::Local => {
            body = body
                .child(render_resolution_group(
                    tab,
                    ResolutionTier::ALL,
                    f.local_resolution,
                    tokens,
                    cx,
                ))
                .child(render_orientation_group(
                    tab,
                    f.local_orientation,
                    tokens,
                    cx,
                ));

            if cfg.local_folder_paths.len() > 1 {
                let mut folder_pills = Vec::with_capacity(cfg.local_folder_paths.len() + 1);
                folder_pills.push(filter_pill(
                    "filter-local-dir-all",
                    "全部",
                    f.local_folder.is_none(),
                    tokens,
                    cx.listener(|this, _, _, cx| this.set_local_folder_filter(None, cx)),
                ));
                for folder in &cfg.local_folder_paths {
                    let name = folder
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("目录")
                        .to_string();
                    let tip = folder.display().to_string();
                    let id = format!("filter-local-dir-{}", app_core::stable_hash_hex(&tip));
                    let active = f.local_folder.as_ref() == Some(folder);
                    let folder_for_click = folder.clone();
                    folder_pills.push(filter_pill_with_tooltip(
                        id,
                        name,
                        active,
                        Some(tip),
                        tokens,
                        cx.listener(move |this, _, _, cx| {
                            this.set_local_folder_filter(Some(folder_for_click.clone()), cx);
                        }),
                    ));
                }
                body = body.child(render_pill_group("目录", folder_pills, tokens));
            }

            body = body.child(render_enum_pills(
                EnumPillSpec {
                    title: "排序",
                    id_prefix: "filter-local-sort",
                    label_of: LocalSortMode::label,
                },
                LocalSortMode::ALL.iter().copied(),
                |m| f.local_sort == m,
                tokens,
                cx,
                |this, m, cx| this.set_local_sort_mode(m, cx),
            ));
        }
        NavTab::Favorites | NavTab::History => {
            if let Some(col) = f.collection(tab) {
                body = body
                    .child(render_enum_pills(
                        EnumPillSpec {
                            title: "图源",
                            id_prefix: "filter-col-src",
                            label_of: CollectionSourceFilter::label,
                        },
                        CollectionSourceFilter::ALL.iter().copied(),
                        |s| col.source == s,
                        tokens,
                        cx,
                        move |this, s, cx| this.set_collection_source_filter(tab, s, cx),
                    ))
                    .child(render_resolution_group(
                        tab,
                        ResolutionTier::COLLECTION_ALL,
                        col.resolution,
                        tokens,
                        cx,
                    ))
                    .child(render_enum_pills(
                        EnumPillSpec {
                            title: "排序",
                            id_prefix: "filter-col-sort",
                            label_of: CollectionSortMode::label,
                        },
                        CollectionSortMode::ALL.iter().copied(),
                        |m| col.sort == m,
                        tokens,
                        cx,
                        move |this, m, cx| this.set_collection_sort_mode(tab, m, cx),
                    ));
            }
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
                .text_size(rem_px(FONT_BODY_SM_PX))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.text)
                .child("筛选"),
        );
    if active_count > 0 {
        header = header.child(
            ghost_caption_button(
                "filter-popover-reset-btn",
                "重置",
                "重置筛选",
                RADIUS_SM_PX,
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.reset_tab_filters(tab, cx);
                }),
            )
            .px(rem_px(8.0))
            .py(rem_px(3.0)),
        );
    }

    div()
        .id("filter-popover-layer")
        .absolute()
        .top(rem_px(TOPBAR_HEIGHT_PX))
        .left_0()
        .right_0()
        .bottom_0()
        .on_click(cx.listener(|this, _, window, cx| {
            this.filter_popover_open = false;
            this.main_focus.focus(window, cx);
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
                .right(rem_px(14.0))
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                }))
                .child(
                    gpui_kit::base::animation::EffectTransition::new(
                        crate::views::primitives::MOTION_POPOVER_ENTER,
                    )
                    .fade(0.15, 1.0)
                    .slide_y(px(-6.0 * scale), px(0.0))
                    .apply(
                        popover_card(tokens)
                            .relative()
                            .w(rem_px(320.0))
                            .p(rem_px(14.0))
                            .flex()
                            .flex_col()
                            .gap(rem_px(12.0))
                            .child(header)
                            .child(
                                div()
                                    .w_full()
                                    .max_h(px(max_body_h))
                                    .overflow_y_scrollbar()
                                    .id("filter-popover-body")
                                    .pr(rem_px(2.0))
                                    .child(body),
                            ),
                        "filter-popover-enter",
                    ),
                ),
        )
        .into_any_element()
}
