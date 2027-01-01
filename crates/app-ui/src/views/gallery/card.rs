use std::rc::Rc;

use gpui_kit::base::Button as BaseButton;
use gpui_kit::base::animation::ease_out_cubic;
use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::{
    Animation, AnimationExt as _, Context, FontWeight, InteractiveElement as _, IntoElement as _,
    KeyDownEvent, MouseButton, ObjectFit, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, TestSupportExt as _, Window,
    div, img, px, transparent_black,
};

use crate::theme::{FluentTokens, overlay_palette};
use crate::views::main_window::{DisplayWallpaper, MainWindow, ui_tooltip};
use crate::views::primitives::{
    MOTION_HOVER, MOTION_MEDIA_FADE, OverlayButtonProps, focus_ring_visible, overlay_icon_button,
};

pub(super) struct CardProps<'a> {
    pub(super) display: &'a DisplayWallpaper,
    pub(super) history_idx: Option<usize>,
    pub(super) card_w: f32,
    pub(super) img_h: f32,
    pub(super) is_fav: bool,
    pub(super) is_current: bool,
    pub(super) is_lock_screen: bool,
}

pub(super) fn render_card(
    view: &MainWindow,
    props: CardProps<'_>,
    tokens: FluentTokens,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    let CardProps {
        display,
        history_idx,
        card_w,
        img_h,
        is_fav,
        is_current,
        is_lock_screen,
    } = props;
    let item = &display.item;
    let is_lock_applying = view.service.is_lock_screen_applying();
    let is_downloading = view.is_downloading(&item.key);
    let thumb_path = view.thumb_path(&item.key).cloned();
    let thumb_failed = view.thumb_failed.contains(&item.key);
    let badge = display.badge;
    let dims = display.dims.clone();
    let id_key: SharedString = match history_idx {
        Some(idx) => format!("hist-{idx}-{}", display.key).into(),
        None => display.key.clone(),
    };
    let overlay = overlay_palette();
    // Share a single Rc across card action closures instead of cloning the item per frame.
    let item_rc = Rc::clone(item);
    let item_for_preview = Rc::clone(&item_rc);
    let item_for_apply = Rc::clone(&item_rc);
    let item_for_lock = Rc::clone(&item_rc);
    let item_for_download = Rc::clone(&item_rc);
    let item_for_fav = Rc::clone(&item_rc);
    let item_for_ban = Rc::clone(&item_rc);
    let item_for_menu = item_rc;
    let border_color = if is_current {
        tokens.primary_bg
    } else {
        tokens.border
    };

    let preview = if let Some(path) = thumb_path {
        div()
            .relative()
            .w_full()
            .h(px(img_h))
            .bg(tokens.segment_track)
            .overflow_hidden()
            .child(
                div()
                    .size_full()
                    .child(
                        img(path)
                            .image_cache(&view.l1_cache)
                            .w_full()
                            .h_full()
                            .object_fit(ObjectFit::Cover),
                    )
                    .with_animation(
                        SharedString::from(format!("thumb-fade-{id_key}")),
                        Animation::new(MOTION_MEDIA_FADE).with_easing(ease_out_cubic),
                        |el, delta| el.opacity(delta),
                    ),
            )
            .into_any_element()
    } else if thumb_failed {
        div()
            .id(SharedString::from(format!("thumb-failed-{id_key}")))
            .test_support()
            .aria_label("缩略图加载失败")
            .relative()
            .w_full()
            .h(px(img_h))
            .bg(tokens.segment_track)
            .overflow_hidden()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(crate::views::primitives::rem_px(4.0))
            .child(
                Icon::new(IconName::TriangleAlert)
                    .small()
                    .text_color(tokens.muted),
            )
            .child(
                div()
                    .text_size(crate::views::primitives::rem_px(11.0))
                    .text_color(tokens.muted)
                    .child("缩略图加载失败"),
            )
            .into_any_element()
    } else {
        div()
            .relative()
            .w_full()
            .h(px(img_h))
            .bg(tokens.segment_track)
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .child(Spinner::new().small().color(tokens.muted))
            .into_any_element()
    };

    let apply_id = SharedString::from(format!("apply-{id_key}"));
    let fav_id = SharedString::from(format!("fav-{id_key}"));
    let ban_id = SharedString::from(format!("ban-{id_key}"));
    let card_id = SharedString::from(format!("card-{id_key}"));
    let is_hovered = view.hovered_card_id.as_ref() == Some(&id_key);
    let hover_key = id_key.clone();
    let card_focus = window
        .use_keyed_state(
            SharedString::from(format!("card-focus-{id_key}")),
            cx,
            |_, cx| cx.focus_handle(),
        )
        .read(cx)
        .clone();
    let card_focus_for_key = card_focus.clone();
    let actions_visible = is_hovered || card_focus.within_focused(window, cx);
    let hover_opacity = transition(
        (id_key.clone(), "card-hover-opacity"),
        if actions_visible { 1.0_f32 } else { 0.0_f32 },
        Transition::new(MOTION_HOVER),
        window,
        cx,
    );
    let source_url = (!item.page_url.is_empty())
        .then(|| item.page_url.clone())
        .or_else(|| item.author_url.clone());
    let menu_source_url = source_url.clone();
    let menu_entity = cx.entity().downgrade();
    let item_for_key = Rc::clone(&item_for_preview);

    let mut card = focus_ring_visible(
        div()
            .relative()
            .id(card_id)
            .role(Role::Button)
            .test_support()
            .aria_label(display.title.clone())
            .track_focus(&card_focus.tab_index(0).tab_stop(true))
            .w(px(card_w))
            .h(px(img_h))
            .flex_1()
            .min_w_0()
            .rounded(crate::views::primitives::rem_px(12.0))
            .border_1()
            .border_color(border_color)
            .bg(tokens.surface)
            .overflow_hidden()
            .hover(|style| style.border_color(tokens.muted))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if card_focus_for_key.is_focused(window)
                    && !event.keystroke.modifiers.modified()
                    && matches!(event.keystroke.key.as_str(), "enter" | "space")
                {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.open_preview_at((*item_for_key).clone(), history_idx, window, cx);
                }
            }))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    if this.hovered_card_id.as_ref() != Some(&hover_key) {
                        this.hovered_card_id = Some(hover_key.clone());
                        cx.notify();
                    }
                } else if this.hovered_card_id.as_ref() == Some(&hover_key) {
                    this.hovered_card_id = None;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_preview_at((*item_for_preview).clone(), history_idx, window, cx);
            }))
            .child(preview),
        tokens.ring,
    );

    // Keep wallpaper surfaces pure by default; show resolution pill softly on hover or focus.
    if !badge.is_empty() {
        card = card.child(
            div()
                .absolute()
                .top_2()
                .left_2()
                .px(crate::views::primitives::rem_px(6.0))
                .py(crate::views::primitives::rem_px(2.0))
                .rounded(px(999.0))
                .bg(overlay.pill_dark)
                .text_size(crate::views::primitives::rem_px(10.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(overlay.text_bright)
                .opacity(hover_opacity)
                .child(badge),
        );
    }

    if is_fav || is_current || is_lock_screen {
        let mut status_pills = div()
            .absolute()
            .top_2()
            .right_2()
            .flex()
            .flex_row()
            .items_center()
            .gap(crate::views::primitives::rem_px(4.0));
        if is_current {
            status_pills = status_pills.child(
                div()
                    .px(crate::views::primitives::rem_px(6.0))
                    .py(crate::views::primitives::rem_px(2.0))
                    .rounded(px(999.0))
                    .bg(overlay.pill_current)
                    .text_size(crate::views::primitives::rem_px(10.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(overlay.text_bright)
                    .child("当前"),
            );
        }
        if is_lock_screen {
            status_pills = status_pills.child(
                div()
                    .px(crate::views::primitives::rem_px(6.0))
                    .py(crate::views::primitives::rem_px(2.0))
                    .rounded(px(999.0))
                    .bg(overlay.pill_lock)
                    .text_size(crate::views::primitives::rem_px(10.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(overlay.lock_fg)
                    .child("锁屏"),
            );
        }
        if is_fav {
            status_pills = status_pills.child(
                div()
                    .size(crate::views::primitives::rem_px(20.0))
                    .rounded(px(999.0))
                    .bg(overlay.pill_dark)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::StarFill)
                            .xsmall()
                            .text_color(overlay.star_active),
                    ),
            );
        }
        card = card.child(status_pills);
    }

    let mut details = div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(crate::views::primitives::rem_px(48.0))
        .px(crate::views::primitives::rem_px(8.0))
        .bg(gpui_kit::linear_gradient(
            180.0,
            gpui_kit::linear_color_stop(overlay.scrim_top, 0.0),
            gpui_kit::linear_color_stop(overlay.scrim_bottom, 1.0),
        ))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(crate::views::primitives::rem_px(4.0))
        .opacity(hover_opacity);

    let mut metadata = div().flex().flex_col().min_w_0().gap(px(1.0)).child(
        div()
            .text_size(crate::views::primitives::rem_px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(overlay.text_dim)
            .truncate()
            .child(dims),
    );
    if let Some(attribution) = display.attribution.clone() {
        metadata = metadata.child(
            div()
                .id(SharedString::from(format!("attr-{id_key}")))
                .text_size(crate::views::primitives::rem_px(10.5))
                .text_color(overlay.text_meta)
                .truncate()
                .test_support()
                .aria_label(attribution.clone())
                .child(attribution),
        );
    }

    let apply = focus_ring_visible(
        BaseButton::new(apply_id)
            .accessibility_label("应用为壁纸")
            .h(crate::views::primitives::rem_px(26.0))
            .px(crate::views::primitives::rem_px(9.0))
            .rounded(px(999.0))
            .bg(overlay.primary_bg)
            .border_1()
            .border_color(transparent_black())
            .hover(move |style| style.bg(overlay.primary_hover))
            .flex()
            .flex_row()
            .items_center()
            .gap(crate::views::primitives::rem_px(4.0))
            .text_size(crate::views::primitives::rem_px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(overlay.primary_fg)
            .tooltip(ui_tooltip("应用为壁纸"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.on_click_apply_item((*item_for_apply).clone(), cx);
            }))
            .child(Icon::default().path("icons/monitor.svg").xsmall())
            .child("应用"),
        overlay.text_bright,
    );

    let download_action = overlay_icon_button(
        OverlayButtonProps {
            id: SharedString::from(format!("download-{id_key}")).into(),
            aria_label: if is_downloading {
                "正在下载图片"
            } else {
                "下载原图"
            }
            .into(),
            size_px: 26.0,
            radius_px: 999.0,
            disabled: is_downloading,
            danger: false,
            tooltip: Some(Box::new(ui_tooltip(if is_downloading {
                "正在下载"
            } else {
                "下载原图"
            }))),
            stop_mouse_down: true,
        },
        if is_downloading {
            Spinner::new()
                .xsmall()
                .color(overlay.text)
                .into_any_element()
        } else {
            Icon::default()
                .path("icons/download.svg")
                .xsmall()
                .text_color(overlay.text)
                .into_any_element()
        },
        cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.download_wallpaper((*item_for_download).clone(), cx);
        }),
    );

    let fav_action = overlay_icon_button(
        OverlayButtonProps {
            id: fav_id.into(),
            aria_label: if is_fav { "取消收藏" } else { "收藏" }.into(),
            size_px: 26.0,
            radius_px: 999.0,
            disabled: false,
            danger: false,
            tooltip: Some(Box::new(ui_tooltip(if is_fav {
                "取消收藏"
            } else {
                "收藏"
            }))),
            stop_mouse_down: true,
        },
        Icon::new(if is_fav {
            IconName::StarFill
        } else {
            IconName::Star
        })
        .xsmall()
        .text_color(if is_fav {
            overlay.star_active
        } else {
            overlay.text
        })
        .into_any_element(),
        cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.toggle_favorite_item((*item_for_fav).clone(), cx);
        }),
    );

    let ban_action = overlay_icon_button(
        OverlayButtonProps {
            id: ban_id.into(),
            aria_label: "拉黑壁纸".into(),
            size_px: 26.0,
            radius_px: 999.0,
            disabled: false,
            danger: true,
            tooltip: Some(Box::new(ui_tooltip("拉黑"))),
            stop_mouse_down: true,
        },
        Icon::new(IconName::Ban)
            .xsmall()
            .text_color(overlay.text)
            .into_any_element(),
        cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.blacklist_item(&item_for_ban.key, cx);
        }),
    );

    let lock_action = overlay_icon_button(
        OverlayButtonProps {
            id: SharedString::from(format!("lockscreen-{id_key}")).into(),
            aria_label: if is_lock_applying {
                "正在设置锁屏"
            } else {
                "设为锁屏"
            }
            .into(),
            size_px: 26.0,
            radius_px: 999.0,
            disabled: is_lock_applying,
            danger: false,
            tooltip: Some(Box::new(ui_tooltip(if is_lock_applying {
                "正在设置锁屏"
            } else {
                "设为锁屏"
            }))),
            stop_mouse_down: true,
        },
        if is_lock_applying {
            Spinner::new()
                .xsmall()
                .color(overlay.text)
                .into_any_element()
        } else {
            Icon::default()
                .path("icons/lock.svg")
                .xsmall()
                .text_color(overlay.text)
                .into_any_element()
        },
        cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.apply_lock_screen_item((*item_for_lock).clone(), cx);
        }),
    );

    let mut actions = div()
        .flex()
        .flex_none()
        .flex_row()
        .items_center()
        .gap(crate::views::primitives::rem_px(4.0))
        .child(apply)
        .child(lock_action)
        .child(download_action)
        .child(fav_action)
        // Visual separator reduces accidental clicks on the destructive ban action next to favorite.
        .child(
            div()
                .w(px(1.0))
                .h(crate::views::primitives::rem_px(16.0))
                .mx(crate::views::primitives::rem_px(3.0))
                .bg(overlay.border_subtle),
        )
        .child(ban_action);
    if let Some(url) = source_url {
        actions = actions.child(overlay_icon_button(
            OverlayButtonProps {
                id: SharedString::from(format!("source-{id_key}")).into(),
                aria_label: "查看出处".into(),
                size_px: 26.0,
                radius_px: 999.0,
                disabled: false,
                danger: false,
                tooltip: Some(Box::new(ui_tooltip("查看出处"))),
                stop_mouse_down: true,
            },
            Icon::default()
                .path("icons/external-link.svg")
                .xsmall()
                .text_color(overlay.text)
                .into_any_element(),
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open_attribution_url(&url, cx);
            }),
        ));
    }

    details = details.child(metadata).child(actions);
    card = card.child(details);
    card.context_menu(move |menu, _, _| {
        let e_apply = menu_entity.clone();
        let e_lock = menu_entity.clone();
        let e_dl = menu_entity.clone();
        let e_fav = menu_entity.clone();
        let e_ban = menu_entity.clone();
        let e_src = menu_entity.clone();
        let i_apply = Rc::clone(&item_for_menu);
        let i_lock = Rc::clone(&item_for_menu);
        let i_dl = Rc::clone(&item_for_menu);
        let i_fav = Rc::clone(&item_for_menu);
        let i_ban = Rc::clone(&item_for_menu);
        let src_url = menu_source_url.clone();
        let mut menu = menu
            .item(
                PopupMenuItem::new("设为壁纸")
                    .icon(Icon::default().path("icons/monitor.svg"))
                    .on_click(move |_, _, cx| {
                        let _ = e_apply.update(cx, |this, cx| {
                            this.on_click_apply_item((*i_apply).clone(), cx);
                        });
                    }),
            )
            .item(
                PopupMenuItem::new("设为锁屏壁纸")
                    .icon(Icon::default().path("icons/lock.svg"))
                    .disabled(is_lock_applying)
                    .on_click(move |_, _, cx| {
                        let _ = e_lock.update(cx, |this, cx| {
                            this.apply_lock_screen_item((*i_lock).clone(), cx);
                        });
                    }),
            )
            .item(
                PopupMenuItem::new("下载原图")
                    .icon(Icon::default().path("icons/download.svg"))
                    .disabled(is_downloading)
                    .on_click(move |_, _, cx| {
                        let _ = e_dl.update(cx, |this, cx| {
                            this.download_wallpaper((*i_dl).clone(), cx);
                        });
                    }),
            )
            .item(
                PopupMenuItem::new(if is_fav { "取消收藏" } else { "收藏" })
                    .icon(Icon::new(if is_fav {
                        IconName::StarFill
                    } else {
                        IconName::Star
                    }))
                    .on_click(move |_, _, cx| {
                        let _ = e_fav.update(cx, |this, cx| {
                            this.toggle_favorite_item((*i_fav).clone(), cx);
                        });
                    }),
            )
            .separator()
            .item(
                PopupMenuItem::new("拉黑壁纸")
                    .icon(IconName::Ban)
                    .danger()
                    .on_click(move |_, _, cx| {
                        let _ = e_ban.update(cx, |this, cx| {
                            this.blacklist_item(&i_ban.key, cx);
                        });
                    }),
            );
        if let Some(url) = src_url {
            menu = menu.item(PopupMenuItem::new("查看出处").on_click(move |_, _, cx| {
                let _ = e_src.update(cx, |this, cx| {
                    this.open_attribution_url(&url, cx);
                });
            }));
        }
        menu
    })
    .into_any_element()
}
