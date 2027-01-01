use gpui_kit::Context;
use gpui_kit::InteractiveElement as _;
use gpui_kit::IntoElement;
use gpui_kit::ParentElement as _;
use gpui_kit::Role;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::Styled as _;
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Icon;
use gpui_kit::component::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::div;

use crate::views::settings::SettingsCategory;

use super::BannerKind;
use super::BannerMessage;
use super::MainWindow;
use super::NavTab;

impl MainWindow {
    pub(super) fn render_banner(
        &self,
        banner: &BannerMessage,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, border, icon) = match banner.kind {
            BannerKind::Error => (
                theme.danger.alpha(0.13),
                theme.danger.alpha(0.40),
                IconName::TriangleAlert,
            ),
            BannerKind::Warning => (
                theme.warning.alpha(0.13),
                theme.warning.alpha(0.40),
                IconName::TriangleAlert,
            ),
            BannerKind::Info => (
                theme.info.alpha(0.13),
                theme.info.alpha(0.40),
                IconName::Info,
            ),
        };
        let fg = theme.foreground;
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
                .accessibility_label("关闭提示")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.clear_banner();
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
            .rounded(crate::views::primitives::rem_px(8.0))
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
}
