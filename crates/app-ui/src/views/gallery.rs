use std::rc::Rc;

use app_core::WallpaperItem;
use gpui_kit::base::v_virtual_list;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _};
use gpui_kit::{
    Context, InteractiveElement as _, ObjectFit, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, TestSupportExt as _, Window,
    div, img, px, size,
};

use crate::views::main_window::{MainWindow, NavTab};

const SIDEBAR_WIDTH_PX: f32 = 216.0;
const CONTENT_PADDING_PX: f32 = 40.0;
const CARD_GAP_PX: f32 = 16.0;
const MIN_CARD_WIDTH_PX: f32 = 250.0;
const CARD_FOOTER_HEIGHT_PX: f32 = 78.0;

pub fn render_gallery(
    view: &mut MainWindow,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let items = view.visible_items();
    if items.is_empty() {
        return render_empty_state(view, cx);
    }

    let available_w = (f32::from(window.viewport_size().width) - SIDEBAR_WIDTH_PX - CONTENT_PADDING_PX)
        .max(MIN_CARD_WIDTH_PX);
    let cols = (((available_w + CARD_GAP_PX) / (MIN_CARD_WIDTH_PX + CARD_GAP_PX)).floor() as usize)
        .clamp(1, 5);
    let card_w = ((available_w - CARD_GAP_PX * (cols as f32 - 1.0)) / cols as f32).max(200.0);
    let aspect = view.target_card_aspect();
    let img_h = (card_w / aspect).round().max(110.0);
    let row_h = img_h + CARD_FOOTER_HEIGHT_PX + CARD_GAP_PX;
    let row_count = items.len().div_ceil(cols);

    // Precompute row sizes for `v_virtual_list`.
    let row_sizes = Rc::new(vec![size(px(available_w), px(row_h)); row_count]);
    let items_rc = Rc::new(items);
    let has_more = view.current_has_more();
    let is_loading = view.loading;

    let list_el = v_virtual_list(
        cx.entity(),
        "gallery-virtual-grid",
        row_sizes,
        move |this, range, _window, cx| {
            let mut rows = Vec::with_capacity(range.len());
            for row_ix in range {
                let start = row_ix * cols;
                let end = (start + cols).min(items_rc.len());
                let slice = &items_rc[start..end];

                // Lazily trigger L2 thumbnail loads ONLY for currently visible rows.
                for item in slice {
                    this.request_thumbnail_if_needed(item, cx);
                }

                let mut row_div = div()
                    .id(("gallery-row", row_ix))
                    .w_full()
                    .h(px(row_h))
                    .pb(px(CARD_GAP_PX))
                    .flex()
                    .flex_row()
                    .gap(px(CARD_GAP_PX));

                for item in slice {
                    row_div = row_div.child(render_card(this, item, card_w, img_h, cx));
                }
                // Fill trailing empty slots so cards keep uniform widths.
                for pad in slice.len()..cols {
                    row_div = row_div.child(div().id(("gallery-pad", row_ix * 10 + pad)).flex_1());
                }

                rows.push(row_div);
            }
            rows
        },
    )
    .track_scroll(&view.gallery_scroll)
    .flex_1()
    .size_full();

    let mut wrapper = div()
        .id("gallery-container")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(list_el);

    if has_more {
        wrapper = wrapper.child(
            div()
                .w_full()
                .pt_2()
                .pb_1()
                .flex()
                .justify_center()
                .child(
                    Button::new("load-more-btn")
                        .outline()
                        .small()
                        .label(if is_loading { "加载中..." } else { "加载更多" })
                        .disabled(is_loading)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.load_next_page(cx);
                        })),
                ),
        );
    }

    wrapper.into_any_element()
}

fn render_card(
    view: &MainWindow,
    item: &WallpaperItem,
    card_w: f32,
    img_h: f32,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let is_fav = view.is_favorite(&item.key);
    let is_current = view.is_current(&item.key);
    let thumb_path = view.thumb_path(&item.key).cloned();
    let badge = item.resolution_badge();
    let dims = item.dimensions_label();
    let key = item.key.clone();
    let item_for_apply = item.clone();
    let item_for_fav = item.clone();
    let key_for_ban = item.key.clone();
    let border_color = if is_current {
        cx.theme().primary
    } else {
        cx.theme().border
    };
    let card_bg = cx.theme().background;
    let muted_bg = cx.theme().muted;
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let primary_fg = cx.theme().primary_foreground;
    let primary_bg = cx.theme().primary;

    let preview = if let Some(path) = thumb_path {
        div()
            .relative()
            .w_full()
            .h(px(img_h))
            .bg(muted_bg)
            .overflow_hidden()
            .child(
                img(path)
                    .image_cache(&view.l1_cache)
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Cover),
            )
    } else {
        div()
            .relative()
            .w_full()
            .h(px(img_h))
            .bg(muted_bg)
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(Icon::new(IconName::Loader).small().text_color(muted_fg))
                    .child(div().text_xs().text_color(muted_fg).child("缩略图加载中")),
            )
    };

    let preview_with_badges = preview
        .child(
            div()
                .absolute()
                .top_2()
                .left_2()
                .px_2()
                .py(px(2.0))
                .rounded(px(4.0))
                .bg(gpui_kit::rgba(0x0f172acc))
                .text_xs()
                .text_color(gpui_kit::rgba(0xf8fafcff))
                .child(format!("{badge} · {dims}")),
        )
        .when_some(is_current.then_some(()), |d, ()| {
            d.child(
                div()
                    .absolute()
                    .top_2()
                    .right_2()
                    .px_2()
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(primary_bg)
                    .text_xs()
                    .text_color(primary_fg)
                    .child("当前"),
            )
        });

    let apply_id = SharedString::from(format!("apply-{key}"));
    let fav_id = SharedString::from(format!("fav-{key}"));
    let ban_id = SharedString::from(format!("ban-{key}"));
    let card_id = SharedString::from(format!("card-{key}"));

    div()
        .id(card_id)
        .w(px(card_w))
        .flex_1()
        .rounded(px(8.0))
        .border_1()
        .border_color(border_color)
        .bg(card_bg)
        .overflow_hidden()
        .flex()
        .flex_col()
        .test_support()
        .child(preview_with_badges)
        .child(
            div()
                .h(px(CARD_FOOTER_HEIGHT_PX))
                .px_3()
                .py_2()
                .flex()
                .flex_col()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            div()
                                .text_sm()
                                .text_color(fg)
                                .truncate()
                                .child(item.title.clone()),
                        )
                        .when_some(item.author_name.clone(), |d, author| {
                            let src = match item.provider_id.as_str() {
                                "pexels" => "Pexels",
                                "unsplash" => "Unsplash",
                                _ => item.provider_id.as_str(),
                            };
                            d.child(
                                div()
                                    .id(SharedString::from(format!("attr-{key}")))
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .truncate()
                                    .test_support()
                                    .aria_label(format!("Photo by {author} · {src}"))
                                    .child(format!("Photo by {author} · {src}")),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .child(
                            Button::new(apply_id)
                                .primary()
                                .xsmall()
                                .label("应用")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.on_click_apply_item(item_for_apply.clone(), cx);
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .child(
                                    Button::new(fav_id)
                                        .ghost()
                                        .xsmall()
                                        .icon(if is_fav {
                                            IconName::StarFill
                                        } else {
                                            IconName::Star
                                        })
                                        .label(if is_fav { "已收藏" } else { "收藏" })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_favorite_item(item_for_fav.clone(), cx);
                                        })),
                                )
                                .child(
                                    Button::new(ban_id)
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Ban)
                                        .label("拉黑")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.blacklist_item(&key_for_ban, cx);
                                        })),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

fn render_empty_state(
    view: &MainWindow,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let muted_fg = cx.theme().muted_foreground;
    let fg = cx.theme().foreground;
    let (title, desc, action_label, action_tab) = if view.loading {
        ("正在加载壁纸...", "正在获取壁纸列表，请稍候", None, None)
    } else {
        match view.active_tab {
            NavTab::Bing => (
                "暂无 Bing 每日壁纸",
                "请检查网络连接或代理设置后点击重试",
                Some("重新加载"),
                None,
            ),
            NavTab::Wallhaven => (
                "未找到匹配的壁纸",
                "可以尝试更换搜索关键词、关闭屏幕筛选或检查代理设置",
                Some("重新加载"),
                None,
            ),
            NavTab::Pexels => (
                "尚未加载 Pexels 壁纸",
                "请先在设置中填写个人 Pexels API Key（BYOK 模式，遵守归属署名规范）",
                Some("前往设置填写 Key"),
                Some(NavTab::Settings),
            ),
            NavTab::Unsplash => (
                "尚未加载 Unsplash 壁纸",
                "请先在设置中填写个人 Unsplash Access Key（BYOK 模式，应用时自动上报下载事件）",
                Some("前往设置填写 Key"),
                Some(NavTab::Settings),
            ),
            NavTab::Local => (
                "尚未添加本地壁纸",
                "前往设置添加本地壁纸目录，自动按分辨率筛选横屏图片",
                Some("前往设置添加目录"),
                Some(NavTab::Settings),
            ),
            NavTab::Favorites => (
                "收藏夹还是空的",
                "浏览 Bing、Wallhaven 或本地图库时点击「收藏」即可保存到这里",
                Some("浏览 Bing 每日"),
                Some(NavTab::Bing),
            ),
            NavTab::History => (
                "暂无应用历史",
                "应用过壁纸后，最近 50 条记录会保留在这里以便快速回退",
                Some("浏览 Bing 每日"),
                Some(NavTab::Bing),
            ),
            NavTab::Settings => ("", "", None, None),
        }
    };

    div()
        .id("gallery-empty-state")
        .flex_1()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
        .test_support()
        .aria_label(title)
        .child(Icon::new(IconName::Info).text_color(muted_fg))
        .child(div().text_base().text_color(fg).child(title))
        .child(div().text_sm().text_color(muted_fg).child(desc))
        .when_some(action_label, |d, label| {
            d.child(
                Button::new("empty-action-btn")
                    .primary()
                    .small()
                    .label(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(tab) = action_tab {
                            this.switch_tab(tab, cx);
                        } else {
                            this.reload_active_tab(cx);
                        }
                    })),
            )
        })
        .into_any_element()
}

trait FluentWhenExt: Sized {
    fn when_some<T>(self, opt: Option<T>, f: impl FnOnce(Self, T) -> Self) -> Self {
        if let Some(v) = opt { f(self, v) } else { self }
    }
}

impl<T> FluentWhenExt for T {}
