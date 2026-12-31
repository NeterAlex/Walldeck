use app_domain::aspect_label_for;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::{
    Context, InteractiveElement as _, MouseButton, ObjectFit, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, TestSupportExt as _, div, img,
    px, rgba,
};

use crate::views::main_window::{MainWindow, PreviewState, ui_tooltip};

pub(crate) fn render_preview_overlay(
    view: &MainWindow,
    preview: &PreviewState,
    position: Option<(usize, usize)>,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let item = &preview.item;
    let is_fav = view.is_favorite(&item.key);
    let is_current = view.is_current(&item.key);
    let is_lock_screen = view.is_lock_screen(&item.key);
    let is_lock_applying = view.lock_screen_applying;
    let is_downloading = view.is_downloading(&item.key);
    let display_path = preview
        .resolved_original
        .clone()
        .or_else(|| view.thumb_path(&item.key).cloned());

    let (index, total) = position.unwrap_or((0, 1));
    let can_prev = total > 1 && index > 0;
    let can_next = total > 1 && index + 1 < total;

    let provider_label = match item.provider_id.as_str() {
        "bing" | "bing-archive" => "Bing",
        "wallhaven" => "Wallhaven",
        "pexels" => "Pexels",
        "unsplash" => "Unsplash",
        "konachan" => "Konachan",
        "local" => "本地图库",
        other => other,
    };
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
                .text_size(px(14.0))
                .text_color(rgba(0xf8fafcff))
                .truncate()
                .child(item.title.clone()),
        );
    if is_current {
        title_row = title_row.child(
            div()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .bg(rgba(0x3b82f644))
                .border_1()
                .border_color(rgba(0x60a5fa88))
                .text_size(px(11.0))
                .text_color(rgba(0xeff6ffff))
                .child("当前壁纸"),
        );
    }
    if is_lock_screen {
        title_row = title_row.child(
            div()
                .id("preview-lockscreen-badge")
                .test_support()
                .aria_label("当前锁屏")
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .bg(rgba(0x10b98133))
                .border_1()
                .border_color(rgba(0x34d39977))
                .text_size(px(11.0))
                .text_color(rgba(0xd1fae5ff))
                .child("当前锁屏"),
        );
    }

    let mut status_group = div().flex().flex_row().items_center().gap_2();
    if preview.loading_original {
        status_group = status_group.child(
            div()
                .id("preview-loading-badge")
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .bg(rgba(0x1e2430cc))
                .border_1()
                .border_color(rgba(0xffffff1f))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .text_size(px(11.0))
                .text_color(rgba(0xe2e8f0ff))
                .child(Icon::default().path("icons/loader.svg").xsmall())
                .child("正在加载原图…"),
        );
    } else if let Some(err) = &preview.original_error {
        status_group = status_group.child(
            div()
                .id("preview-error-badge")
                .test_support()
                .aria_label(err.clone())
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .bg(rgba(0x7f1d1dcc))
                .border_1()
                .border_color(rgba(0xf8717166))
                .text_size(px(11.0))
                .text_color(rgba(0xfee2e2ff))
                .child(err.clone()),
        );
    }
    if total > 1 {
        status_group = status_group.child(
            div()
                .id("preview-counter")
                .test_support()
                .aria_label(format!("{} / {}", index + 1, total))
                .text_size(px(12.0))
                .text_color(rgba(0xcbd5e1ff))
                .child(format!("{} / {}", index + 1, total)),
        );
    }

    let close_btn = div()
        .id("preview-close-btn")
        .role(Role::Button)
        .test_support()
        .aria_label("关闭预览")
        .size(px(30.0))
        .rounded(px(6.0))
        .bg(rgba(0x26303bcc))
        .hover(|style| style.bg(rgba(0x394653f2)))
        .flex()
        .items_center()
        .justify_center()
        .tooltip(ui_tooltip("关闭 (Esc)"))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            this.close_preview(Some(window), cx);
        }))
        .child(
            Icon::default()
                .path("icons/x.svg")
                .small()
                .text_color(rgba(0xf8fafcff)),
        );

    let header = div()
        .id("preview-header")
        .w_full()
        .px_4()
        .py_3()
        .rounded(px(10.0))
        .bg(rgba(0x141820cc))
        .border_1()
        .border_color(rgba(0xffffff1a))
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
                .gap(px(2.0))
                .flex_1()
                .min_w_0()
                .child(title_row)
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgba(0xcbd5e1cc))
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

    let prev_btn = div()
        .id("preview-prev-btn")
        .role(Role::Button)
        .test_support()
        .aria_label("上一张")
        .size(px(36.0))
        .rounded(px(18.0))
        .bg(rgba(0x181c24cc))
        .border_1()
        .border_color(rgba(0xffffff22))
        .opacity(if can_prev { 1.0 } else { 0.3 })
        .when(can_prev, |d| d.hover(|style| style.bg(rgba(0x334155e6))))
        .flex()
        .items_center()
        .justify_center()
        .tooltip(ui_tooltip("上一张 (←)"))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            if can_prev {
                this.step_preview(-1, window, cx);
            }
        }))
        .child(
            Icon::new(IconName::ChevronLeft)
                .small()
                .text_color(rgba(0xf8fafcff)),
        );

    let next_btn = div()
        .id("preview-next-btn")
        .role(Role::Button)
        .test_support()
        .aria_label("下一张")
        .size(px(36.0))
        .rounded(px(18.0))
        .bg(rgba(0x181c24cc))
        .border_1()
        .border_color(rgba(0xffffff22))
        .opacity(if can_next { 1.0 } else { 0.3 })
        .when(can_next, |d| d.hover(|style| style.bg(rgba(0x334155e6))))
        .flex()
        .items_center()
        .justify_center()
        .tooltip(ui_tooltip("下一张 (→)"))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            if can_next {
                this.step_preview(1, window, cx);
            }
        }))
        .child(
            Icon::new(IconName::ChevronRight)
                .small()
                .text_color(rgba(0xf8fafcff)),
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
                    .rounded(px(8.0))
                    .object_fit(ObjectFit::Contain),
            )
            .into_any_element()
    } else if preview.original_error.is_some() {
        div()
            .id("preview-image-surface")
            .size(px(240.0))
            .rounded(px(8.0))
            .bg(rgba(0x181c24cc))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                Icon::new(IconName::TriangleAlert)
                    .small()
                    .text_color(rgba(0xfca5a5ff)),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgba(0xe2e8f0ff))
                    .child("图片加载失败"),
            )
            .into_any_element()
    } else {
        div()
            .id("preview-image-surface")
            .size(px(240.0))
            .rounded(px(8.0))
            .bg(rgba(0x181c24cc))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                Icon::new(IconName::Loader)
                    .small()
                    .text_color(rgba(0xcbd5e1ff)),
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
        .rounded(px(10.0))
        .bg(rgba(0x141820e6))
        .border_1()
        .border_color(rgba(0xffffff22))
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(
            div()
                .id("preview-apply-btn")
                .role(Role::Button)
                .test_support()
                .aria_label("设为壁纸")
                .h(px(30.0))
                .px_3()
                .rounded(px(6.0))
                .bg(rgba(0xf8fafcff))
                .hover(|style| style.bg(rgba(0xe2e8f0ff)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .text_size(px(12.0))
                .text_color(rgba(0x0f172aff))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.on_click_apply_item(item_for_apply.clone(), cx);
                }))
                .child(Icon::default().path("icons/monitor.svg").xsmall())
                .child("设为壁纸"),
        )
        .child(
            div()
                .id("preview-lockscreen-btn")
                .role(Role::Button)
                .test_support()
                .aria_label(if is_lock_applying {
                    "正在设置锁屏"
                } else {
                    "设为锁屏"
                })
                .h(px(30.0))
                .px_3()
                .rounded(px(6.0))
                .bg(rgba(0x26303bd9))
                .when(!is_lock_applying, |d| {
                    d.hover(|style| style.bg(rgba(0x394653f2)))
                })
                .opacity(if is_lock_applying { 0.55 } else { 1.0 })
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .text_size(px(12.0))
                .text_color(rgba(0xf8fafcff))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if !is_lock_applying {
                        this.apply_lock_screen_item(item_for_lock.clone(), cx);
                    }
                }))
                .child(
                    Icon::default()
                        .path(if is_lock_applying {
                            "icons/loader.svg"
                        } else {
                            "icons/lock.svg"
                        })
                        .xsmall()
                        .text_color(rgba(0xf8fafcff)),
                )
                .child(if is_lock_applying {
                    "设置中…"
                } else {
                    "设为锁屏"
                }),
        )
        .child(
            div()
                .id("preview-download-btn")
                .role(Role::Button)
                .test_support()
                .aria_label(if is_downloading {
                    "正在下载图片"
                } else {
                    "下载原图"
                })
                .h(px(30.0))
                .px_3()
                .rounded(px(6.0))
                .bg(rgba(0x26303bd9))
                .hover(|style| style.bg(rgba(0x394653f2)))
                .opacity(if is_downloading { 0.55 } else { 1.0 })
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .text_size(px(12.0))
                .text_color(rgba(0xf8fafcff))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if !is_downloading {
                        this.download_wallpaper(item_for_download.clone(), cx);
                    }
                }))
                .child(
                    Icon::default()
                        .path(if is_downloading {
                            "icons/loader.svg"
                        } else {
                            "icons/download.svg"
                        })
                        .xsmall()
                        .text_color(rgba(0xf8fafcff)),
                )
                .child(if is_downloading {
                    "下载中…"
                } else {
                    "下载原图"
                }),
        )
        .child(
            div()
                .id("preview-fav-btn")
                .role(Role::Button)
                .test_support()
                .aria_label(if is_fav { "取消收藏" } else { "收藏" })
                .h(px(30.0))
                .px_3()
                .rounded(px(6.0))
                .bg(rgba(0x26303bd9))
                .hover(|style| style.bg(rgba(0x394653f2)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .text_size(px(12.0))
                .text_color(rgba(0xf8fafcff))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_favorite_item(item_for_fav.clone(), cx);
                }))
                .child(
                    Icon::new(if is_fav {
                        IconName::StarFill
                    } else {
                        IconName::Star
                    })
                    .xsmall()
                    .text_color(if is_fav {
                        rgba(0xf59e0bff)
                    } else {
                        rgba(0xf8fafcff)
                    }),
                )
                .child(if is_fav { "已收藏" } else { "收藏" }),
        )
        .child(
            div()
                .id("preview-ban-btn")
                .role(Role::Button)
                .test_support()
                .aria_label("拉黑壁纸")
                .h(px(30.0))
                .px_3()
                .rounded(px(6.0))
                .bg(rgba(0x26303bd9))
                .hover(|style| style.bg(rgba(0x7f1d1de6)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .text_size(px(12.0))
                .text_color(rgba(0xf8fafcff))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.blacklist_preview_item(window, cx);
                }))
                .child(
                    Icon::new(IconName::Ban)
                        .xsmall()
                        .text_color(rgba(0xf8fafcff)),
                )
                .child("拉黑"),
        );

    if let Some(path) = reveal_path {
        action_bar = action_bar.child(
            div()
                .id("preview-reveal-btn")
                .role(Role::Button)
                .test_support()
                .aria_label("打开位置")
                .h(px(30.0))
                .px_3()
                .rounded(px(6.0))
                .bg(rgba(0x26303bd9))
                .hover(|style| style.bg(rgba(0x394653f2)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .text_size(px(12.0))
                .text_color(rgba(0xf8fafcff))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.reveal_file(&path, cx);
                }))
                .child(
                    Icon::default()
                        .path("icons/folder-open.svg")
                        .xsmall()
                        .text_color(rgba(0xf8fafcff)),
                )
                .child("打开位置"),
        );
    }

    if let Some(url) = source_url {
        action_bar = action_bar.child(
            div()
                .id("preview-source-btn")
                .role(Role::Button)
                .test_support()
                .aria_label("查看出处")
                .h(px(30.0))
                .px_3()
                .rounded(px(6.0))
                .bg(rgba(0x26303bd9))
                .hover(|style| style.bg(rgba(0x394653f2)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .text_size(px(12.0))
                .text_color(rgba(0xf8fafcff))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_attribution_url(&url, cx);
                }))
                .child("出处 ↗"),
        );
    }

    div()
        .id("preview-overlay")
        .role(Role::Dialog)
        .test_support()
        .aria_label("壁纸预览")
        .absolute()
        .inset_0()
        .p_4()
        .bg(rgba(0x090b10d9))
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
        .into_any_element()
}

trait PreviewWhenExt: Sized {
    fn when(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }
}

impl<T> PreviewWhenExt for T {}
