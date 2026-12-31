use app_domain::aspect_label_for;
use gpui_kit::base::{Button as BaseButton, FocusTrapElement as _};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, MouseButton, ObjectFit, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, TestSupportExt as _, div, img,
    px,
};

use crate::theme::overlay_palette;
use crate::views::main_window::{MainWindow, PreviewState, ui_tooltip};
use crate::views::primitives::{
    OverlayButtonProps, overlay_icon_button, overlay_pill_button, provider_label,
};

pub(crate) fn render_preview_overlay(
    view: &MainWindow,
    preview: &PreviewState,
    position: Option<(usize, usize)>,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let overlay = overlay_palette();
    let item = &preview.item;
    let is_fav = view.is_favorite(&item.key);
    let is_current = view.is_current(&item.key);
    let is_lock_screen = view.is_lock_screen(&item.key);
    let is_lock_applying = view.service.is_lock_screen_applying();
    let is_downloading = view.is_downloading(&item.key);
    let display_path = preview
        .resolved_original
        .clone()
        .or_else(|| view.thumb_path(&item.key).cloned());

    let (index, total) = position.unwrap_or((0, 1));
    let can_prev = total > 1 && index > 0;
    let can_next = total > 1 && index + 1 < total;

    let provider_label = provider_label(&item.provider_id);
    let aspect = aspect_label_for(item.width, item.height);
    let badge = item.resolution_badge();
    let mut meta = format!(
        "{} · {badge} · {aspect} · {provider_label}",
        item.dimensions_label()
    );
    if let Some(author) = &item.author_name {
        meta.push_str(&format!(" · Photo by {author}"));
    }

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
                .aria_label(item.title.clone())
                .text_size(crate::views::primitives::rem_px(14.0))
                .text_color(overlay.text_bright)
                .truncate()
                .child(item.title.clone()),
        );
    if is_current {
        title_row = title_row.child(
            div()
                .px(crate::views::primitives::rem_px(6.0))
                .py(crate::views::primitives::rem_px(2.0))
                .rounded(crate::views::primitives::rem_px(4.0))
                .bg(overlay.current_bg)
                .border_1()
                .border_color(overlay.current_border)
                .text_size(crate::views::primitives::rem_px(11.0))
                .text_color(overlay.current_fg)
                .child("当前壁纸"),
        );
    }
    if is_lock_screen {
        title_row = title_row.child(
            div()
                .id("preview-lockscreen-badge")
                .test_support()
                .aria_label("当前锁屏")
                .px(crate::views::primitives::rem_px(6.0))
                .py(crate::views::primitives::rem_px(2.0))
                .rounded(crate::views::primitives::rem_px(4.0))
                .bg(overlay.lock_bg)
                .border_1()
                .border_color(overlay.lock_border)
                .text_size(crate::views::primitives::rem_px(11.0))
                .text_color(overlay.lock_fg)
                .child("当前锁屏"),
        );
    }

    let mut status_group = div().flex().flex_row().items_center().gap_2();
    if preview.loading_original {
        status_group = status_group.child(
            div()
                .id("preview-loading-badge")
                .px(crate::views::primitives::rem_px(8.0))
                .py(crate::views::primitives::rem_px(3.0))
                .rounded(crate::views::primitives::rem_px(6.0))
                .bg(overlay.loading_bg)
                .border_1()
                .border_color(overlay.border_faint)
                .flex()
                .flex_row()
                .items_center()
                .gap(crate::views::primitives::rem_px(5.0))
                .text_size(crate::views::primitives::rem_px(11.0))
                .text_color(overlay.text_soft)
                .child(Icon::default().path("icons/loader.svg").xsmall())
                .child("正在加载原图…"),
        );
    } else if let Some(err) = &preview.original_error {
        status_group = status_group.child(
            div()
                .id("preview-error-badge")
                .test_support()
                .aria_label(err.clone())
                .px(crate::views::primitives::rem_px(8.0))
                .py(crate::views::primitives::rem_px(3.0))
                .rounded(crate::views::primitives::rem_px(6.0))
                .bg(overlay.error_bg)
                .border_1()
                .border_color(overlay.error_border)
                .text_size(crate::views::primitives::rem_px(11.0))
                .text_color(overlay.error_fg)
                .child(err.clone()),
        );
    }
    if total > 1 {
        status_group = status_group.child(
            div()
                .id("preview-counter")
                .test_support()
                .aria_label(format!("{} / {}", index + 1, total))
                .text_size(crate::views::primitives::rem_px(12.0))
                .text_color(overlay.text_muted)
                .child(format!("{} / {}", index + 1, total)),
        );
    }

    let close_btn = overlay_icon_button(
        OverlayButtonProps {
            id: "preview-close-btn".into(),
            aria_label: "关闭预览".into(),
            size_px: 30.0,
            radius_px: 6.0,
            disabled: false,
            danger: false,
            tooltip: Some(Box::new(ui_tooltip("关闭 (Esc)"))),
            stop_mouse_down: true,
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
        .w_full()
        .px_4()
        .py_3()
        .rounded(crate::views::primitives::rem_px(10.0))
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
                .gap(crate::views::primitives::rem_px(2.0))
                .flex_1()
                .min_w_0()
                .child(title_row)
                .child(
                    div()
                        .text_size(crate::views::primitives::rem_px(11.0))
                        .text_color(overlay.text_muted_dim)
                        .truncate()
                        .child(meta),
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

    let prev_btn = BaseButton::new("preview-prev-btn")
        .accessibility_label("上一张")
        .disabled(!can_prev)
        .size(crate::views::primitives::rem_px(36.0))
        .rounded(crate::views::primitives::rem_px(18.0))
        .bg(overlay.stage_panel)
        .border_1()
        .border_color(overlay.border)
        .opacity(if can_prev { 1.0 } else { 0.3 })
        .when(can_prev, |d| {
            d.hover(move |style| style.bg(overlay.nav_hover))
        })
        .tooltip(ui_tooltip("上一张 (←)"))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.step_preview(-1, window, cx);
        }))
        .child(
            Icon::new(IconName::ChevronLeft)
                .small()
                .text_color(overlay.text_bright),
        );

    let next_btn = BaseButton::new("preview-next-btn")
        .accessibility_label("下一张")
        .disabled(!can_next)
        .size(crate::views::primitives::rem_px(36.0))
        .rounded(crate::views::primitives::rem_px(18.0))
        .bg(overlay.stage_panel)
        .border_1()
        .border_color(overlay.border)
        .opacity(if can_next { 1.0 } else { 0.3 })
        .when(can_next, |d| {
            d.hover(move |style| style.bg(overlay.nav_hover))
        })
        .tooltip(ui_tooltip("下一张 (→)"))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.step_preview(1, window, cx);
        }))
        .child(
            Icon::new(IconName::ChevronRight)
                .small()
                .text_color(overlay.text_bright),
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
                img(path)
                    .image_cache(&view.preview_cache)
                    .max_w_full()
                    .max_h_full()
                    .rounded(crate::views::primitives::rem_px(8.0))
                    .object_fit(ObjectFit::Contain),
            )
            .into_any_element()
    } else if preview.original_error.is_some() {
        div()
            .id("preview-image-surface")
            .test_support()
            .aria_label("图片加载失败")
            .size(crate::views::primitives::rem_px(240.0))
            .rounded(crate::views::primitives::rem_px(8.0))
            .bg(overlay.stage_panel)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(crate::views::primitives::rem_px(8.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                Icon::new(IconName::TriangleAlert)
                    .small()
                    .text_color(overlay.error_icon),
            )
            .child(
                div()
                    .text_size(crate::views::primitives::rem_px(12.0))
                    .text_color(overlay.text_soft)
                    .child("图片加载失败"),
            )
            .into_any_element()
    } else {
        div()
            .id("preview-image-surface")
            .size(crate::views::primitives::rem_px(240.0))
            .rounded(crate::views::primitives::rem_px(8.0))
            .bg(overlay.stage_panel)
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                Icon::new(IconName::Loader)
                    .small()
                    .text_color(overlay.text_muted),
            )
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

    let item_for_apply = item.clone();
    let item_for_lock = item.clone();
    let item_for_download = item.clone();
    let item_for_fav = item.clone();
    let reveal_path = preview.resolved_original.clone();
    let source_url = (!item.page_url.is_empty())
        .then(|| item.page_url.clone())
        .or_else(|| item.author_url.clone());

    let mut action_bar = div()
        .id("preview-action-bar")
        .px_3()
        .py_2()
        .rounded(crate::views::primitives::rem_px(10.0))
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
                    this.on_click_apply_item(item_for_apply.clone(), cx);
                }),
            )
            .child(Icon::default().path("icons/monitor.svg").xsmall())
            .child("设为壁纸"),
        )
        .child(
            overlay_pill_button(
                "preview-lockscreen-btn",
                if is_lock_applying {
                    "正在设置锁屏"
                } else {
                    "设为锁屏"
                },
                is_lock_applying,
                false,
                false,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.apply_lock_screen_item(item_for_lock.clone(), cx);
                }),
            )
            .child(
                Icon::default()
                    .path(if is_lock_applying {
                        "icons/loader.svg"
                    } else {
                        "icons/lock.svg"
                    })
                    .xsmall()
                    .text_color(overlay.text_bright),
            )
            .child(if is_lock_applying {
                "设置中…"
            } else {
                "设为锁屏"
            }),
        )
        .child(
            overlay_pill_button(
                "preview-download-btn",
                if is_downloading {
                    "正在下载图片"
                } else {
                    "下载原图"
                },
                is_downloading,
                false,
                false,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.download_wallpaper(item_for_download.clone(), cx);
                }),
            )
            .child(
                Icon::default()
                    .path(if is_downloading {
                        "icons/loader.svg"
                    } else {
                        "icons/download.svg"
                    })
                    .xsmall()
                    .text_color(overlay.text_bright),
            )
            .child(if is_downloading {
                "下载中…"
            } else {
                "下载原图"
            }),
        )
        .child(
            overlay_pill_button(
                "preview-fav-btn",
                if is_fav { "取消收藏" } else { "收藏" },
                false,
                false,
                false,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_favorite_item(item_for_fav.clone(), cx);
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
        action_bar = action_bar.child(
            overlay_pill_button(
                "preview-source-btn",
                "查看出处",
                false,
                false,
                false,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_attribution_url(&url, cx);
                }),
            )
            .child("出处 ↗"),
        );
    }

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
        .track_focus(&view.preview_focus)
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
        .focus_trap("preview-overlay", &view.preview_focus)
        .into_any_element()
}
