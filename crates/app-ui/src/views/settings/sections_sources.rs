use app_domain::{AppConfig, ProxyMode, WallhavenSorting};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::{
    Context, Focusable as _, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div,
};

use crate::theme::FluentTokens;
use crate::views::main_window::MainWindow;
use crate::views::primitives::{FONT_CAPTION_PX, rem_px};

use super::SettingsCategory;
use super::primitives::{
    SegmentOption, SettingSection, SettingsQuery, push_section_if_non_empty, render_row,
    render_row_with_tooltip, render_segmented_group, render_stacked_row,
};

pub(super) fn append_sources(
    view: &MainWindow,
    cfg: &AppConfig,
    tokens: FluentTokens,
    query: &SettingsQuery,
    cx: &mut Context<MainWindow>,
    sections: &mut Vec<SettingSection>,
) {
    let mut wh_rows = Vec::new();
    if query.matches("图源 wallhaven 默认排序 榜单 热门 最新 随机") {
        let wh_sort_items = WallhavenSorting::ALL
            .iter()
            .map(|sorting| {
                let s = *sorting;
                SegmentOption {
                    id: SharedString::from(format!("wh-default-sort-{s:?}")),
                    label: s.label(),
                    active: cfg.wallhaven_sorting == s,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| {
                        this.set_wallhaven_sorting(s, cx);
                    })),
                }
            })
            .collect();
        wh_rows.push(render_row(
            "icons/images.svg",
            "默认排序",
            "打开 Wallhaven 时的初始列表顺序",
            render_segmented_group(wh_sort_items, tokens),
            tokens,
        ));
    }
    if query.matches("图源 wallhaven api key 密钥") {
        let wh_dirty =
            view.wallhaven_key_input.read(cx).value().trim() != cfg.wallhaven_api_key.trim();
        wh_rows.push(render_stacked_row(
            "icons/eye-off.svg",
            "API Key（可选）",
            "留空仅浏览常规内容",
            Some(
                Button::new("save-wh-key-btn")
                    .primary()
                    .small()
                    .label("保存")
                    .disabled(!wh_dirty)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.save_wallhaven_key(cx);
                    }))
                    .into_any_element(),
            ),
            Input::new(&view.wallhaven_key_input)
                .small()
                .mask_toggle()
                .aria_label("Wallhaven API Key")
                .into_any_element(),
            tokens,
        ));
    }
    if query.matches("图源 wallhaven 分级 purity sfw sketchy nsfw 内容过滤") {
        if !cfg.wallhaven_api_key.is_empty() {
            let purity_bytes = cfg.wallhaven_purity.as_bytes();
            let purity_items = [(0usize, "SFW"), (1usize, "Sketchy"), (2usize, "NSFW")]
                .into_iter()
                .map(|(bit, label)| {
                    let active = purity_bytes.get(bit).copied() == Some(b'1');
                    SegmentOption {
                        id: SharedString::from(format!("wh-purity-{bit}")),
                        label,
                        active,
                        on_click: Box::new(cx.listener(move |this, _, _, cx| {
                            this.toggle_wallhaven_purity_bit(bit, cx);
                        })),
                    }
                })
                .collect();
            wh_rows.push(render_row(
                "icons/eye.svg",
                "内容分级",
                "至少保留 1 项；留空 Key 时仅 SFW",
                render_segmented_group(purity_items, tokens),
                tokens,
            ));
        } else {
            wh_rows.push(render_row(
                "icons/eye.svg",
                "内容分级",
                "填写 API Key 后可切换 SFW / Sketchy / NSFW",
                Button::new("wh-focus-key-btn")
                    .outline()
                    .small()
                    .label("填写 API Key")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.wallhaven_key_input
                            .read(cx)
                            .focus_handle(cx)
                            .focus(window, cx);
                    }))
                    .into_any_element(),
                tokens,
            ));
        }
    }
    push_section_if_non_empty(
        sections,
        SettingsCategory::Sources,
        "Wallhaven",
        None,
        wh_rows,
    );

    if query.matches("图源 pexels api key 密钥 摄影师") {
        let px_dirty = view.pexels_key_input.read(cx).value().trim() != cfg.pexels_api_key.trim();
        push_section_if_non_empty(
            sections,
            SettingsCategory::Sources,
            "Pexels",
            None,
            vec![render_stacked_row(
                "icons/eye-off.svg",
                "API Key",
                "使用个人 Key，界面保留摄影师署名",
                Some(
                    Button::new("save-pexels-key-btn")
                        .primary()
                        .small()
                        .label("保存")
                        .disabled(!px_dirty)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.save_pexels_key(cx);
                        }))
                        .into_any_element(),
                ),
                Input::new(&view.pexels_key_input)
                    .small()
                    .mask_toggle()
                    .aria_label("Pexels API Key")
                    .into_any_element(),
                tokens,
            )],
        );
    }

    if query.matches("图源 unsplash access key 密钥 署名 下载上报") {
        let us_dirty =
            view.unsplash_key_input.read(cx).value().trim() != cfg.unsplash_access_key.trim();
        push_section_if_non_empty(
            sections,
            SettingsCategory::Sources,
            "Unsplash",
            None,
            vec![render_stacked_row(
                "icons/eye-off.svg",
                "Access Key",
                "需保留署名，应用壁纸时自动上报下载",
                Some(
                    Button::new("save-unsplash-key-btn")
                        .primary()
                        .small()
                        .label("保存")
                        .disabled(!us_dirty)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.save_unsplash_key(cx);
                        }))
                        .into_any_element(),
                ),
                Input::new(&view.unsplash_key_input)
                    .small()
                    .mask_toggle()
                    .aria_label("Unsplash Access Key")
                    .into_any_element(),
                tokens,
            )],
        );
    }
}

pub(super) fn append_local(
    view: &MainWindow,
    cfg: &AppConfig,
    tokens: FluentTokens,
    query: &SettingsQuery,
    cx: &mut Context<MainWindow>,
    sections: &mut Vec<SettingSection>,
) {
    let mut local_rows = Vec::new();
    if cfg.local_folder_paths.is_empty() {
        if query.matches("本地 壁纸目录 文件夹 暂无") {
            local_rows.push(render_row(
                "icons/folder.svg",
                "暂无本地目录",
                "添加后可浏览 jpg、png、webp 横屏图片",
                div().into_any_element(),
                tokens,
            ));
        }
    } else {
        for folder in &cfg.local_folder_paths {
            let path_text = folder.display().to_string();
            if !query.matches(&format!("本地 壁纸目录 文件夹 {path_text}")) {
                continue;
            }
            let folder_hash = app_core::stable_hash_hex(&path_text);
            let folder_open = folder.clone();
            let folder_clone = folder.clone();
            local_rows.push(render_row_with_tooltip(
                SharedString::from(format!("local-dir-row-{folder_hash}")),
                "icons/folder.svg",
                "已添加目录",
                path_text,
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(SharedString::from(format!("open-local-dir-{folder_hash}")))
                            .outline()
                            .small()
                            .label("打开")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_dir(&folder_open, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!(
                            "remove-local-dir-{folder_hash}"
                        )))
                        .ghost()
                        .small()
                        .label("移除")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.remove_local_folder(&folder_clone, cx);
                        })),
                    )
                    .into_any_element(),
                tokens,
            ));
        }
    }

    if query.matches("本地 添加目录 浏览 文件夹 路径") {
        let local_input_empty = view.local_folder_input.read(cx).value().trim().is_empty();
        local_rows.push(render_stacked_row(
            "icons/plus.svg",
            "添加目录",
            "输入文件夹路径，或通过系统窗口选择",
            None,
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&view.local_folder_input)
                            .small()
                            .aria_label("本地壁纸目录路径"),
                    ),
                )
                .child(
                    Button::new("browse-local-dir-btn")
                        .outline()
                        .small()
                        .label(if view.folder_picker_open {
                            "选择中…"
                        } else {
                            "浏览…"
                        })
                        .disabled(view.folder_picker_open)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.browse_local_folder(window, cx);
                        })),
                )
                .child(
                    Button::new("add-local-dir-btn")
                        .primary()
                        .small()
                        .label("添加")
                        .disabled(local_input_empty)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.add_local_folder_from_input(cx);
                        })),
                )
                .into_any_element(),
            tokens,
        ));
    }

    push_section_if_non_empty(
        sections,
        SettingsCategory::Local,
        "壁纸目录",
        None,
        local_rows,
    );
}

pub(super) fn append_network(
    view: &MainWindow,
    cfg: &AppConfig,
    tokens: FluentTokens,
    query: &SettingsQuery,
    cx: &mut Context<MainWindow>,
    sections: &mut Vec<SettingSection>,
) {
    let mut net_rows = Vec::new();
    if query.matches("网络 代理 代理模式 跟随系统 直连 自定义 proxy") {
        let proxy_items = [
            (ProxyMode::System, "跟随系统"),
            (ProxyMode::Direct, "直连"),
            (ProxyMode::Custom, "自定义"),
        ]
        .into_iter()
        .map(|(mode, label)| SegmentOption {
            id: SharedString::from(format!("proxy-mode-{mode:?}")),
            label,
            active: view.proxy_mode_selection == mode,
            on_click: Box::new(cx.listener(move |this, _, _, cx| {
                this.set_proxy_mode(mode, cx);
            })),
        })
        .collect();

        net_rows.push(render_row(
            "icons/globe.svg",
            "代理模式",
            "访问在线图源时使用的网络方式",
            render_segmented_group(proxy_items, tokens),
            tokens,
        ));
    }
    if (view.proxy_mode_selection == ProxyMode::Custom || query.is_searching())
        && query.matches("网络 代理 自定义地址 http socks5 proxy")
    {
        let proxy_val = view.proxy_url_input.read(cx).value();
        let proxy_dirty =
            proxy_val.trim() != cfg.custom_proxy_url.trim() || cfg.proxy_mode != ProxyMode::Custom;
        let mut field = div().w_full().flex().flex_col().gap_1().child(
            Input::new(&view.proxy_url_input)
                .small()
                .aria_label("自定义代理地址"),
        );
        if let Some(err) = view.proxy_url_error.clone() {
            field = field.child(
                div()
                    .id("proxy-url-error")
                    .test_support()
                    .aria_label(err.clone())
                    .text_size(rem_px(FONT_CAPTION_PX))
                    .text_color(cx.theme().danger)
                    .child(err),
            );
        }
        net_rows.push(render_stacked_row(
            "icons/settings.svg",
            "自定义代理地址",
            "支持 HTTP 或 SOCKS5 地址",
            Some(
                Button::new("save-proxy-btn")
                    .primary()
                    .small()
                    .label("保存并应用")
                    .disabled(!proxy_dirty)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.save_proxy_settings(cx);
                    }))
                    .into_any_element(),
            ),
            field.into_any_element(),
            tokens,
        ));
    }
    push_section_if_non_empty(sections, SettingsCategory::Network, "代理", None, net_rows);
}
