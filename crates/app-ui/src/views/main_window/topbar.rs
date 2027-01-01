use app_core::BING_ARCHIVE_MIN_YM;
use app_domain::KonachanSorting;
use app_domain::WallhavenSorting;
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
use gpui_kit::Window;
use gpui_kit::WindowControlArea;
use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::Icon;
use gpui_kit::component::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::Input;
use gpui_kit::div;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::px;
use gpui_kit::transparent_black;

use crate::theme::FluentTokens;
use crate::views::primitives::{
    FONT_BODY_PX, FONT_CAPTION_PX, FONT_TITLE_PX, RADIUS_FULL_PX, RADIUS_MD_PX, RADIUS_SM_PX,
    SegmentButtonProps, TOPBAR_HEIGHT_PX, focus_ring_visible, rem_px, rem_scale, segmented_button,
    segmented_container, shortcut_hint_badge,
};

use super::ArchivePickerKind;
use super::MainWindow;
use super::NavTab;
use super::ui_tooltip;

impl MainWindow {
    pub(super) fn render_topbar(
        &self,
        is_dark: bool,
        is_maximized: bool,
        window: &Window,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_settings = self.active_tab == NavTab::Settings;
        let show_sorting = self.active_tab == NavTab::Wallhaven;
        let show_konachan_sorting = self.active_tab == NavTab::Konachan;
        let show_archive_pager = self.active_tab == NavTab::Bing;
        let show_search = self.active_tab.supports_search();
        let show_filter = self.active_tab.supports_filter();
        let vp_w = f32::from(window.viewport_size().width);
        let scale = rem_scale(window);
        let show_kbd_hint = vp_w >= 1060.0 * scale;
        let compact_filter = vp_w < 1040.0 * scale;

        let mut left = div()
            .h_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(rem_px(10.0));

        if self.sidebar_collapsed {
            left = left.child(focus_ring_visible(
                BaseButton::new("sidebar-expand-btn")
                    .accessibility_label("展开侧栏")
                    .size(rem_px(30.0))
                    .rounded(px(RADIUS_FULL_PX))
                    .bg(tokens.segment_track)
                    .border_1()
                    .border_color(transparent_black())
                    .hover(|style| style.bg(tokens.hover))
                    .tooltip(ui_tooltip("展开侧栏"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_sidebar(cx);
                    }))
                    .child(
                        Icon::default()
                            .path("icons/panel-left.svg")
                            .small()
                            .text_color(tokens.muted),
                    ),
                tokens.ring,
            ));
        }

        // Settings renders the single visible `active-tab-title` heading in its rail.
        if !is_settings {
            left = left.child(
                div()
                    .id("active-tab-title")
                    .role(Role::Heading)
                    .test_support()
                    .aria_label(self.active_tab.label())
                    .text_size(rem_px(FONT_TITLE_PX))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.text)
                    .child(self.active_tab.label()),
            );
        }

        if show_sorting {
            left = left.child(render_sort_segments(
                WallhavenSorting::ALL,
                self.cached_config.wallhaven_sorting,
                "toolbar-sort",
                WallhavenSorting::label,
                tokens,
                cx,
                |this, sorting, cx| this.set_wallhaven_sorting(sorting, cx),
            ));
        }

        if show_konachan_sorting {
            left = left.child(render_sort_segments(
                KonachanSorting::ALL,
                self.cached_config.konachan_sorting,
                "toolbar-kc-sort",
                KonachanSorting::label,
                tokens,
                cx,
                |this, sorting, cx| this.set_konachan_sorting(sorting, cx),
            ));
        }

        if show_archive_pager {
            let max_ym = current_year_month();
            let cur_ym = (self.archive_year, self.archive_month);
            let can_prev = cur_ym > BING_ARCHIVE_MIN_YM;
            let can_next = cur_ym < max_ym;
            let year_open = self.archive_picker == Some(ArchivePickerKind::Year);
            let month_open = self.archive_picker == Some(ArchivePickerKind::Month);

            // Height = 28px = 2px top padding + 24px controls + 2px bottom padding (no overflow).
            let pager = div()
                .id("archive-ym-pager")
                .h(rem_px(28.0))
                .p(rem_px(2.0))
                .rounded(rem_px(RADIUS_MD_PX))
                .bg(tokens.segment_track)
                .border_1()
                .border_color(tokens.border)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(1.0))
                .child(focus_ring_visible(
                    BaseButton::new("archive-prev-month")
                        .accessibility_label("上一月")
                        .disabled(!can_prev)
                        .size(rem_px(24.0))
                        .rounded(rem_px(RADIUS_SM_PX))
                        .border_1()
                        .border_color(transparent_black())
                        .opacity(if can_prev { 1.0 } else { 0.35 })
                        .when(can_prev, |d| d.hover(|style| style.bg(tokens.hover)))
                        .tooltip(ui_tooltip("上一月"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.step_archive_month(-1, cx);
                        }))
                        .child(
                            Icon::default()
                                .path("icons/chevron-left.svg")
                                .xsmall()
                                .text_color(tokens.text),
                        ),
                    tokens.ring,
                ))
                .child(focus_ring_visible(
                    BaseButton::new("archive-year-btn")
                        .accessibility_label(format!("{}年", self.archive_year))
                        .selected(year_open)
                        .h(rem_px(24.0))
                        .px(rem_px(8.0))
                        .rounded(rem_px(RADIUS_SM_PX))
                        .bg(if year_open {
                            tokens.segment_active
                        } else {
                            transparent_black()
                        })
                        .border_1()
                        .border_color(if year_open {
                            tokens.control_border
                        } else {
                            transparent_black()
                        })
                        .when(!year_open, |d| d.hover(|style| style.bg(tokens.hover)))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(rem_px(2.0))
                        .text_size(rem_px(FONT_CAPTION_PX))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tokens.text)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.archive_picker =
                                if this.archive_picker == Some(ArchivePickerKind::Year) {
                                    None
                                } else {
                                    Some(ArchivePickerKind::Year)
                                };
                            cx.notify();
                        }))
                        .child(format!("{}年", self.archive_year))
                        .child(
                            Icon::default()
                                .path("icons/chevron-down.svg")
                                .xsmall()
                                .text_color(tokens.muted),
                        ),
                    tokens.ring,
                ))
                .child(focus_ring_visible(
                    BaseButton::new("archive-month-btn")
                        .accessibility_label(format!("{}月", self.archive_month))
                        .selected(month_open)
                        .h(rem_px(24.0))
                        .px(rem_px(8.0))
                        .rounded(rem_px(RADIUS_SM_PX))
                        .bg(if month_open {
                            tokens.segment_active
                        } else {
                            transparent_black()
                        })
                        .border_1()
                        .border_color(if month_open {
                            tokens.control_border
                        } else {
                            transparent_black()
                        })
                        .when(!month_open, |d| d.hover(|style| style.bg(tokens.hover)))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(rem_px(2.0))
                        .text_size(rem_px(FONT_CAPTION_PX))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tokens.text)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.archive_picker =
                                if this.archive_picker == Some(ArchivePickerKind::Month) {
                                    None
                                } else {
                                    Some(ArchivePickerKind::Month)
                                };
                            cx.notify();
                        }))
                        .child(format!("{}月", self.archive_month))
                        .child(
                            Icon::default()
                                .path("icons/chevron-down.svg")
                                .xsmall()
                                .text_color(tokens.muted),
                        ),
                    tokens.ring,
                ))
                .child(focus_ring_visible(
                    BaseButton::new("archive-next-month")
                        .accessibility_label("下一月")
                        .disabled(!can_next)
                        .size(rem_px(24.0))
                        .rounded(rem_px(RADIUS_SM_PX))
                        .border_1()
                        .border_color(transparent_black())
                        .opacity(if can_next { 1.0 } else { 0.35 })
                        .when(can_next, |d| d.hover(|style| style.bg(tokens.hover)))
                        .tooltip(ui_tooltip("下一月"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.step_archive_month(1, cx);
                        }))
                        .child(
                            Icon::default()
                                .path("icons/chevron-right.svg")
                                .xsmall()
                                .text_color(tokens.text),
                        ),
                    tokens.ring,
                ));
            left = left.child(pager);
        }

        let drag_left = div()
            .flex_1()
            .min_w(rem_px(6.0))
            .h_full()
            .window_control_area(WindowControlArea::Drag);

        let search_center = if show_search {
            let has_search = !self.search_input.read(cx).value().is_empty();
            let mut search = div()
                .h(rem_px(32.0))
                .flex_1()
                .min_w(rem_px(110.0))
                .max_w(rem_px(280.0))
                .px(rem_px(10.0))
                .rounded(rem_px(RADIUS_MD_PX))
                .bg(tokens.segment_track)
                .border_1()
                .border_color(tokens.control_border)
                .flex()
                .flex_row()
                .items_center()
                .gap(rem_px(6.0))
                .child(Icon::new(IconName::Search).small().text_color(tokens.muted))
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&self.search_input)
                            .appearance(false)
                            .xsmall()
                            .aria_label("搜索壁纸"),
                    ),
                );
            if has_search {
                search = search.child(focus_ring_visible(
                    BaseButton::new("toolbar-search-clear")
                        .accessibility_label("清空搜索")
                        .size(rem_px(22.0))
                        .rounded(px(RADIUS_FULL_PX))
                        .border_1()
                        .border_color(transparent_black())
                        .hover(|style| style.bg(tokens.hover))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.search_terms.remove(&this.active_tab);
                            this.search_input.update(cx, |input, cx| {
                                input.set_value("", window, cx);
                            });
                            this.reload_active_tab(cx);
                        }))
                        .child(Icon::new(IconName::Close).xsmall().text_color(tokens.muted)),
                    tokens.ring,
                ));
            } else if show_kbd_hint {
                search = search.child(shortcut_hint_badge("Ctrl K", tokens));
            }
            Some(search)
        } else {
            None
        };

        let drag_right = div()
            .flex_1()
            .min_w(rem_px(6.0))
            .h_full()
            .window_control_area(WindowControlArea::Drag);

        let mut quick_actions = div().flex().flex_row().items_center().gap(rem_px(6.0));
        if show_filter {
            let wh_is_toplist = self.cached_config.wallhaven_sorting == WallhavenSorting::Toplist;
            let active_count = self
                .tab_filters
                .active_count(self.active_tab, wh_is_toplist);
            let open = self.filter_popover_open;
            let highlighted = open || active_count > 0;
            let mut filter_btn = focus_ring_visible(
                BaseButton::new("toolbar-filter-btn")
                    .accessibility_label(if active_count > 0 {
                        format!("筛选，已启用 {active_count} 项")
                    } else {
                        "筛选".to_string()
                    })
                    .selected(open)
                    .h(rem_px(30.0))
                    .px(rem_px(if compact_filter && active_count == 0 {
                        8.0
                    } else {
                        10.0
                    }))
                    .rounded(rem_px(RADIUS_MD_PX))
                    .bg(if highlighted {
                        tokens.primary_bg
                    } else {
                        tokens.segment_track
                    })
                    .border_1()
                    .border_color(if highlighted {
                        tokens.primary_bg
                    } else {
                        tokens.control_border
                    })
                    .when(!highlighted, |d| d.hover(|style| style.bg(tokens.hover)))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(rem_px(5.0))
                    .text_size(rem_px(FONT_CAPTION_PX))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if highlighted {
                        tokens.primary_fg
                    } else {
                        tokens.text
                    })
                    .when(compact_filter, |b| b.tooltip(ui_tooltip("筛选与排序")))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.search_suggest_open = false;
                        this.archive_picker = None;
                        this.filter_popover_open = !this.filter_popover_open;
                        if this.filter_popover_open {
                            this.filter_focus.focus(window, cx);
                        } else {
                            this.main_focus.focus(window, cx);
                        }
                        cx.notify();
                    }))
                    .child(
                        Icon::default()
                            .path("icons/sliders.svg")
                            .xsmall()
                            .text_color(if highlighted {
                                tokens.primary_fg
                            } else {
                                tokens.text
                            }),
                    )
                    .when(!compact_filter, |b| b.child("筛选")),
                tokens.ring,
            );
            if active_count > 0 {
                filter_btn = filter_btn.child(
                    div()
                        .px(rem_px(5.0))
                        .py(px(1.0))
                        .rounded(px(RADIUS_FULL_PX))
                        .bg(tokens.primary_fg.alpha(0.16))
                        .text_size(rem_px(FONT_CAPTION_PX))
                        .font_weight(FontWeight::MEDIUM)
                        .child(active_count.to_string()),
                );
            }
            quick_actions = quick_actions.child(filter_btn);
        }

        quick_actions = quick_actions.child(focus_ring_visible(
            BaseButton::new("topbar-theme-toggle")
                .accessibility_label(if is_dark {
                    "切换到浅色模式"
                } else {
                    "切换到深色模式"
                })
                .size(rem_px(30.0))
                .rounded(rem_px(RADIUS_MD_PX))
                .bg(tokens.segment_track)
                .border_1()
                .border_color(transparent_black())
                .hover(|style| style.bg(tokens.hover))
                .tooltip(ui_tooltip(if is_dark {
                    "切换浅色模式"
                } else {
                    "切换深色模式"
                }))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_light_dark_theme(window, cx);
                }))
                .child(
                    Icon::default()
                        .path(if is_dark {
                            "icons/sun.svg"
                        } else {
                            "icons/moon.svg"
                        })
                        .small()
                        .text_color(tokens.text),
                ),
            tokens.ring,
        ));

        if self.active_tab.is_feed() {
            quick_actions = quick_actions.child(focus_ring_visible(
                BaseButton::new("toolbar-refresh")
                    .accessibility_label("刷新")
                    .size(rem_px(30.0))
                    .rounded(rem_px(RADIUS_MD_PX))
                    .bg(tokens.segment_track)
                    .border_1()
                    .border_color(transparent_black())
                    .hover(|style| style.bg(tokens.hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reload_active_tab(cx);
                    }))
                    .child(
                        Icon::new(IconName::RefreshCw)
                            .small()
                            .text_color(tokens.text),
                    ),
                tokens.ring,
            ));
        }

        let win_controls = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(rem_px(2.0))
            .pl(rem_px(6.0))
            .child(focus_ring_visible(
                BaseButton::new("win-minimize")
                    .accessibility_label("最小化")
                    .w(rem_px(32.0))
                    .h(rem_px(28.0))
                    .rounded(rem_px(RADIUS_SM_PX))
                    .border_1()
                    .border_color(transparent_black())
                    .text_color(tokens.muted)
                    .hover(|style| style.bg(tokens.hover).text_color(tokens.text))
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Min)
                    .on_click(|_, window, _| window.minimize_window())
                    .child(Icon::default().path("icons/window-minimize.svg").xsmall()),
                tokens.ring,
            ))
            .child(focus_ring_visible(
                BaseButton::new("win-maximize")
                    .accessibility_label(if is_maximized { "还原" } else { "最大化" })
                    .w(rem_px(32.0))
                    .h(rem_px(28.0))
                    .rounded(rem_px(RADIUS_SM_PX))
                    .border_1()
                    .border_color(transparent_black())
                    .text_color(tokens.muted)
                    .hover(|style| style.bg(tokens.hover).text_color(tokens.text))
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Max)
                    .on_click(|_, window, _| window.zoom_window())
                    .child(
                        Icon::default()
                            .path(if is_maximized {
                                "icons/window-restore.svg"
                            } else {
                                "icons/window-maximize.svg"
                            })
                            .xsmall(),
                    ),
                tokens.ring,
            ))
            .child(focus_ring_visible(
                BaseButton::new("win-close")
                    .accessibility_label("关闭")
                    .w(rem_px(32.0))
                    .h(rem_px(28.0))
                    .rounded(rem_px(RADIUS_SM_PX))
                    .border_1()
                    .border_color(transparent_black())
                    .text_color(tokens.muted)
                    .hover(|style| {
                        style
                            .bg(tokens.window_close_hover_bg)
                            .text_color(tokens.window_close_hover_fg)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Close)
                    .on_click(|_, window, _| window.remove_window())
                    .child(Icon::default().path("icons/window-close.svg").xsmall()),
                tokens.ring,
            ));

        let mut bar = div()
            .id("app-topbar")
            .w_full()
            .h(rem_px(TOPBAR_HEIGHT_PX))
            .pl_4()
            .pr_2()
            .text_size(rem_px(FONT_BODY_PX))
            .flex()
            .flex_row()
            .items_center()
            .child(left)
            .child(drag_left);
        if let Some(search) = search_center {
            bar = bar.child(search);
        }
        bar.child(drag_right)
            .child(quick_actions)
            .child(win_controls)
    }
}

fn render_sort_segments<T: Copy + std::fmt::Debug + PartialEq + 'static>(
    items: &'static [T],
    active_item: T,
    id_prefix: &'static str,
    label_of: impl Fn(T) -> &'static str,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
    on_select: impl Fn(&mut MainWindow, T, &mut Context<MainWindow>) + Copy + 'static,
) -> gpui_kit::Div {
    let total = items.len();
    let mut segments = segmented_container(tokens);
    for (idx, item) in items.iter().enumerate() {
        let value = *item;
        let active = active_item == value;
        let label = label_of(value);
        segments = segments.child(segmented_button(
            SegmentButtonProps {
                id: SharedString::from(format!("{id_prefix}-{value:?}")).into(),
                label,
                active,
                idx,
                total,
                height_px: 24.0,
                px_pad: 8.0,
            },
            tokens,
            cx.listener(move |this, _, _, cx| {
                on_select(this, value, cx);
            }),
        ));
    }
    segments
}
