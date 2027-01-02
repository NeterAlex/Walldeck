use std::rc::Rc;

use app_core::WallpaperItem;
use app_platform::{MonitorInfo, WallpaperTarget};
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::{
    Context, FocusHandle, InteractiveElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div,
};

use crate::views::main_window::MainWindow;
use crate::views::primitives::{FONT_BODY_SM_PX, FONT_TITLE_PX, RADIUS_LG_PX, rem_px, rem_scale};

pub fn render_monitor_picker(
    item: &Rc<WallpaperItem>,
    monitors: &[MonitorInfo],
    focus: &FocusHandle,
    window: &gpui_kit::Window,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let bg = cx.theme().background;
    let border = cx.theme().input;
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;

    let mut target_buttons = div().flex().flex_col().gap_2();

    let item_all = Rc::clone(item);
    target_buttons = target_buttons.child(
        Button::new("picker-target-all")
            .primary()
            .w_full()
            .label("设为全部屏幕")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.confirm_monitor_target(item_all.as_ref().clone(), WallpaperTarget::All, cx);
            })),
    );

    for m in monitors {
        let item_mon = Rc::clone(item);
        let mon_id = m.id.clone();
        let label = format!(
            "设为显示器 {}（{} × {}{}）",
            m.index,
            m.width,
            m.height,
            if m.is_primary { " · 主屏" } else { "" }
        );
        let btn_id = SharedString::from(format!("picker-target-monitor-{}", m.id));
        target_buttons = target_buttons.child(
            Button::new(btn_id)
                .outline()
                .w_full()
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.confirm_monitor_target(
                        item_mon.as_ref().clone(),
                        WallpaperTarget::Monitor(mon_id.clone()),
                        cx,
                    );
                })),
        );
    }

    let item_span = Rc::clone(item);
    target_buttons = target_buttons.child(
        Button::new("picker-target-span")
            .outline()
            .w_full()
            .label("跨屏拼接")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.confirm_monitor_target(item_span.as_ref().clone(), WallpaperTarget::Span, cx);
            })),
    );

    div()
        .id("monitor-picker-overlay-host")
        .role(Role::Dialog)
        .test_support()
        .aria_label("选择应用屏幕")
        .absolute()
        .inset_0()
        .bg(crate::theme::overlay_palette().modal_backdrop)
        .occlude()
        .track_focus(focus)
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(|this, _, _, cx| {
            this.cancel_monitor_picker(cx);
        }))
        .child(
            gpui_kit::base::animation::EffectTransition::new(
                crate::views::primitives::MOTION_OVERLAY_ENTER,
            )
            .fade(0.2, 1.0)
            .slide_y(gpui_kit::px(8.0 * rem_scale(window)), gpui_kit::px(0.0))
            .apply(
                div()
                    .id("monitor-picker-card")
                    .relative()
                    .w(rem_px(380.0))
                    .p_5()
                    .rounded(rem_px(RADIUS_LG_PX))
                    .bg(bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .text_size(rem_px(FONT_TITLE_PX))
                            .text_color(fg)
                            .child("选择应用屏幕"),
                    )
                    .child(
                        div()
                            .text_size(rem_px(FONT_BODY_SM_PX))
                            .text_color(muted_fg)
                            .child(format!("{} · {}", item.title, item.dimensions_label())),
                    )
                    .child(target_buttons)
                    .child(
                        div().pt_1().flex().justify_end().child(
                            Button::new("picker-cancel")
                                .ghost()
                                .small()
                                .label("取消")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_monitor_picker(cx);
                                })),
                        ),
                    ),
                "monitor-picker-card-enter",
            ),
        )
        .focus_trap("monitor-picker-overlay", focus)
        .into_any_element()
}
