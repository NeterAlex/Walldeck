use app_core::SidebarSummary;
use app_domain::RotationInterval;
use app_domain::WindowBackdropMode;
use gpui_kit::Context;
use gpui_kit::FontWeight;
use gpui_kit::InteractiveElement as _;
use gpui_kit::IntoElement;
use gpui_kit::ObjectFit;
use gpui_kit::ParentElement as _;
use gpui_kit::Role;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::Styled as _;
use gpui_kit::StyledImage as _;
use gpui_kit::TestSupportExt as _;
use gpui_kit::WindowControlArea;
use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::Icon;
use gpui_kit::component::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::div;
use gpui_kit::img;
use gpui_kit::px;
use gpui_kit::transparent_black;

use crate::app_shell::AppCommand;
use crate::theme::FluentTokens;
use crate::theme::sidebar_bg_with_backdrop;
use crate::views::primitives::FONT_BODY_PX;
use crate::views::primitives::FONT_BODY_SM_PX;
use crate::views::primitives::FONT_CAPTION_PX;
use crate::views::primitives::RADIUS_FULL_PX;
use crate::views::primitives::RADIUS_LG_PX;
use crate::views::primitives::RADIUS_MD_PX;
use crate::views::primitives::RADIUS_SM_PX;
use crate::views::primitives::SIDEBAR_WIDTH_PX;
use crate::views::primitives::TOPBAR_HEIGHT_PX;
use crate::views::primitives::external_link_button;
use crate::views::primitives::focus_ring_visible;
use crate::views::primitives::numeric_text;
use crate::views::primitives::provider_label_or;
use crate::views::primitives::rem_px;

use super::MainWindow;
use super::NavTab;
use super::ui_tooltip;
use super::ui_tooltip_text;

impl MainWindow {
    pub(super) fn render_sidebar(
        &self,
        backdrop: WindowBackdropMode,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let sidebar_bg = sidebar_bg_with_backdrop(tokens.sidebar, backdrop);
        let summary = &self.cached_sidebar_summary;
        let fav_count = summary.favorites_count;
        let hist_count = summary.history_count;

        let brand_header = div()
            .w_full()
            .h(rem_px(TOPBAR_HEIGHT_PX))
            .px_3()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        img("brand/walldeck-32.png")
                            .size(rem_px(22.0))
                            .rounded(rem_px(RADIUS_SM_PX))
                            .object_fit(ObjectFit::Cover),
                    )
                    .child(
                        div()
                            .text_size(rem_px(FONT_BODY_PX))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text)
                            .child("Walldeck"),
                    ),
            )
            .child(focus_ring_visible(
                BaseButton::new("sidebar-collapse-btn")
                    .accessibility_label("收起侧栏")
                    .size(rem_px(28.0))
                    .rounded(rem_px(RADIUS_SM_PX))
                    .border_1()
                    .border_color(transparent_black())
                    .hover(|style| style.bg(tokens.hover))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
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

        let mut online = div().flex().flex_col().gap(rem_px(2.0)).child(
            div()
                .px(rem_px(10.0))
                .pb(rem_px(3.0))
                .text_size(rem_px(FONT_CAPTION_PX))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tokens.muted)
                .child("在线图源"),
        );
        for tab in [
            NavTab::Bing,
            NavTab::Wallhaven,
            NavTab::Pexels,
            NavTab::Unsplash,
            NavTab::Konachan,
        ] {
            online = online.child(self.render_nav_item(tab, None, tokens, cx));
        }

        let mut personal = div().flex().flex_col().gap(rem_px(2.0)).child(
            div()
                .px(rem_px(10.0))
                .pb(rem_px(3.0))
                .text_size(rem_px(FONT_CAPTION_PX))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tokens.muted)
                .child("个人"),
        );
        personal = personal
            .child(self.render_nav_item(NavTab::Local, None, tokens, cx))
            .child(self.render_nav_item(
                NavTab::Favorites,
                (fav_count > 0).then_some(fav_count),
                tokens,
                cx,
            ))
            .child(self.render_nav_item(
                NavTab::History,
                (hist_count > 0).then_some(hist_count),
                tokens,
                cx,
            ));

        div()
            .id("app-sidebar")
            .w(rem_px(SIDEBAR_WIDTH_PX))
            .h_full()
            .flex_none()
            .bg(sidebar_bg)
            .flex()
            .flex_col()
            .child(brand_header)
            .child(
                div()
                    .flex_1()
                    .px(rem_px(10.0))
                    .pt_1()
                    .pb_2()
                    .flex()
                    .flex_col()
                    .gap(rem_px(14.0))
                    .child(online)
                    .child(personal)
                    .child(div().flex_1())
                    .child(self.render_current_card(summary, tokens, cx))
                    .child(self.render_nav_item(NavTab::Settings, None, tokens, cx)),
            )
    }

    fn render_nav_item(
        &self,
        tab: NavTab,
        badge_count: Option<usize>,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.active_tab == tab;
        let icon_color = if active { tokens.text } else { tokens.muted };
        let tab_for_click = tab;

        let nav_aria = match badge_count {
            Some(count) => format!("{}，{count} 项", tab.label()),
            None => tab.label().to_string(),
        };
        let mut row = focus_ring_visible(
            BaseButton::new(tab.id_str())
                .role(Role::Tab)
                .accessibility_label(nav_aria)
                .selected(active)
                .w_full()
                .h(rem_px(34.0))
                .px(rem_px(10.0))
                .rounded(rem_px(RADIUS_MD_PX))
                .bg(if active {
                    tokens.segment_active
                } else {
                    transparent_black()
                })
                .border_1()
                .border_color(if active {
                    tokens.control_border
                } else {
                    transparent_black()
                })
                .hover(|style| {
                    if active {
                        style
                    } else {
                        style.bg(tokens.hover)
                    }
                })
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(rem_px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(rem_px(9.0))
                        .min_w_0()
                        .child(
                            Icon::default()
                                .path(tab.icon_path())
                                .small()
                                .text_color(icon_color),
                        )
                        .child(
                            div()
                                .text_size(rem_px(FONT_BODY_SM_PX))
                                .font_weight(if active {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if active { tokens.text } else { tokens.muted })
                                .truncate()
                                .child(tab.label()),
                        ),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.switch_tab_with_window(tab_for_click, window, cx);
                })),
            tokens.ring,
        );

        if let Some(count) = badge_count {
            row = row.child(
                numeric_text(count.to_string(), cx)
                    .text_size(rem_px(FONT_CAPTION_PX))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.muted),
            );
        }

        row
    }

    fn render_current_card(
        &self,
        summary: &SidebarSummary,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (source_label, source_link, thumb_path) =
            if let Some(provider_id) = summary.current_provider_id.as_deref() {
                let label = provider_label_or(provider_id, "当前壁纸");
                let thumb = summary
                    .current_key
                    .as_deref()
                    .and_then(|key| self.thumb_paths.get(key))
                    .cloned();
                (
                    label.to_string(),
                    summary.current_source_link.clone(),
                    thumb,
                )
            } else {
                ("尚未应用壁纸".to_string(), None, None)
            };
        let paused = summary.rotation_paused;
        let rotation_label = if !summary.rotation_enabled {
            "关"
        } else if paused {
            "暂停"
        } else {
            match summary.rotation_interval {
                RotationInterval::Min15 => "15m",
                RotationInterval::Min30 => "30m",
                RotationInterval::Hour1 => "1h",
                RotationInterval::Hour4 => "4h",
                RotationInterval::Daily => "24h",
            }
        };

        let thumb_el = if let Some(path) = thumb_path {
            div()
                .size(rem_px(26.0))
                .rounded(rem_px(RADIUS_SM_PX))
                .overflow_hidden()
                .flex_none()
                .child(
                    img(path)
                        .image_cache(&self.l1_cache)
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
        } else {
            div()
                .size(rem_px(26.0))
                .rounded(rem_px(RADIUS_SM_PX))
                .bg(tokens.segment_track)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::default()
                        .path("icons/image.svg")
                        .xsmall()
                        .text_color(tokens.muted),
                )
        };

        let mut header = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(rem_px(6.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(rem_px(7.0))
                    .flex_1()
                    .min_w_0()
                    .child(thumb_el)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child({
                                let mut row = div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(rem_px(4.0))
                                    .child(
                                        div()
                                            .text_size(rem_px(FONT_CAPTION_PX))
                                            .text_color(tokens.muted)
                                            .child("当前壁纸"),
                                    );
                                if let Some(lock_title) = summary.lock_screen_title.as_deref() {
                                    let lock_tip = format!("当前锁屏：{lock_title}");
                                    row = row.child(
                                        div()
                                            .id("sidebar-lockscreen-indicator")
                                            .role(Role::Image)
                                            .test_support()
                                            .aria_label(lock_tip.clone())
                                            .tooltip(ui_tooltip_text(lock_tip))
                                            .child(
                                                Icon::default()
                                                    .path("icons/lock.svg")
                                                    .xsmall()
                                                    .text_color(tokens.muted),
                                            ),
                                    );
                                }
                                row
                            })
                            .child(
                                div()
                                    .text_size(rem_px(FONT_CAPTION_PX))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text)
                                    .truncate()
                                    .child(source_label),
                            ),
                    ),
            );
        if let Some(url) = source_link {
            let main_window = cx.entity().downgrade();
            header = header.child(
                external_link_button(
                    "status-attribution-link",
                    "查看出处",
                    url,
                    tokens.ring,
                    move |target, _, _, cx| {
                        let _ = main_window.update(cx, |this, cx| {
                            this.open_attribution_url(target, cx);
                        });
                    },
                )
                .size(rem_px(26.0))
                .rounded(rem_px(RADIUS_SM_PX))
                .hover(|style| style.bg(tokens.hover))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .tooltip(ui_tooltip("查看出处"))
                .child(
                    Icon::default()
                        .path("icons/external-link.svg")
                        .xsmall()
                        .text_color(tokens.muted),
                ),
            );
        }

        let controls = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(rem_px(4.0))
            .child(focus_ring_visible(
                BaseButton::new("status-rotation-toggle")
                    .accessibility_label(if paused {
                        "恢复自动轮换"
                    } else if summary.rotation_enabled {
                        "关闭自动轮换"
                    } else {
                        "开启自动轮换"
                    })
                    .h(rem_px(26.0))
                    .px(rem_px(8.0))
                    .rounded(px(RADIUS_FULL_PX))
                    .bg(tokens.segment_track)
                    .border_1()
                    .border_color(tokens.control_border)
                    .hover(|style| style.bg(tokens.hover))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(rem_px(4.0))
                    .text_size(rem_px(FONT_CAPTION_PX))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.text)
                    .tooltip(ui_tooltip("切换自动轮换"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let cfg = this.config_snapshot();
                        let paused = this.service.is_rotation_paused();
                        if paused {
                            this.notify_controller(AppCommand::TogglePause);
                            if !cfg.rotation_enabled {
                                this.set_rotation_enabled(true, cx);
                            }
                        } else {
                            this.set_rotation_enabled(!cfg.rotation_enabled, cx);
                        }
                    }))
                    .child(
                        Icon::default()
                            .path("icons/clock.svg")
                            .xsmall()
                            .text_color(tokens.muted),
                    )
                    .child(rotation_label),
                tokens.ring,
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(rem_px(2.0))
                    .child(focus_ring_visible(
                        BaseButton::new("toolbar-prev")
                            .accessibility_label("上一张壁纸")
                            .size(rem_px(26.0))
                            .rounded(px(RADIUS_FULL_PX))
                            .border_1()
                            .border_color(transparent_black())
                            .hover(|style| style.bg(tokens.hover))
                            .tooltip(ui_tooltip("上一张 (Ctrl+Alt+Shift+P)"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.notify_controller(AppCommand::PrevWallpaper);
                                cx.notify();
                            }))
                            .child(
                                Icon::new(IconName::ChevronLeft)
                                    .xsmall()
                                    .text_color(tokens.muted),
                            ),
                        tokens.ring,
                    ))
                    .child(focus_ring_visible(
                        BaseButton::new("toolbar-next")
                            .accessibility_label("下一张壁纸")
                            .size(rem_px(26.0))
                            .rounded(px(RADIUS_FULL_PX))
                            .border_1()
                            .border_color(transparent_black())
                            .hover(|style| style.bg(tokens.hover))
                            .tooltip(ui_tooltip("下一张 (Ctrl+Alt+Shift+N)"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.notify_controller(AppCommand::NextWallpaper);
                                cx.notify();
                            }))
                            .child(
                                Icon::new(IconName::ChevronRight)
                                    .xsmall()
                                    .text_color(tokens.muted),
                            ),
                        tokens.ring,
                    )),
            );

        // Concentric radii: outer 12px - 6px padding = inner 6px thumbnail.
        div()
            .id("sidebar-current-card")
            .w_full()
            .p(rem_px(6.0))
            .rounded(rem_px(RADIUS_LG_PX))
            .bg(tokens.surface)
            .border_1()
            .border_color(tokens.border)
            .flex()
            .flex_col()
            .gap(rem_px(6.0))
            .child(header)
            .child(controls)
    }
}
