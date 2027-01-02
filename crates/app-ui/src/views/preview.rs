use std::rc::Rc;

use gpui_kit::base::animation::{EffectTransition, ease_out_cubic};
use gpui_kit::base::{Button as BaseButton, FocusTrapElement as _};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Animation, AnimationExt as _, Context, Hsla, InteractiveElement as _, MouseButton, ObjectFit,
    ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    TestSupportExt as _, div, img, px,
};

use crate::theme::{OverlayPalette, overlay_palette};
use crate::views::main_window::{MainWindow, PreviewState, ui_tooltip};
use crate::views::primitives::{
    FONT_BODY_PX, FONT_CAPTION_PX, MOTION_MEDIA_FADE, MOTION_OVERLAY_ENTER, OverlayButtonProps,
    RADIUS_FULL_PX, RADIUS_LG_PX, RADIUS_MD_PX, RADIUS_SM_PX, external_link_button,
    focus_ring_visible, numeric_text, overlay_icon_button, overlay_pill_button, rem_px, rem_scale,
};

fn preview_badge_pill(label: &'static str, bg: Hsla, border: Hsla, fg: Hsla) -> gpui_kit::Div {
    div()
        .px(rem_px(6.0))
        .py(rem_px(2.0))
        .rounded(rem_px(RADIUS_SM_PX))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(rem_px(FONT_CAPTION_PX))
        .text_color(fg)
        .child(label)
}

struct PreviewNavButtonProps {
    id: &'static str,
    aria_label: &'static str,
    tooltip: &'static str,
    icon: IconName,
    enabled: bool,
    delta: isize,
}

fn render_preview_nav_button(
    props: PreviewNavButtonProps,
    overlay: OverlayPalette,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    focus_ring_visible(
        BaseButton::new(props.id)
            .accessibility_label(props.aria_label)
            .disabled(!props.enabled)
            .size(rem_px(36.0))
            .rounded(px(RADIUS_FULL_PX))
            .bg(overlay.stage_panel)
            .border_1()
            .border_color(overlay.border)
            .opacity(if props.enabled { 1.0 } else { 0.3 })
            .when(props.enabled, |d| {
                d.hover(move |style| style.bg(overlay.nav_hover))
            })
            .tooltip(ui_tooltip(props.tooltip))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.step_preview(props.delta, window, cx);
            }))
            .child(
                Icon::new(props.icon)
                    .small()
                    .text_color(overlay.text_bright),
            ),
        overlay.text_bright,
    )
    .into_any_element()
}

struct BusyActionProps {
    id: &'static str,
    busy: bool,
    idle_label: &'static str,
    busy_label: &'static str,
    busy_aria: &'static str,
    icon_path: &'static str,
}

fn busy_action_button(
    props: BusyActionProps,
    overlay: OverlayPalette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> BaseButton {
    use gpui_kit::IntoElement as _;

    overlay_pill_button(
        props.id,
        if props.busy {
            props.busy_aria
        } else {
            props.idle_label
        },
        props.busy,
        false,
        false,
        on_click,
    )
    .child(if props.busy {
        Spinner::new()
            .xsmall()
            .color(overlay.text_bright)
            .into_any_element()
    } else {
        Icon::default()
            .path(props.icon_path)
            .xsmall()
            .text_color(overlay.text_bright)
            .into_any_element()
    })
    .child(if props.busy {
        props.busy_label
    } else {
        props.idle_label
    })
}

fn render_preview_header(
    view: &MainWindow,
    preview: &PreviewState,
    position: Option<(usize, usize)>,
    scale: f32,
    overlay: OverlayPalette,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let item = &preview.item;
    let is_current = view.is_current(&item.key);
    let is_lock_screen = view.is_lock_screen(&item.key);
    let (index, total) = position.unwrap_or((0, 1));

    let mut title_row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .min_w_0()
        .child(
            div()
                .id("preview-title")
                .test_support()
                .aria_label(preview.title.clone())
                .text_size(rem_px(FONT_BODY_PX))
                .text_color(overlay.text_bright)
                .truncate()
                .child(preview.title.clone()),
        );
    if is_current {
        title_row = title_row.child(preview_badge_pill(
            "当前壁纸",
            overlay.current_bg,
            overlay.current_border,
            overlay.current_fg,
        ));
    }
    if is_lock_screen {
        title_row = title_row.child(
            preview_badge_pill(
                "当前锁屏",
                overlay.lock_bg,
                overlay.lock_border,
                overlay.lock_fg,
            )
            .id("preview-lockscreen-badge")
            .test_support()
            .aria_label("当前锁屏"),
        );
    }

    let mut status_group = div().flex().flex_row().items_center().gap_2();
    if preview.loading_original {
        status_group = status_group.child(
            div()
                .id("preview-loading-badge")
                .px(rem_px(8.0))
                .py(rem_px(3.0))
                .rounded(rem_px(RADIUS_SM_PX))
                .bg(overlay.loading_bg)
                .border_1()
                .border_color(overlay.border_faint)
                .flex()
                .flex_row()
                .items_center()
                .gap(rem_px(5.0))
                .text_size(rem_px(FONT_CAPTION_PX))
                .text_color(overlay.text_soft)
                .child(Spinner::new().xsmall().color(overlay.text_soft))
                .child("正在加载原图…"),
        );
    } else if let Some(err) = &preview.original_error {
        status_group = status_group.child(
            div()
                .id("preview-error-badge")
                .test_support()
                .aria_label(err.clone())
                .px(rem_px(8.0))
                .py(rem_px(3.0))
                .rounded(rem_px(RADIUS_SM_PX))
                .bg(overlay.error_bg)
                .border_1()
                .border_color(overlay.error_border)
                .text_size(rem_px(FONT_CAPTION_PX))
                .text_color(overlay.error_fg)
                .child(err.clone()),
        );
    }
    if total > 1 {
        let counter_label = format!("{} / {}", index + 1, total);
        status_group = status_group.child(
            numeric_text(counter_label.clone(), cx)
                .id("preview-counter")
                .test_support()
                .aria_label(counter_label)
                .text_size(rem_px(FONT_CAPTION_PX))
                .text_color(overlay.text_muted),
        );
    }

    let close_btn = overlay_icon_button(
        OverlayButtonProps {
            id: "preview-close-btn".into(),
            aria_label: "关闭预览".into(),
            size_px: 30.0,
            radius_px: RADIUS_SM_PX,
            tooltip: Some(Box::new(ui_tooltip("关闭 (Esc)"))),
        },
        Icon::default()
            .path("icons/x.svg")
            .small()
            .text_color(overlay.text_bright)
            .into_any_element(),
        cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            this.close_preview(Some(window), cx);
        }),
    );

    let header = div()
        .id("preview-header")
        .relative()
        .w_full()
        .px_4()
        .py_3()
        .rounded(rem_px(RADIUS_LG_PX))
        .bg(overlay.surface)
        .border_1()
        .border_color(overlay.border_subtle)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(rem_px(2.0))
                .flex_1()
                .min_w_0()
                .child(title_row)
                .child(
                    div()
                        .text_size(rem_px(FONT_CAPTION_PX))
                        .text_color(overlay.text_muted_dim)
                        .truncate()
                        .child(preview.meta.clone()),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(status_group)
                .child(close_btn),
        );

    EffectTransition::new(MOTION_OVERLAY_ENTER)
        .fade(0.2, 1.0)
        .slide_y(px(-6.0 * scale), px(0.0))
        .apply(header, "preview-header-enter")
        .into_any_element()
}

fn render_preview_stage(
    view: &MainWindow,
    preview: &PreviewState,
    position: Option<(usize, usize)>,
    overlay: OverlayPalette,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let display_path = preview
        .resolved_original
        .clone()
        .or_else(|| view.thumb_path(&preview.item.key).cloned());
    let (index, total) = position.unwrap_or((0, 1));
    let can_prev = total > 1 && index > 0;
    let can_next = total > 1 && index + 1 < total;

    let prev_btn = render_preview_nav_button(
        PreviewNavButtonProps {
            id: "preview-prev-btn",
            aria_label: "上一张",
            tooltip: "上一张 (←)",
            icon: IconName::ChevronLeft,
            enabled: can_prev,
            delta: -1,
        },
        overlay,
        cx,
    );
    let next_btn = render_preview_nav_button(
        PreviewNavButtonProps {
            id: "preview-next-btn",
            aria_label: "下一张",
            tooltip: "下一张 (→)",
            icon: IconName::ChevronRight,
            enabled: can_next,
            delta: 1,
        },
        overlay,
        cx,
    );

    let image_surface = if let Some(path) = display_path {
        div()
            .id("preview-image-surface")
            .test_support()
            .max_w_full()
            .max_h_full()
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .max_w_full()
                    .max_h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        img(path)
                            .image_cache(&view.preview_cache)
                            .max_w_full()
                            .max_h_full()
                            .rounded(rem_px(RADIUS_MD_PX))
                            .object_fit(ObjectFit::Contain),
                    )
                    .with_animation(
                        if preview.resolved_original.is_some() {
                            preview.fade_orig_id.clone()
                        } else {
                            preview.fade_thumb_id.clone()
                        },
                        Animation::new(MOTION_MEDIA_FADE).with_easing(ease_out_cubic),
                        |el, delta| el.opacity(0.5 + 0.5 * delta),
                    ),
            )
            .into_any_element()
    } else if preview.original_error.is_some() {
        div()
            .id("preview-image-surface")
            .test_support()
            .aria_label("图片加载失败")
            .size(rem_px(240.0))
            .rounded(rem_px(RADIUS_MD_PX))
            .bg(overlay.stage_panel)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(rem_px(8.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                Icon::new(IconName::TriangleAlert)
                    .small()
                    .text_color(overlay.error_icon),
            )
            .child(
                div()
                    .text_size(rem_px(FONT_CAPTION_PX))
                    .text_color(overlay.text_soft)
                    .child("图片加载失败"),
            )
            .into_any_element()
    } else {
        div()
            .id("preview-image-surface")
            .size(rem_px(240.0))
            .rounded(rem_px(RADIUS_MD_PX))
            .bg(overlay.stage_panel)
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(Spinner::new().small().color(overlay.text_muted))
            .into_any_element()
    };

    let stage = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .child(prev_btn)
        .child(
            div()
                .flex_1()
                .h_full()
                .min_w_0()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .child(image_surface),
        )
        .child(next_btn);

    EffectTransition::new(MOTION_OVERLAY_ENTER)
        .fade(0.25, 1.0)
        .apply(stage, "preview-stage-enter")
        .into_any_element()
}

fn render_preview_action_bar(
    view: &MainWindow,
    preview: &PreviewState,
    scale: f32,
    overlay: OverlayPalette,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let item = &preview.item;
    let is_fav = view.is_favorite(&item.key);
    let is_lock_applying = view.service.is_lock_screen_applying();
    let is_downloading = view.is_downloading(&item.key);
    let item_for_apply = Rc::clone(item);
    let item_for_lock = Rc::clone(item);
    let item_for_download = Rc::clone(item);
    let item_for_fav = Rc::clone(item);
    let reveal_path = preview.resolved_original.clone();
    let source_url = preview.source_url.as_ref();

    let mut action_bar = div()
        .id("preview-action-bar")
        .relative()
        .px_3()
        .py_2()
        .rounded(rem_px(RADIUS_LG_PX))
        .bg(overlay.surface_strong)
        .border_1()
        .border_color(overlay.border)
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(
            overlay_pill_button(
                "preview-apply-btn",
                "设为壁纸",
                false,
                false,
                true,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.on_click_apply_item(item_for_apply.as_ref().clone(), cx);
                }),
            )
            .child(Icon::default().path("icons/monitor.svg").xsmall())
            .child("设为壁纸"),
        )
        .child(busy_action_button(
            BusyActionProps {
                id: "preview-lockscreen-btn",
                busy: is_lock_applying,
                idle_label: "设为锁屏",
                busy_label: "设置中…",
                busy_aria: "正在设置锁屏",
                icon_path: "icons/lock.svg",
            },
            overlay,
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.apply_lock_screen_item(item_for_lock.as_ref().clone(), cx);
            }),
        ))
        .child(busy_action_button(
            BusyActionProps {
                id: "preview-download-btn",
                busy: is_downloading,
                idle_label: "下载原图",
                busy_label: "下载中…",
                busy_aria: "正在下载图片",
                icon_path: "icons/download.svg",
            },
            overlay,
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.download_wallpaper(item_for_download.as_ref().clone(), cx);
            }),
        ))
        .child(
            overlay_pill_button(
                "preview-fav-btn",
                if is_fav { "取消收藏" } else { "收藏" },
                false,
                false,
                false,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_favorite_item(item_for_fav.as_ref().clone(), cx);
                }),
            )
            .child(
                Icon::new(if is_fav {
                    IconName::StarFill
                } else {
                    IconName::Star
                })
                .xsmall()
                .text_color(if is_fav {
                    overlay.star_active
                } else {
                    overlay.text_bright
                }),
            )
            .child(if is_fav { "已收藏" } else { "收藏" }),
        )
        .child(div().w(px(1.0)).h(rem_px(16.0)).bg(overlay.border))
        .child(
            overlay_pill_button(
                "preview-ban-btn",
                "拉黑壁纸",
                false,
                true,
                false,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.blacklist_preview_item(window, cx);
                }),
            )
            .child(
                Icon::new(IconName::Ban)
                    .xsmall()
                    .text_color(overlay.text_bright),
            )
            .child("拉黑"),
        );

    if let Some(path) = reveal_path {
        action_bar = action_bar.child(
            overlay_pill_button(
                "preview-reveal-btn",
                "打开位置",
                false,
                false,
                false,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.reveal_file(&path, cx);
                }),
            )
            .child(
                Icon::default()
                    .path("icons/folder-open.svg")
                    .xsmall()
                    .text_color(overlay.text_bright),
            )
            .child("打开位置"),
        );
    }

    if let Some(url) = source_url {
        let main_window = cx.entity().downgrade();
        action_bar = action_bar.child(
            external_link_button(
                "preview-source-btn",
                "查看出处",
                url.clone(),
                overlay.text_bright,
                move |target, _, _, cx| {
                    cx.stop_propagation();
                    let _ = main_window.update(cx, |this, cx| {
                        this.open_attribution_url(target, cx);
                    });
                },
            )
            .h(rem_px(30.0))
            .px_3()
            .rounded(rem_px(RADIUS_SM_PX))
            .bg(overlay.action_bg_alt)
            .text_size(rem_px(FONT_CAPTION_PX))
            .text_color(overlay.text_bright)
            .flex()
            .flex_row()
            .items_center()
            .gap(rem_px(6.0))
            .hover(move |s| s.bg(overlay.action_hover_alt))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child("出处")
            .child(
                Icon::default()
                    .path("icons/external-link.svg")
                    .xsmall()
                    .text_color(overlay.text_bright),
            ),
        );
    }

    EffectTransition::new(MOTION_OVERLAY_ENTER)
        .fade(0.2, 1.0)
        .slide_y(px(6.0 * scale), px(0.0))
        .apply(action_bar, "preview-bar-enter")
        .into_any_element()
}

pub(crate) fn render_preview_overlay(
    view: &MainWindow,
    preview: &PreviewState,
    position: Option<(usize, usize)>,
    window: &gpui_kit::Window,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let overlay = overlay_palette();
    let scale = rem_scale(window);
    let header = render_preview_header(view, preview, position, scale, overlay, cx);
    let stage = render_preview_stage(view, preview, position, overlay, cx);
    let action_bar = render_preview_action_bar(view, preview, scale, overlay, cx);

    div()
        .id("preview-overlay-host")
        .role(Role::Dialog)
        .test_support()
        .aria_label("壁纸预览")
        .absolute()
        .inset_0()
        .p_4()
        .bg(overlay.preview_backdrop)
        .occlude()
        .track_focus(&view.focus.preview)
        .flex()
        .flex_col()
        .items_center()
        .gap_3()
        .on_click(cx.listener(|this, _, window, cx| {
            this.close_preview(Some(window), cx);
        }))
        .child(header)
        .child(stage)
        .child(action_bar)
        .focus_trap("preview-overlay", &view.focus.preview)
        .into_any_element()
}
