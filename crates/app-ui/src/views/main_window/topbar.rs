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
    SegmentedControlStyle, TOPBAR_HEIGHT_PX, focus_ring_visible, rem_px, rem_scale,
    render_segmented_control, shortcut_hint_badge,
};

use super::ArchivePickerKind;
use super::MainWindow;
use super::NavTab;
use super::ui_tooltip;

impl MainWindow {
    fn render_topbar_left(
        &self,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let is_settings = self.active_tab == NavTab::Settings;
        let show_sorting = self.active_tab == NavTab::Wallhaven;
        let show_konachan_sorting = self.active_tab == NavTab::Konachan;
        let show_archive_pager = self.active_tab == NavTab::Bing;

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
            let active = self.cached_config.wallhaven_sorting;
            left = left.child(render_segmented_control(
                WallhavenSorting::ALL
                    .iter()
                    .copied()
                    .map(|s| (s, s.label())),
                |s| active == s,
                SegmentedControlStyle {
                    id_prefix: "toolbar-sort",
                    height_px: 24.0,
                    px_pad: 8.0,
                },
                tokens,
                cx,
                |this, sorting, _, cx| this.set_wallhaven_sorting(sorting, cx),
            ));
        }

        if show_konachan_sorting {
            let active = self.cached_config.konachan_sorting;
            left = left.child(render_segmented_control(
                KonachanSorting::ALL.iter().copied().map(|s| (s, s.label())),
                |s| active == s,
                SegmentedControlStyle {
                    id_prefix: "toolbar-kc-sort",
                    height_px: 24.0,
                    px_pad: 8.0,
                },
                tokens,
                cx,
                |this, sorting, _, cx| this.set_konachan_sorting(sorting, cx),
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
                .child(archive_step_btn(
                    "archive-prev-month",
                    "上一月",
                    "icons/chevron-left.svg",
                    can_prev,
                    -1,
                    tokens,
                    cx,
                ))
                .child(archive_dropdown_btn(
                    "archive-year-btn",
                    ArchivePickerKind::Year,
                    format!("{}年", self.archive_year),
                    year_open,
                    tokens,
                    cx,
                ))
                .child(archive_dropdown_btn(
                    "archive-month-btn",
                    ArchivePickerKind::Month,
                    format!("{}月", self.archive_month),
                    month_open,
                    tokens,
                    cx,
                ))
                .child(archive_step_btn(
                    "archive-next-month",
                    "下一月",
                    "icons/chevron-right.svg",
                    can_next,
                    1,
                    tokens,
                    cx,
                ));
            left = left.child(pager);
        }

        left.into_any_element()
    }

    fn render_topbar_search(
        &self,
        show_kbd_hint: bool,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        if !self.active_tab.supports_search() {
            return None;
        }
        let has_search = !self.controls.search_input.read(cx).value().is_empty();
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
                    Input::new(&self.controls.search_input)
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
                        this.controls.search_input.update(cx, |input, cx| {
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
        Some(search.into_any_element())
    }

    fn render_topbar_actions(
        &self,
        is_dark: bool,
        compact_filter: bool,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let mut quick_actions = div().flex().flex_row().items_center().gap(rem_px(6.0));
        if self.active_tab.supports_filter() {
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
                            this.focus.filter.focus(window, cx);
                        } else {
                            this.focus.main.focus(window, cx);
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

        quick_actions.into_any_element()
    }

    pub(super) fn render_topbar(
        &self,
        is_dark: bool,
        is_maximized: bool,
        window: &Window,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let vp_w = f32::from(window.viewport_size().width);
        let scale = rem_scale(window);
        let show_kbd_hint = vp_w >= 1060.0 * scale;
        let compact_filter = vp_w < 1040.0 * scale;

        let left = self.render_topbar_left(tokens, cx);
        let drag_left = div()
            .flex_1()
            .min_w(rem_px(6.0))
            .h_full()
            .window_control_area(WindowControlArea::Drag);
        let search_center = self.render_topbar_search(show_kbd_hint, tokens, cx);
        let drag_right = div()
            .flex_1()
            .min_w(rem_px(6.0))
            .h_full()
            .window_control_area(WindowControlArea::Drag);
        let quick_actions = self.render_topbar_actions(is_dark, compact_filter, tokens, cx);
        let win_controls = render_window_controls(is_maximized, tokens);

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

fn render_window_controls(is_maximized: bool, tokens: FluentTokens) -> gpui_kit::AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(rem_px(2.0))
        .pl(rem_px(6.0))
        .child(window_control_btn(
            "win-minimize",
            "最小化",
            "icons/window-minimize.svg",
            WindowControlArea::Min,
            false,
            tokens,
            |_, window, _| window.minimize_window(),
        ))
        .child(window_control_btn(
            "win-maximize",
            if is_maximized { "还原" } else { "最大化" },
            if is_maximized {
                "icons/window-restore.svg"
            } else {
                "icons/window-maximize.svg"
            },
            WindowControlArea::Max,
            false,
            tokens,
            |_, window, _| window.zoom_window(),
        ))
        .child(window_control_btn(
            "win-close",
            "关闭",
            "icons/window-close.svg",
            WindowControlArea::Close,
            true,
            tokens,
            |_, window, _| window.remove_window(),
        ))
        .into_any_element()
}

fn archive_step_btn(
    id: &'static str,
    label: &'static str,
    icon_path: &'static str,
    enabled: bool,
    delta: i32,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> BaseButton {
    focus_ring_visible(
        BaseButton::new(id)
            .accessibility_label(label)
            .disabled(!enabled)
            .size(rem_px(24.0))
            .rounded(rem_px(RADIUS_SM_PX))
            .border_1()
            .border_color(transparent_black())
            .opacity(if enabled { 1.0 } else { 0.35 })
            .when(enabled, |d| d.hover(|style| style.bg(tokens.hover)))
            .tooltip(ui_tooltip(label))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.step_archive_month(delta, cx);
            }))
            .child(
                Icon::default()
                    .path(icon_path)
                    .xsmall()
                    .text_color(tokens.text),
            ),
        tokens.ring,
    )
}

fn archive_dropdown_btn(
    id: &'static str,
    kind: ArchivePickerKind,
    label: String,
    open: bool,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> BaseButton {
    focus_ring_visible(
        BaseButton::new(id)
            .accessibility_label(label.clone())
            .selected(open)
            .h(rem_px(24.0))
            .px(rem_px(8.0))
            .rounded(rem_px(RADIUS_SM_PX))
            .bg(if open {
                tokens.segment_active
            } else {
                transparent_black()
            })
            .border_1()
            .border_color(if open {
                tokens.control_border
            } else {
                transparent_black()
            })
            .when(!open, |d| d.hover(|style| style.bg(tokens.hover)))
            .flex()
            .flex_row()
            .items_center()
            .gap(rem_px(2.0))
            .text_size(rem_px(FONT_CAPTION_PX))
            .font_weight(FontWeight::MEDIUM)
            .text_color(tokens.text)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.archive_picker = if this.archive_picker == Some(kind) {
                    None
                } else {
                    Some(kind)
                };
                cx.notify();
            }))
            .child(label)
            .child(
                Icon::default()
                    .path("icons/chevron-down.svg")
                    .xsmall()
                    .text_color(tokens.muted),
            ),
        tokens.ring,
    )
}

fn window_control_btn(
    id: &'static str,
    label: &'static str,
    icon_path: &'static str,
    area: WindowControlArea,
    is_close: bool,
    tokens: FluentTokens,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> BaseButton {
    focus_ring_visible(
        BaseButton::new(id)
            .accessibility_label(label)
            .w(rem_px(32.0))
            .h(rem_px(28.0))
            .rounded(rem_px(RADIUS_SM_PX))
            .border_1()
            .border_color(transparent_black())
            .text_color(tokens.muted)
            .hover(move |style| {
                if is_close {
                    style
                        .bg(tokens.window_close_hover_bg)
                        .text_color(tokens.window_close_hover_fg)
                } else {
                    style.bg(tokens.hover).text_color(tokens.text)
                }
            })
            .flex()
            .items_center()
            .justify_center()
            .window_control_area(area)
            .on_click(on_click)
            .child(Icon::default().path(icon_path).xsmall()),
        tokens.ring,
    )
}
