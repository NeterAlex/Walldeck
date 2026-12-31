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
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Icon;
use gpui_kit::component::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::Input;
use gpui_kit::div;
use gpui_kit::px;
use gpui_kit::rgba;

use crate::theme::FluentTokens;
use crate::views::settings::SettingsCategory;

use super::ArchivePickerKind;
use super::BannerKind;
use super::BannerMessage;
use super::MainWhenExt as _;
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
        let show_kbd_hint = f32::from(window.viewport_size().width) >= 1060.0;

        let mut left = div()
            .h_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0));

        if self.sidebar_collapsed {
            left = left.child(
                div()
                    .id("sidebar-expand-btn")
                    .role(Role::Button)
                    .test_support()
                    .aria_label("展开侧栏")
                    .size(px(30.0))
                    .rounded(px(999.0))
                    .bg(tokens.segment_track)
                    .hover(|style| style.bg(tokens.hover))
                    .flex()
                    .items_center()
                    .justify_center()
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
            );
        }

        // Always keep exactly one `active-tab-title` heading node across all views.
        if is_settings {
            left = left.child(
                div()
                    .id("active-tab-title")
                    .role(Role::Heading)
                    .test_support()
                    .aria_label(self.active_tab.label())
                    .absolute()
                    .size(px(1.0))
                    .opacity(0.0),
            );
        } else {
            left = left.child(
                div()
                    .id("active-tab-title")
                    .role(Role::Heading)
                    .test_support()
                    .aria_label(self.active_tab.label())
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.text)
                    .child(self.active_tab.label()),
            );
        }

        if show_sorting {
            let mut segments = div()
                .h(px(28.0))
                .p(px(2.0))
                .rounded(px(999.0))
                .bg(tokens.segment_track)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(1.0));
            for s in WallhavenSorting::ALL {
                let sorting = *s;
                let active = self.wallhaven_sorting == sorting;
                let label = match sorting {
                    WallhavenSorting::Toplist => "榜单",
                    WallhavenSorting::Hot => "热门",
                    WallhavenSorting::DateAdded => "最新",
                    WallhavenSorting::Random => "随机",
                };
                segments = segments.child(
                    div()
                        .id(SharedString::from(format!("toolbar-sort-{sorting:?}")))
                        .role(Role::Button)
                        .test_support()
                        .aria_label(label)
                        .h(px(24.0))
                        .px(px(7.0))
                        .rounded(px(999.0))
                        .bg(if active {
                            tokens.segment_active
                        } else {
                            rgba(0x00000000).into()
                        })
                        .border_1()
                        .border_color(if active {
                            tokens.border
                        } else {
                            rgba(0x00000000).into()
                        })
                        .text_size(px(11.5))
                        .font_weight(if active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if active { tokens.text } else { tokens.muted })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_wallhaven_sorting(sorting, cx);
                        })),
                );
            }
            left = left.child(segments);
        }

        if show_konachan_sorting {
            let mut segments = div()
                .h(px(28.0))
                .p(px(2.0))
                .rounded(px(999.0))
                .bg(tokens.segment_track)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(1.0));
            for s in KonachanSorting::ALL {
                let sorting = *s;
                let active = self.konachan_sorting == sorting;
                let label = sorting.label();
                segments = segments.child(
                    div()
                        .id(SharedString::from(format!("toolbar-kc-sort-{sorting:?}")))
                        .role(Role::Button)
                        .test_support()
                        .aria_label(label)
                        .h(px(24.0))
                        .px(px(7.0))
                        .rounded(px(999.0))
                        .bg(if active {
                            tokens.segment_active
                        } else {
                            rgba(0x00000000).into()
                        })
                        .border_1()
                        .border_color(if active {
                            tokens.border
                        } else {
                            rgba(0x00000000).into()
                        })
                        .text_size(px(11.5))
                        .font_weight(if active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if active { tokens.text } else { tokens.muted })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_konachan_sorting(sorting, cx);
                        })),
                );
            }
            left = left.child(segments);
        }

        if show_archive_pager {
            let max_ym = current_year_month();
            let cur_ym = (self.archive_year, self.archive_month);
            let can_prev = cur_ym > BING_ARCHIVE_MIN_YM;
            let can_next = cur_ym < max_ym;
            let year_open = self.archive_picker == Some(ArchivePickerKind::Year);
            let month_open = self.archive_picker == Some(ArchivePickerKind::Month);

            let pager = div()
                .id("archive-ym-pager")
                .h(px(28.0))
                .p(px(2.0))
                .rounded(px(999.0))
                .bg(tokens.segment_track)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(1.0))
                .child(
                    div()
                        .id("archive-prev-month")
                        .role(Role::Button)
                        .test_support()
                        .aria_label("上一月")
                        .size(px(24.0))
                        .rounded(px(999.0))
                        .opacity(if can_prev { 1.0 } else { 0.35 })
                        .when(can_prev, |d| d.hover(|style| style.bg(tokens.hover)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .tooltip(ui_tooltip("上一月"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if can_prev {
                                this.step_archive_month(-1, cx);
                            }
                        }))
                        .child(
                            Icon::default()
                                .path("icons/chevron-left.svg")
                                .xsmall()
                                .text_color(tokens.text),
                        ),
                )
                .child(
                    div()
                        .id("archive-year-btn")
                        .role(Role::Button)
                        .test_support()
                        .aria_label(format!("{}年", self.archive_year))
                        .h(px(24.0))
                        .px(px(8.0))
                        .rounded(px(999.0))
                        .bg(if year_open {
                            tokens.segment_active
                        } else {
                            rgba(0x00000000).into()
                        })
                        .border_1()
                        .border_color(if year_open {
                            tokens.border
                        } else {
                            rgba(0x00000000).into()
                        })
                        .when(!year_open, |d| d.hover(|style| style.bg(tokens.hover)))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(2.0))
                        .text_size(px(11.5))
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
                )
                .child(
                    div()
                        .id("archive-month-btn")
                        .role(Role::Button)
                        .test_support()
                        .aria_label(format!("{}月", self.archive_month))
                        .h(px(24.0))
                        .px(px(8.0))
                        .rounded(px(999.0))
                        .bg(if month_open {
                            tokens.segment_active
                        } else {
                            rgba(0x00000000).into()
                        })
                        .border_1()
                        .border_color(if month_open {
                            tokens.border
                        } else {
                            rgba(0x00000000).into()
                        })
                        .when(!month_open, |d| d.hover(|style| style.bg(tokens.hover)))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(2.0))
                        .text_size(px(11.5))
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
                )
                .child(
                    div()
                        .id("archive-next-month")
                        .role(Role::Button)
                        .test_support()
                        .aria_label("下一月")
                        .size(px(24.0))
                        .rounded(px(999.0))
                        .opacity(if can_next { 1.0 } else { 0.35 })
                        .when(can_next, |d| d.hover(|style| style.bg(tokens.hover)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .tooltip(ui_tooltip("下一月"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if can_next {
                                this.step_archive_month(1, cx);
                            }
                        }))
                        .child(
                            Icon::default()
                                .path("icons/chevron-right.svg")
                                .xsmall()
                                .text_color(tokens.text),
                        ),
                );
            left = left.child(pager);
        }

        let drag_left = div()
            .flex_1()
            .min_w(px(6.0))
            .h_full()
            .window_control_area(WindowControlArea::Drag);

        let search_center = if show_search {
            let has_search = !self.search_input.read(cx).value().is_empty();
            let mut search = div()
                .h(px(32.0))
                .flex_1()
                .min_w(px(110.0))
                .max_w(px(280.0))
                .px(px(10.0))
                .rounded(px(999.0))
                .bg(tokens.segment_track)
                .border_1()
                .border_color(tokens.border)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(Icon::new(IconName::Search).small().text_color(tokens.muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&self.search_input).appearance(false).xsmall()),
                );
            if has_search {
                search = search.child(
                    div()
                        .id("toolbar-search-clear")
                        .role(Role::Button)
                        .test_support()
                        .aria_label("清空搜索")
                        .size(px(20.0))
                        .rounded(px(999.0))
                        .hover(|style| style.bg(tokens.hover))
                        .flex()
                        .items_center()
                        .justify_center()
                        .tooltip(ui_tooltip("清空搜索"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.search_terms.remove(&this.active_tab);
                            this.search_input.update(cx, |input, cx| {
                                input.set_value("", window, cx);
                            });
                            this.reload_active_tab(cx);
                        }))
                        .child(Icon::new(IconName::Close).xsmall().text_color(tokens.muted)),
                );
            } else if show_kbd_hint {
                search = search.child(
                    div()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .bg(tokens.surface)
                        .text_size(px(10.0))
                        .text_color(tokens.muted)
                        .child("Ctrl K"),
                );
            }
            Some(search)
        } else {
            None
        };

        let drag_right = div()
            .flex_1()
            .min_w(px(6.0))
            .h_full()
            .window_control_area(WindowControlArea::Drag);

        let mut quick_actions = div().flex().flex_row().items_center().gap(px(6.0));
        if show_filter {
            let wh_is_toplist = self.wallhaven_sorting == WallhavenSorting::Toplist;
            let active_count = self
                .tab_filters
                .active_count(self.active_tab, wh_is_toplist);
            let open = self.filter_popover_open;
            let highlighted = open || active_count > 0;
            let mut filter_btn = div()
                .id("toolbar-filter-btn")
                .role(Role::Button)
                .test_support()
                .aria_label(if active_count > 0 {
                    format!("筛选，已启用 {active_count} 项")
                } else {
                    "筛选".to_string()
                })
                .h(px(30.0))
                .px(px(10.0))
                .rounded(px(999.0))
                .bg(if highlighted {
                    tokens.primary_bg
                } else {
                    tokens.segment_track
                })
                .border_1()
                .border_color(if highlighted {
                    tokens.primary_bg
                } else {
                    tokens.border
                })
                .when(!highlighted, |d| d.hover(|style| style.bg(tokens.hover)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if highlighted {
                    tokens.primary_fg
                } else {
                    tokens.text
                })
                .tooltip(ui_tooltip("筛选与排序"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.search_suggest_open = false;
                    this.archive_picker = None;
                    this.filter_popover_open = !this.filter_popover_open;
                    if this.filter_popover_open {
                        this.filter_focus.focus(window, cx);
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
                .child("筛选");
            if active_count > 0 {
                filter_btn = filter_btn.child(
                    div()
                        .px(px(5.0))
                        .rounded(px(999.0))
                        .bg(tokens.primary_fg.alpha(0.16))
                        .text_size(px(10.0))
                        .child(active_count.to_string()),
                );
            }
            quick_actions = quick_actions.child(filter_btn);
        }

        quick_actions = quick_actions.child(
            div()
                .id("topbar-theme-toggle")
                .role(Role::Button)
                .test_support()
                .aria_label(if is_dark {
                    "切换到浅色模式"
                } else {
                    "切换到深色模式"
                })
                .size(px(30.0))
                .rounded(px(999.0))
                .bg(tokens.segment_track)
                .hover(|style| style.bg(tokens.hover))
                .flex()
                .items_center()
                .justify_center()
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
        );

        if self.active_tab.is_feed() {
            quick_actions = quick_actions.child(
                div()
                    .id("toolbar-refresh")
                    .role(Role::Button)
                    .test_support()
                    .aria_label("刷新")
                    .size(px(30.0))
                    .rounded(px(999.0))
                    .bg(tokens.segment_track)
                    .hover(|style| style.bg(tokens.hover))
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip(ui_tooltip("刷新"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reload_active_tab(cx);
                    }))
                    .child(
                        Icon::new(IconName::RefreshCw)
                            .small()
                            .text_color(tokens.text),
                    ),
            );
        }

        let win_controls = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .pl(px(6.0))
            .child(
                div()
                    .id("win-minimize")
                    .role(Role::Button)
                    .aria_label("最小化")
                    .w(px(32.0))
                    .h(px(28.0))
                    .rounded(px(7.0))
                    .text_color(tokens.muted)
                    .hover(|style| style.bg(tokens.hover).text_color(tokens.text))
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Min)
                    .child(Icon::default().path("icons/window-minimize.svg").xsmall()),
            )
            .child(
                div()
                    .id("win-maximize")
                    .role(Role::Button)
                    .aria_label(if is_maximized { "还原" } else { "最大化" })
                    .w(px(32.0))
                    .h(px(28.0))
                    .rounded(px(7.0))
                    .text_color(tokens.muted)
                    .hover(|style| style.bg(tokens.hover).text_color(tokens.text))
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Max)
                    .child(
                        Icon::default()
                            .path(if is_maximized {
                                "icons/window-restore.svg"
                            } else {
                                "icons/window-maximize.svg"
                            })
                            .xsmall(),
                    ),
            )
            .child(
                div()
                    .id("win-close")
                    .role(Role::Button)
                    .aria_label("关闭")
                    .w(px(32.0))
                    .h(px(28.0))
                    .rounded(px(7.0))
                    .text_color(tokens.muted)
                    .hover(|style| style.bg(rgba(0xe81123ff)).text_color(rgba(0xffffffff)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Close)
                    .child(Icon::default().path("icons/window-close.svg").xsmall()),
            );

        let mut bar = div()
            .id("app-topbar")
            .w_full()
            .h(px(48.0))
            .pl_4()
            .pr_2()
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

    pub(super) fn render_banner(
        &self,
        banner: &BannerMessage,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (bg, border, icon) = match banner.kind {
            BannerKind::Error => (
                gpui_kit::rgba(0xef444422),
                gpui_kit::rgba(0xef444466),
                IconName::TriangleAlert,
            ),
            BannerKind::Warning => (
                gpui_kit::rgba(0xf59e0b22),
                gpui_kit::rgba(0xf59e0b66),
                IconName::TriangleAlert,
            ),
            BannerKind::Info => (
                gpui_kit::rgba(0x3b82f622),
                gpui_kit::rgba(0x3b82f666),
                IconName::Info,
            ),
        };
        let fg = cx.theme().foreground;
        let mut actions = div().flex().flex_row().items_center().gap_2();
        if banner.show_network_actions {
            actions = actions
                .child(
                    Button::new("banner-retry-btn")
                        .outline()
                        .xsmall()
                        .label("重试")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reload_active_tab(cx);
                        })),
                )
                .child(
                    Button::new("banner-proxy-btn")
                        .outline()
                        .xsmall()
                        .label("配置代理")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_settings_category(SettingsCategory::Network, window, cx);
                        })),
                )
                .child(
                    Button::new("banner-local-btn")
                        .outline()
                        .xsmall()
                        .label("切换本地图库")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.switch_tab_with_window(NavTab::Local, window, cx);
                        })),
                );
        }
        actions = actions.child(
            Button::new("banner-dismiss-btn")
                .ghost()
                .xsmall()
                .icon(IconName::Close)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.banner = None;
                    cx.notify();
                })),
        );

        div()
            .id("status-banner")
            .role(Role::Status)
            .test_support()
            .aria_label(banner.text.clone())
            .w_full()
            .mb_3()
            .px_3()
            .py_2()
            .rounded(px(8.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .flex_1()
                    .min_w_0()
                    .child(Icon::new(icon).small().text_color(fg))
                    .child(
                        div()
                            .text_sm()
                            .text_color(fg)
                            .truncate()
                            .child(banner.text.clone()),
                    ),
            )
            .child(actions)
    }
    pub(super) fn render_archive_picker(
        &self,
        kind: ArchivePickerKind,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let max_ym = current_year_month();
        let left_offset = if self.sidebar_collapsed {
            px(100.0)
        } else {
            px(60.0)
        };

        let mut grid = div().flex().flex_col().gap(px(4.0));
        match kind {
            ArchivePickerKind::Year => {
                let years: Vec<i32> = (BING_ARCHIVE_MIN_YM.0..=max_ym.0).rev().collect();
                for row in years.chunks(4) {
                    let mut row_div = div().flex().flex_row().gap(px(4.0));
                    for &year in row {
                        let active = year == self.archive_year;
                        row_div = row_div.child(
                            div()
                                .id(SharedString::from(format!("archive-pick-year-{year}")))
                                .role(Role::Button)
                                .test_support()
                                .aria_label(format!("{year}年"))
                                .w(px(58.0))
                                .h(px(30.0))
                                .rounded(px(8.0))
                                .bg(if active {
                                    tokens.primary_bg
                                } else {
                                    rgba(0x00000000).into()
                                })
                                .when(!active, |d| d.hover(|style| style.bg(tokens.hover)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.0))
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
                    let mut row_div = div().flex().flex_row().gap(px(4.0));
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
                                .w(px(52.0))
                                .h(px(30.0))
                                .rounded(px(8.0))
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
                                .text_size(px(12.0))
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
                    .absolute()
                    .top(px(46.0))
                    .left(left_offset)
                    .p(px(8.0))
                    .rounded(px(12.0))
                    .bg(tokens.surface)
                    .border_1()
                    .border_color(tokens.border)
                    .shadow_md()
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                    }))
                    .child(grid),
            )
    }
}
