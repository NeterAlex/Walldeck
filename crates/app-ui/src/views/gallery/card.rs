use std::rc::Rc;

use app_core::WallpaperItem;
use gpui_kit::base::Button as BaseButton;
use gpui_kit::base::animation::ease_out_cubic;
use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::component::button::{
    Button, ButtonCustomVariant, ButtonRounded, ButtonVariants as _,
};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::{
    Anchor, Animation, AnimationExt as _, Context, Div, FontWeight, Hsla, InteractiveElement as _,
    IntoElement as _, KeyDownEvent, MouseButton, ObjectFit, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, TestSupportExt as _,
    WeakEntity, Window, div, img, px, transparent_black,
};

use crate::theme::{FluentTokens, OverlayPalette, overlay_palette};
use crate::views::main_window::{DisplayWallpaper, MainWindow, ui_tooltip};
use crate::views::primitives::{
    FONT_CAPTION_PX, MOTION_HOVER, MOTION_MEDIA_FADE, RADIUS_FULL_PX, RADIUS_LG_PX,
    focus_ring_visible, rem_px,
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

fn card_status_pill(label: &'static str, bg: Hsla, fg: Hsla) -> Div {
    div()
        .px(rem_px(6.0))
        .py(rem_px(2.0))
        .rounded(px(RADIUS_FULL_PX))
        .bg(bg)
        .text_size(rem_px(FONT_CAPTION_PX))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .child(label)
}

fn render_card_media(
    view: &MainWindow,
    display: &DisplayWallpaper,
    img_h: f32,
    thumb_path: Option<std::path::PathBuf>,
    thumb_failed: bool,
    tokens: FluentTokens,
) -> gpui_kit::AnyElement {
    let shell = div()
        .relative()
        .w_full()
        .h(px(img_h))
        .bg(tokens.segment_track)
        .overflow_hidden();
    if let Some(path) = thumb_path {
        shell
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
                        display.thumb_fade_id.clone(),
                        Animation::new(MOTION_MEDIA_FADE).with_easing(ease_out_cubic),
                        |el, delta| el.opacity(delta),
                    ),
            )
            .into_any_element()
    } else if thumb_failed {
        shell
            .id(display.thumb_failed_id.clone())
            .test_support()
            .aria_label("缩略图加载失败")
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(rem_px(4.0))
            .child(
                Icon::new(IconName::TriangleAlert)
                    .small()
                    .text_color(tokens.muted),
            )
            .child(
                div()
                    .text_size(rem_px(FONT_CAPTION_PX))
                    .text_color(tokens.muted)
                    .child("缩略图加载失败"),
            )
            .into_any_element()
    } else {
        shell
            .flex()
            .items_center()
            .justify_center()
            .child(Spinner::new().small().color(tokens.muted))
            .into_any_element()
    }
}

fn build_card_menu(
    menu: PopupMenu,
    menu_entity: WeakEntity<MainWindow>,
    item: Rc<WallpaperItem>,
    source_url: Option<SharedString>,
    is_fav: bool,
    is_lock_applying: bool,
    is_downloading: bool,
) -> PopupMenu {
    let e_apply = menu_entity.clone();
    let e_lock = menu_entity.clone();
    let e_dl = menu_entity.clone();
    let e_fav = menu_entity.clone();
    let e_ban = menu_entity.clone();
    let e_src = menu_entity;
    let i_apply = Rc::clone(&item);
    let i_lock = Rc::clone(&item);
    let i_dl = Rc::clone(&item);
    let i_fav = Rc::clone(&item);
    let i_ban = item;
    let mut menu = menu
        .item(
            PopupMenuItem::new("设为壁纸")
                .icon(Icon::default().path("icons/monitor.svg"))
                .on_click(move |_, _, cx| {
                    let _ = e_apply.update(cx, |this, cx| {
                        this.close_card_menu(cx);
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
                        this.close_card_menu(cx);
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
                        this.close_card_menu(cx);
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
                        this.close_card_menu(cx);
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
                        this.close_card_menu(cx);
                        this.blacklist_item(&i_ban.key, cx);
                    });
                }),
        );
    if let Some(url) = source_url {
        menu = menu.item(
            PopupMenuItem::new("查看出处")
                .icon(Icon::default().path("icons/external-link.svg"))
                .on_click(move |_, _, cx| {
                    let _ = e_src.update(cx, |this, cx| {
                        this.close_card_menu(cx);
                        this.open_attribution_url(&url, cx);
                    });
                }),
        );
    }
    menu
}

struct CardDetailsProps<'a> {
    display: &'a DisplayWallpaper,
    id_key: SharedString,
    item: Rc<WallpaperItem>,
    actions_visible: bool,
    hover_opacity: f32,
    is_fav: bool,
    is_lock_applying: bool,
    is_downloading: bool,
    overlay: OverlayPalette,
}

fn render_card_status_pills(
    is_fav: bool,
    is_current: bool,
    is_lock_screen: bool,
    overlay: OverlayPalette,
) -> gpui_kit::AnyElement {
    let mut status_pills = div()
        .absolute()
        .top_2()
        .right_2()
        .flex()
        .flex_row()
        .items_center()
        .gap(rem_px(4.0));
    if is_current {
        status_pills = status_pills.child(card_status_pill(
            "当前",
            overlay.pill_current,
            overlay.text_bright,
        ));
    }
    if is_lock_screen {
        status_pills =
            status_pills.child(card_status_pill("锁屏", overlay.pill_lock, overlay.lock_fg));
    }
    if is_fav {
        status_pills = status_pills.child(
            div()
                .size(rem_px(22.0))
                .rounded(px(RADIUS_FULL_PX))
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
    status_pills.into_any_element()
}

fn render_card_details(
    view: &MainWindow,
    props: CardDetailsProps<'_>,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    let CardDetailsProps {
        display,
        id_key,
        item,
        actions_visible,
        hover_opacity,
        is_fav,
        is_lock_applying,
        is_downloading,
        overlay,
    } = props;
    let item_for_apply = Rc::clone(&item);
    let item_for_dropdown = item;
    let dropdown_source_url = display.source_url.clone();
    let dropdown_entity = cx.entity().downgrade();

    let mut details = div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(rem_px(50.0))
        .px(rem_px(8.0))
        .bg(gpui_kit::linear_gradient(
            180.0,
            gpui_kit::linear_color_stop(overlay.scrim_top, 0.0),
            gpui_kit::linear_color_stop(overlay.scrim_bottom, 1.0),
        ))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(rem_px(6.0))
        .opacity(hover_opacity);

    let mut metadata = div().flex().flex_col().min_w_0().gap(px(1.0)).child(
        div()
            .text_size(rem_px(FONT_CAPTION_PX))
            .font_weight(FontWeight::MEDIUM)
            .text_color(overlay.text_dim)
            .truncate()
            .child(display.dims.clone()),
    );
    if let Some(attribution) = display.attribution.clone() {
        metadata = metadata.child(
            div()
                .id(display.attr_id.clone())
                .text_size(rem_px(FONT_CAPTION_PX))
                .text_color(overlay.text_meta)
                .truncate()
                .test_support()
                .aria_label(attribution.clone())
                .child(attribution),
        );
    }

    let apply = focus_ring_visible(
        BaseButton::new(display.apply_id.clone())
            .accessibility_label("应用为壁纸")
            .tab_stop(actions_visible)
            .h(rem_px(26.0))
            .px(rem_px(10.0))
            .rounded(px(RADIUS_FULL_PX))
            .bg(overlay.primary_bg)
            .border_1()
            .border_color(transparent_black())
            .hover(move |style| style.bg(overlay.primary_hover))
            .flex()
            .flex_row()
            .items_center()
            .gap(rem_px(4.0))
            .text_size(rem_px(FONT_CAPTION_PX))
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

    let menu_variant = ButtonCustomVariant::new(cx)
        .color(overlay.action_bg_alt)
        .foreground(overlay.text_bright)
        .hover(overlay.action_hover_alt)
        .active(overlay.nav_hover);
    let open_menu_entity = view
        .open_card_menu
        .as_ref()
        .filter(|(open_id, _)| open_id == &id_key)
        .map(|(_, menu)| menu.clone());
    let is_menu_open = open_menu_entity.is_some();
    let menu_btn = Button::new(display.menu_id.clone())
        .custom(menu_variant)
        .small()
        .compact()
        .rounded(ButtonRounded::Size(px(RADIUS_FULL_PX)))
        .size(rem_px(26.0))
        .tab_stop(actions_visible)
        .accessibility_label("更多操作")
        .tooltip("更多操作")
        .icon(Icon::default().path("icons/ellipsis.svg").xsmall());
    let id_for_open = id_key;
    let mut menu_popover = Popover::new(display.menu_popover_id.clone())
        .appearance(false)
        .anchor(Anchor::TopRight)
        .offset(px(4.0))
        .open(is_menu_open)
        .overlay_closable(true)
        .on_open_change(move |open: &bool, window, cx| {
            if *open {
                let menu_entity = dropdown_entity.clone();
                let item = Rc::clone(&item_for_dropdown);
                let source_url = dropdown_source_url.clone();
                let menu = PopupMenu::build(window, cx, move |menu, _, _| {
                    build_card_menu(
                        menu,
                        menu_entity,
                        item,
                        source_url,
                        is_fav,
                        is_lock_applying,
                        is_downloading,
                    )
                });
                let _ = dropdown_entity.update(cx, |this, cx| {
                    this.open_card_menu(id_for_open.clone(), menu, window, cx);
                });
            } else {
                let _ = dropdown_entity.update(cx, |this, cx| {
                    this.close_card_menu(cx);
                });
            }
        })
        .trigger(menu_btn);
    if let Some(menu) = open_menu_entity {
        menu_popover = menu_popover.content(move |_, _, _| menu.clone());
    }
    let menu_wrap = div()
        .id(display.menu_wrap_id.clone())
        .flex_none()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(menu_popover);

    let actions = div()
        .flex()
        .flex_none()
        .flex_row()
        .items_center()
        .gap(rem_px(4.0))
        .child(apply)
        .child(menu_wrap);

    details.child(metadata).child(actions).into_any_element()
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
    let id_key = display.id_key.clone();
    let overlay = overlay_palette();
    // Share a single Rc across card action closures instead of cloning the item per frame.
    let item_rc = Rc::clone(item);
    let item_for_preview = Rc::clone(&item_rc);
    let item_for_key = Rc::clone(&item_rc);
    let item_for_details = Rc::clone(&item_rc);
    let item_for_menu = item_rc;
    let border_color = if is_current {
        tokens.primary_bg
    } else {
        tokens.border
    };

    let preview = render_card_media(view, display, img_h, thumb_path, thumb_failed, tokens);

    let is_hovered = view.hovered_card_id.as_ref() == Some(&id_key);
    let hover_key = id_key.clone();
    let card_focus = window
        .use_keyed_state(display.focus_id.clone(), cx, |_, cx| cx.focus_handle())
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
    let menu_source_url = display.source_url.clone();
    let menu_entity = cx.entity().downgrade();

    let mut card = focus_ring_visible(
        div()
            .relative()
            .id(display.card_id.clone())
            .role(Role::Button)
            .test_support()
            .aria_label(display.title.clone())
            .track_focus(&card_focus.tab_index(0).tab_stop(true))
            .w(px(card_w))
            .h(px(img_h))
            .flex_1()
            .min_w_0()
            .rounded(rem_px(RADIUS_LG_PX))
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
                .px(rem_px(6.0))
                .py(rem_px(2.0))
                .rounded(px(RADIUS_FULL_PX))
                .bg(overlay.pill_dark)
                .text_size(rem_px(FONT_CAPTION_PX))
                .font_weight(FontWeight::MEDIUM)
                .text_color(overlay.text_bright)
                .opacity(hover_opacity)
                .child(badge),
        );
    }

    if is_fav || is_current || is_lock_screen {
        card = card.child(render_card_status_pills(
            is_fav,
            is_current,
            is_lock_screen,
            overlay,
        ));
    }

    card = card.child(render_card_details(
        view,
        CardDetailsProps {
            display,
            id_key,
            item: item_for_details,
            actions_visible,
            hover_opacity,
            is_fav,
            is_lock_applying,
            is_downloading,
            overlay,
        },
        cx,
    ));

    card.context_menu(move |menu, _, _| {
        build_card_menu(
            menu,
            menu_entity.clone(),
            Rc::clone(&item_for_menu),
            menu_source_url.clone(),
            is_fav,
            is_lock_applying,
            is_downloading,
        )
    })
    .into_any_element()
}
