use app_core::CacheStats;
use app_domain::{
    ProxyMode, RotationInterval, RotationSource, ThemeMode, WallpaperFitMode, WallhavenSorting,
    WindowBackdropMode,
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::{
    Context, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px,
};

use crate::theme::FluentTokens;
use crate::views::main_window::MainWindow;

pub fn render_settings(
    view: &MainWindow,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;

    let cfg = view.config_snapshot();
    let stats = view.cache_stats.clone();
    let (l1_entries, l1_bytes) = view.l1_stats(cx);
    let fg = tokens.text;
    let muted_fg = tokens.muted;
    let border = tokens.border;
    let card_bg = tokens.surface;

    let section = |title: &'static str, body: gpui_kit::Div| {
        div()
            .w_full()
            .p_4()
            .rounded(px(10.0))
            .bg(card_bg)
            .border_1()
            .border_color(border)
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_sm().text_color(fg).child(title))
            .child(body)
    };

    // --- Rotation section ---
    let mut interval_row = div().flex().flex_row().flex_wrap().gap_2();
    for interval in RotationInterval::ALL {
        let active = cfg.rotation_interval == *interval;
        let iv = *interval;
        let btn = Button::new(SharedString::from(format!("rot-interval-{iv:?}")))
            .xsmall()
            .label(interval.label())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_rotation_interval(iv, cx);
            }));
        interval_row = interval_row.child(if active { btn.primary() } else { btn.outline() });
    }

    let mut source_row = div().flex().flex_row().flex_wrap().gap_2();
    for src in RotationSource::ALL {
        let active = cfg.rotation_source == *src;
        let s = *src;
        let btn = Button::new(SharedString::from(format!("rot-source-{s:?}")))
            .xsmall()
            .label(src.label())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_rotation_source(s, cx);
            }));
        source_row = source_row.child(if active { btn.primary() } else { btn.outline() });
    }

    let mut fit_row = div().flex().flex_row().flex_wrap().gap_2();
    for fit in WallpaperFitMode::ALL {
        let active = cfg.default_fit == *fit;
        let f = *fit;
        let btn = Button::new(SharedString::from(format!("fit-{f:?}")))
            .xsmall()
            .label(fit.label())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_default_fit(f, cx);
            }));
        fit_row = fit_row.child(if active { btn.primary() } else { btn.outline() });
    }

    let rotation_sec = section(
        "自动轮换",
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(div().text_sm().text_color(fg).child("启用定时自动轮换"))
                    .child(
                        Switch::new("switch-rotation-enabled")
                            .checked(cfg.rotation_enabled)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.set_rotation_enabled(*checked, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(div().text_sm().text_color(fg).child("全屏游戏/演示时自动避让"))
                    .child(
                        Switch::new("switch-skip-fullscreen")
                            .checked(cfg.skip_fullscreen)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.set_skip_fullscreen(*checked, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(muted_fg).child("轮换间隔"))
                    .child(interval_row),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(muted_fg).child("轮换来源"))
                    .child(source_row),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(muted_fg).child("默认适应模式"))
                    .child(fit_row),
            ),
    );

    // --- Cache section ---
    let cache_sec = section(
        "存储与缓存",
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_sm().text_color(fg).child(format!(
                                "L2 缩略图：{}（{} 张） · L3 原图：{}（含受收藏保护 {}）",
                                CacheStats::format_mb(stats.thumb_bytes),
                                stats.thumb_count,
                                CacheStats::format_mb(stats.original_bytes),
                                CacheStats::format_mb(stats.protected_original_bytes),
                            )))
                            .child(div().text_xs().text_color(muted_fg).child(format!(
                                "L1 内存活跃纹理：{l1_entries} 张 · {}（关闭窗口时自动清空）",
                                CacheStats::format_mb(l1_bytes as u64),
                            ))),
                    )
                    .child(
                        Button::new("clear-cache-btn")
                            .danger()
                            .small()
                            .label("一键清理缓存")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.clear_disk_cache(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_xs()
                            .text_color(muted_fg)
                            .child("L2 缩略图上限")
                            .child(format!("{} MB", cfg.thumb_cache_limit_mb)),
                    )
                    .child(Slider::new(&view.thumb_limit_slider).horizontal()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_xs()
                            .text_color(muted_fg)
                            .child("L3 原图目录上限（自动保留收藏与当前壁纸）")
                            .child(format!("{} MB", cfg.original_cache_limit_mb)),
                    )
                    .child(Slider::new(&view.original_limit_slider).horizontal()),
            ),
    );

    // --- Wallhaven BYOK section ---
    let mut wh_sort_row = div().flex().flex_row().flex_wrap().gap_2();
    for s in WallhavenSorting::ALL {
        let active = cfg.wallhaven_sorting == *s;
        let sorting = *s;
        let btn = Button::new(SharedString::from(format!("wh-default-sort-{sorting:?}")))
            .xsmall()
            .label(s.label())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_wallhaven_sorting(sorting, cx);
            }));
        wh_sort_row = wh_sort_row.child(if active { btn.primary() } else { btn.outline() });
    }

    let wh_sec = section(
        "在线图源 API Keys（BYOK 模式）",
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child("Wallhaven：默认免 Key 仅检索 SFW；填写 Key 解锁高级过滤。"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .child(Input::new(&view.wallhaven_key_input).mask_toggle()),
                            )
                            .child(
                                Button::new("save-wh-key-btn")
                                    .primary()
                                    .small()
                                    .label("保存")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.save_wallhaven_key(cx);
                                    })),
                            ),
                    )
                    .child(wh_sort_row),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child("Pexels API Key（展示摄影师归属署名）"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .child(Input::new(&view.pexels_key_input).mask_toggle()),
                            )
                            .child(
                                Button::new("save-pexels-key-btn")
                                    .outline()
                                    .small()
                                    .label("保存")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.save_pexels_key(cx);
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child("Unsplash Access Key（展示 UTM 归属并在应用时上报下载事件）"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .child(Input::new(&view.unsplash_key_input).mask_toggle()),
                            )
                            .child(
                                Button::new("save-unsplash-key-btn")
                                    .outline()
                                    .small()
                                    .label("保存")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.save_unsplash_key(cx);
                                    })),
                            ),
                    ),
            ),
    );

    // --- Local folders section ---
    let mut folder_list = div().flex().flex_col().gap_2();
    if cfg.local_folder_paths.is_empty() {
        folder_list = folder_list.child(
            div()
                .text_xs()
                .text_color(muted_fg)
                .child("尚未配置本地壁纸目录"),
        );
    } else {
        for (idx, folder) in cfg.local_folder_paths.iter().enumerate() {
            let folder_clone = folder.clone();
            folder_list = folder_list.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_1()
                    .rounded(px(6.0))
                    .bg(cx.theme().muted)
                    .child(
                        div()
                            .text_xs()
                            .text_color(fg)
                            .truncate()
                            .child(folder.display().to_string()),
                    )
                    .child(
                        Button::new(SharedString::from(format!("remove-local-dir-{idx}")))
                            .ghost()
                            .xsmall()
                            .label("移除")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_local_folder(&folder_clone, cx);
                            })),
                    ),
            );
        }
    }

    let local_sec = section(
        "本地图库目录",
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(folder_list)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&view.local_folder_input)))
                    .child(
                        Button::new("add-local-dir-btn")
                            .outline()
                            .small()
                            .label("添加目录")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.add_local_folder_from_input(cx);
                            })),
                    ),
            ),
    );

    // --- Proxy section ---
    let mut proxy_row = div().flex().flex_row().flex_wrap().gap_2();
    for mode in ProxyMode::ALL {
        let active = cfg.proxy_mode == *mode;
        let m = *mode;
        let btn = Button::new(SharedString::from(format!("proxy-mode-{m:?}")))
            .xsmall()
            .label(mode.label())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_proxy_mode(m, cx);
            }));
        proxy_row = proxy_row.child(if active { btn.primary() } else { btn.outline() });
    }

    let proxy_sec = section(
        "网络代理",
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(proxy_row)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&view.proxy_url_input)))
                    .child(
                        Button::new("save-proxy-btn")
                            .primary()
                            .small()
                            .label("保存并应用")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_proxy_settings(cx);
                            })),
                    ),
            ),
    );

    // --- System & Appearance section ---
    let mut theme_row = div().flex().flex_row().flex_wrap().gap_2();
    for mode in ThemeMode::ALL {
        let active = cfg.theme_mode == *mode;
        let m = *mode;
        let btn = Button::new(SharedString::from(format!("theme-mode-{m:?}")))
            .xsmall()
            .label(mode.label())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_theme_mode(m, cx);
            }));
        theme_row = theme_row.child(if active { btn.primary() } else { btn.outline() });
    }

    let mut backdrop_row = div().flex().flex_row().flex_wrap().gap_2();
    for mode in WindowBackdropMode::ALL {
        let active = cfg.backdrop_mode == *mode;
        let m = *mode;
        let btn = Button::new(SharedString::from(format!("backdrop-mode-{m:?}")))
            .xsmall()
            .label(mode.label())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.set_backdrop_mode(m, window, cx);
            }));
        backdrop_row = backdrop_row.child(if active { btn.primary() } else { btn.outline() });
    }

    let system_sec = section(
        "外观与系统（Windows 11）",
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(muted_fg).child("界面主题"))
                    .child(theme_row),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(muted_fg).child("窗口材质（DWM Backdrop）"))
                    .child(backdrop_row),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .text_color(fg)
                            .child("随系统深浅色自动切换对应亮度壁纸"),
                    )
                    .child(
                        Switch::new("switch-sync-wallpaper-theme")
                            .checked(cfg.sync_wallpaper_with_theme)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.set_sync_wallpaper_with_theme(*checked, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(muted_fg).child("浅色模式搜索偏好（可选）"))
                            .child(Input::new(&view.light_kw_input)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(muted_fg).child("深色模式搜索偏好（可选）"))
                            .child(Input::new(&view.dark_kw_input)),
                    )
                    .child(
                        Button::new("save-theme-kw-btn")
                            .outline()
                            .small()
                            .label("保存")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_theme_keywords(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .text_color(fg)
                            .child("开机自启（HKCU\\...\\Run）"),
                    )
                    .child(
                        Switch::new("switch-autostart")
                            .checked(cfg.autostart)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.set_autostart(*checked, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(format!("日志目录：{}", view.logs_dir().display())),
                    )
                    .child(
                        Button::new("open-logs-btn")
                            .outline()
                            .small()
                            .label("打开日志目录")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_logs_dir(cx);
                            })),
                    ),
            ),
    );

    div()
        .id("settings-scroll")
        .flex_1()
        .w_full()
        .min_h_0()
        .overflow_y_scroll()
        .test_support()
        .child(
            div()
                .w_full()
                .max_w(px(760.0))
                .pb_8()
                .flex()
                .flex_col()
                .gap_4()
                .child(rotation_sec)
                .child(cache_sec)
                .child(system_sec)
                .child(wh_sec)
                .child(local_sec)
                .child(proxy_sec),
        )
        .into_any_element()
}
