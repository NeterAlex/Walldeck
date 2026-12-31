use app_core::CacheStats;
use app_domain::{
    ProxyMode, RotationInterval, RotationSource, ThemeMode, WallhavenSorting, WallpaperFitMode,
    WindowBackdropMode,
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _};
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px,
};

use crate::theme::FluentTokens;
use crate::views::main_window::{MainWindow, ui_tooltip, ui_tooltip_text};

const GITHUB_URL: &str = "https://github.com/NeterAlex/Walldeck";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsCategory {
    #[default]
    Appearance,
    Rotation,
    Sources,
    Local,
    Network,
    Storage,
    System,
    About,
}

impl SettingsCategory {
    pub const ALL: &'static [Self] = &[
        Self::Appearance,
        Self::Rotation,
        Self::Sources,
        Self::Local,
        Self::Network,
        Self::Storage,
        Self::System,
        Self::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Appearance => "外观",
            Self::Rotation => "轮换",
            Self::Sources => "图源",
            Self::Local => "本地",
            Self::Network => "网络",
            Self::Storage => "存储",
            Self::System => "系统",
            Self::About => "关于",
        }
    }

    pub fn id_str(self) -> &'static str {
        match self {
            Self::Appearance => "settings-nav-appearance",
            Self::Rotation => "settings-nav-rotation",
            Self::Sources => "settings-nav-sources",
            Self::Local => "settings-nav-local",
            Self::Network => "settings-nav-network",
            Self::Storage => "settings-nav-storage",
            Self::System => "settings-nav-system",
            Self::About => "settings-nav-about",
        }
    }

    pub fn icon_path(self) -> &'static str {
        match self {
            Self::Appearance => "icons/eye.svg",
            Self::Rotation => "icons/clock.svg",
            Self::Sources => "icons/images.svg",
            Self::Local => "icons/folder.svg",
            Self::Network => "icons/refresh-cw.svg",
            Self::Storage => "icons/folder-open.svg",
            Self::System => "icons/settings.svg",
            Self::About => "icons/info.svg",
        }
    }
}

struct SettingEntry {
    search_text: String,
    element: AnyElement,
}

struct SettingSection {
    category: SettingsCategory,
    title: &'static str,
    header_action: Option<AnyElement>,
    rows: Vec<SettingEntry>,
}

fn matches_query(query: &str, haystack: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let lower = haystack.to_lowercase();
    q.split_whitespace().all(|term| lower.contains(term))
}

fn icon_badge(icon_path: &'static str, tokens: FluentTokens) -> AnyElement {
    div()
        .size(px(28.0))
        .rounded(px(8.0))
        .bg(tokens.segment_track)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .child(
            Icon::default()
                .path(icon_path)
                .xsmall()
                .text_color(tokens.muted),
        )
        .into_any_element()
}

fn render_row_with_tooltip(
    id: impl Into<SharedString>,
    icon_path: &'static str,
    title: &'static str,
    subtitle: impl Into<SharedString>,
    control: AnyElement,
    tokens: FluentTokens,
) -> AnyElement {
    let subtitle = subtitle.into();
    let tip = subtitle.clone();
    div()
        .w_full()
        .px_4()
        .py_3()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .id(id.into())
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .flex_1()
                .min_w_0()
                .tooltip(ui_tooltip_text(tip))
                .child(icon_badge(icon_path, tokens))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(tokens.text)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(tokens.muted)
                                .truncate()
                                .child(subtitle),
                        ),
                ),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

fn render_row(
    icon_path: &'static str,
    title: &'static str,
    subtitle: impl Into<SharedString>,
    control: AnyElement,
    tokens: FluentTokens,
) -> AnyElement {
    let subtitle = subtitle.into();
    let mut text_col = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(2.0))
        .child(
            div()
                .text_size(px(13.0))
                .text_color(tokens.text)
                .child(title),
        );
    if !subtitle.is_empty() {
        text_col = text_col.child(
            div()
                .text_size(px(11.5))
                .text_color(tokens.muted)
                .truncate()
                .child(subtitle),
        );
    }

    div()
        .w_full()
        .px_4()
        .py_3()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .flex_1()
                .min_w_0()
                .child(icon_badge(icon_path, tokens))
                .child(text_col),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

fn render_stacked_row(
    icon_path: &'static str,
    title: &'static str,
    subtitle: impl Into<SharedString>,
    trailing: Option<AnyElement>,
    body: AnyElement,
    tokens: FluentTokens,
) -> AnyElement {
    let subtitle = subtitle.into();
    let mut text_col = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(2.0))
        .child(
            div()
                .text_size(px(13.0))
                .text_color(tokens.text)
                .child(title),
        );
    if !subtitle.is_empty() {
        text_col = text_col.child(
            div()
                .text_size(px(11.5))
                .text_color(tokens.muted)
                .truncate()
                .child(subtitle),
        );
    }

    let mut header = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .flex_1()
                .min_w_0()
                .child(icon_badge(icon_path, tokens))
                .child(text_col),
        );
    if let Some(trailing) = trailing {
        header = header.child(div().flex_none().child(trailing));
    }

    div()
        .w_full()
        .px_4()
        .py_3()
        .flex()
        .flex_col()
        .gap_2()
        .child(header)
        .child(div().pl(px(40.0)).w_full().child(body))
        .into_any_element()
}

fn render_section_card_with_action(
    title: SharedString,
    header_action: Option<AnyElement>,
    rows: Vec<AnyElement>,
    tokens: FluentTokens,
) -> AnyElement {
    let mut card = div()
        .w_full()
        .rounded(px(12.0))
        .bg(tokens.surface)
        .border_1()
        .border_color(tokens.border)
        .overflow_hidden()
        .flex()
        .flex_col();

    for (idx, row) in rows.into_iter().enumerate() {
        let mut wrapper = div().w_full();
        if idx > 0 {
            wrapper = wrapper.border_t_1().border_color(tokens.border);
        }
        card = card.child(wrapper.child(row));
    }

    let mut heading = div()
        .w_full()
        .px_1()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(12.0))
                .text_color(tokens.muted)
                .child(title),
        );
    if let Some(action) = header_action {
        heading = heading.child(action);
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(heading)
        .child(card)
        .into_any_element()
}

fn format_blacklist_label(key: &str) -> (String, String) {
    let (provider, id) = key.split_once(':').unwrap_or(("other", key));
    let label = match provider {
        "bing" | "bing-archive" => "Bing",
        "wallhaven" => "Wallhaven",
        "pexels" => "Pexels",
        "unsplash" => "Unsplash",
        "konachan" => "Konachan",
        "local" => "本地图库",
        other => other,
    };
    (label.to_string(), id.to_string())
}

fn render_segmented_item(
    id: SharedString,
    label: &'static str,
    active: bool,
    tokens: FluentTokens,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .role(Role::Button)
        .test_support()
        .aria_label(label)
        .h(px(26.0))
        .px(px(11.0))
        .rounded(px(7.0))
        .bg(if active {
            tokens.segment_active
        } else {
            gpui_kit::rgba(0x00000000).into()
        })
        .border_1()
        .border_color(if active {
            tokens.border
        } else {
            gpui_kit::rgba(0x00000000).into()
        })
        .when(!active, |d| d.hover(|style| style.bg(tokens.hover)))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.0))
        .text_color(if active { tokens.text } else { tokens.muted })
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

fn render_segmented_track(items: Vec<AnyElement>, tokens: FluentTokens) -> AnyElement {
    let mut track = div()
        .p(px(3.0))
        .rounded(px(9.0))
        .bg(tokens.segment_track)
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(2.0));
    for item in items {
        track = track.child(item);
    }
    track.into_any_element()
}

pub(crate) fn render_settings(
    view: &MainWindow,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> AnyElement {
    let cfg = view.config_snapshot();
    let paths = view.paths_snapshot();
    let stats = view.cache_stats.clone();
    let (l1_entries, l1_bytes) = view.l1_stats(cx);
    let active_category = view.settings_category;
    let search_query = view.settings_search_input.read(cx).value().to_string();
    let is_searching = !search_query.trim().is_empty();

    let mut sections = Vec::new();

    // --- 外观 ---
    if is_searching || active_category == SettingsCategory::Appearance {
        let theme_items = [
            (ThemeMode::Light, "浅色"),
            (ThemeMode::Dark, "深色"),
            (ThemeMode::System, "跟随系统"),
        ]
        .into_iter()
        .map(|(mode, label)| {
            render_segmented_item(
                SharedString::from(format!("theme-mode-{mode:?}")),
                label,
                cfg.theme_mode == mode,
                tokens,
                cx.listener(move |this, _, window, cx| {
                    this.set_theme_mode(mode, window, cx);
                }),
            )
        })
        .collect();
        sections.push(SettingSection {
            category: SettingsCategory::Appearance,
            title: "主题",
            header_action: None,
            rows: vec![SettingEntry {
                search_text: "外观 主题 外观模式 浅色 深色 跟随系统 theme light dark system".into(),
                element: render_row(
                    "icons/eye.svg",
                    "外观模式",
                    "浅色、深色，或跟随系统设置",
                    render_segmented_track(theme_items, tokens),
                    tokens,
                ),
            }],
        });

        let backdrop_items = [
            (WindowBackdropMode::None, "纯色"),
            (WindowBackdropMode::Mica, "Mica"),
            (WindowBackdropMode::MicaAlt, "Mica Alt"),
            (WindowBackdropMode::Acrylic, "Acrylic"),
        ]
        .into_iter()
        .map(|(mode, label)| {
            render_segmented_item(
                SharedString::from(format!("backdrop-mode-{mode:?}")),
                label,
                cfg.backdrop_mode == mode,
                tokens,
                cx.listener(move |this, _, window, cx| {
                    this.set_backdrop_mode(mode, window, cx);
                }),
            )
        })
        .collect();
        sections.push(SettingSection {
            category: SettingsCategory::Appearance,
            title: "窗口",
            header_action: None,
            rows: vec![SettingEntry {
                search_text: "外观 窗口 窗口材质 纯色 mica mica alt acrylic 模糊 透明 backdrop"
                    .into(),
                element: render_stacked_row(
                    "icons/monitor.svg",
                    "窗口材质",
                    "纯色最省资源，其余为系统半透明材质",
                    None,
                    render_segmented_track(backdrop_items, tokens),
                    tokens,
                ),
            }],
        });

        let mut sync_rows = vec![SettingEntry {
            search_text: "外观 主题联动 随系统深浅色切换壁纸 亮度 自动".into(),
            element: render_row(
                "icons/image.svg",
                "随系统深浅色换壁纸",
                "深浅色切换时匹配对应亮度的壁纸",
                Switch::new("switch-sync-wallpaper-theme")
                    .checked(cfg.sync_wallpaper_with_theme)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.set_sync_wallpaper_with_theme(*checked, cx);
                    }))
                    .into_any_element(),
                tokens,
            ),
        }];
        if cfg.sync_wallpaper_with_theme || is_searching {
            sync_rows.push(SettingEntry {
                search_text: "外观 主题联动 浅色关键词 深色关键词 搜索偏好".into(),
                element: render_stacked_row(
                    "icons/search.svg",
                    "搜索关键词偏好",
                    "可选，在线轮换时分别用于浅色与深色模式",
                    Some(
                        Button::new("save-theme-kw-btn")
                            .outline()
                            .small()
                            .label("保存")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_theme_keywords(cx);
                            }))
                            .into_any_element(),
                    ),
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(tokens.muted)
                                        .child("浅色"),
                                )
                                .child(Input::new(&view.light_kw_input).small()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(tokens.muted)
                                        .child("深色"),
                                )
                                .child(Input::new(&view.dark_kw_input).small()),
                        )
                        .into_any_element(),
                    tokens,
                ),
            });
        }
        sections.push(SettingSection {
            category: SettingsCategory::Appearance,
            title: "主题联动",
            header_action: None,
            rows: sync_rows,
        });
    }

    // --- 轮换 ---
    if is_searching || active_category == SettingsCategory::Rotation {
        let mut rot_rows = vec![SettingEntry {
            search_text: "轮换 自动轮换 启用定时 切换壁纸".into(),
            element: render_row(
                "icons/clock.svg",
                "启用自动轮换",
                "按设定间隔在后台自动更换壁纸",
                Switch::new("switch-rotation-enabled")
                    .checked(cfg.rotation_enabled)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.set_rotation_enabled(*checked, cx);
                    }))
                    .into_any_element(),
                tokens,
            ),
        }];
        if cfg.rotation_enabled || is_searching {
            let interval_items = [
                (RotationInterval::Min15, "15 分钟"),
                (RotationInterval::Min30, "30 分钟"),
                (RotationInterval::Hour1, "1 小时"),
                (RotationInterval::Hour4, "4 小时"),
                (RotationInterval::Daily, "每日"),
            ]
            .into_iter()
            .map(|(interval, label)| {
                render_segmented_item(
                    SharedString::from(format!("rot-interval-{interval:?}")),
                    label,
                    cfg.rotation_interval == interval,
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.set_rotation_interval(interval, cx);
                    }),
                )
            })
            .collect();
            rot_rows.push(SettingEntry {
                search_text: "轮换 轮换间隔 频率 时间 15分钟 30分钟 1小时 4小时 每日".into(),
                element: render_stacked_row(
                    "icons/refresh-cw.svg",
                    "轮换间隔",
                    "每次自动切换的等待时间",
                    None,
                    render_segmented_track(interval_items, tokens),
                    tokens,
                ),
            });

            let source_items = [
                (RotationSource::Bing, "Bing"),
                (RotationSource::Wallhaven, "Wallhaven"),
                (RotationSource::Pexels, "Pexels"),
                (RotationSource::Unsplash, "Unsplash"),
                (RotationSource::Konachan, "Konachan"),
                (RotationSource::Favorites, "收藏"),
                (RotationSource::Local, "本地"),
            ]
            .into_iter()
            .map(|(source, label)| {
                render_segmented_item(
                    SharedString::from(format!("rot-source-{source:?}")),
                    label,
                    cfg.rotation_source == source,
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.set_rotation_source(source, cx);
                    }),
                )
            })
            .collect();
            rot_rows.push(SettingEntry {
                search_text:
                    "轮换 轮换来源 图源 bing wallhaven pexels unsplash konachan 二次元 收藏 本地"
                        .into(),
                element: render_stacked_row(
                    "icons/images.svg",
                    "轮换来源",
                    "选择自动切换时的壁纸来源",
                    None,
                    render_segmented_track(source_items, tokens),
                    tokens,
                ),
            });
        }
        sections.push(SettingSection {
            category: SettingsCategory::Rotation,
            title: "自动轮换",
            header_action: None,
            rows: rot_rows,
        });

        let fit_items = [
            (WallpaperFitMode::Fill, "填充"),
            (WallpaperFitMode::Fit, "适应"),
            (WallpaperFitMode::Center, "居中"),
            (WallpaperFitMode::Span, "跨屏"),
        ]
        .into_iter()
        .map(|(fit, label)| {
            render_segmented_item(
                SharedString::from(format!("fit-{fit:?}")),
                label,
                cfg.default_fit == fit,
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.set_default_fit(fit, cx);
                }),
            )
        })
        .collect();
        sections.push(SettingSection {
            category: SettingsCategory::Rotation,
            title: "应用规则",
            header_action: None,
            rows: vec![
                SettingEntry {
                    search_text: "轮换 应用规则 全屏 避让 游戏 演示 跳过".into(),
                    element: render_row(
                        "icons/pause.svg",
                        "全屏时自动避让",
                        "游戏或演示全屏时跳过本轮切换",
                        Switch::new("switch-skip-fullscreen")
                            .checked(cfg.skip_fullscreen)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.set_skip_fullscreen(*checked, cx);
                            }))
                            .into_any_element(),
                        tokens,
                    ),
                },
                SettingEntry {
                    search_text: "轮换 应用规则 锁屏 同步 自动轮换 切换".into(),
                    element: render_row(
                        "icons/lock.svg",
                        "轮换时同步锁屏壁纸",
                        "自动切换桌面壁纸后同步更新锁屏",
                        Switch::new("switch-sync-lock-rotation")
                            .checked(cfg.sync_lock_screen_with_rotation)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.set_sync_lock_screen_with_rotation(*checked, cx);
                            }))
                            .into_any_element(),
                        tokens,
                    ),
                },
                SettingEntry {
                    search_text: "轮换 应用规则 默认适应模式 填充 适应 居中 跨屏 拼接".into(),
                    element: render_row(
                        "icons/monitor.svg",
                        "默认适应模式",
                        "壁纸在屏幕上的显示方式",
                        render_segmented_track(fit_items, tokens),
                        tokens,
                    ),
                },
            ],
        });

        let mut blacklisted: Vec<String> = view
            .service
            .snapshot()
            .state
            .blacklist
            .into_iter()
            .collect();
        blacklisted.sort();
        let clear_action = (!blacklisted.is_empty()).then(|| {
            Button::new("clear-blacklist-btn")
                .ghost()
                .small()
                .label("清空")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.clear_blacklist(cx);
                }))
                .into_any_element()
        });
        let blacklist_rows = if blacklisted.is_empty() {
            vec![SettingEntry {
                search_text: "轮换 黑名单 屏蔽 恢复 暂无".into(),
                element: render_row(
                    "icons/ban.svg",
                    "暂无拉黑壁纸",
                    "被拉黑的壁纸会在此列出，支持随时恢复",
                    div().into_any_element(),
                    tokens,
                ),
            }]
        } else {
            blacklisted
                .into_iter()
                .enumerate()
                .map(|(idx, key)| {
                    let (provider, id) = format_blacklist_label(&key);
                    let key_for_restore = key.clone();
                    SettingEntry {
                        search_text: format!("轮换 黑名单 屏蔽 恢复 {provider} {key}"),
                        element: render_row_with_tooltip(
                            SharedString::from(format!("blacklist-row-{idx}")),
                            "icons/ban.svg",
                            "已拉黑",
                            format!("{provider} · {id}"),
                            Button::new(SharedString::from(format!("blacklist-restore-{idx}")))
                                .outline()
                                .small()
                                .label("恢复")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_blacklist_key(&key_for_restore, cx);
                                }))
                                .into_any_element(),
                            tokens,
                        ),
                    }
                })
                .collect()
        };
        sections.push(SettingSection {
            category: SettingsCategory::Rotation,
            title: "黑名单",
            header_action: clear_action,
            rows: blacklist_rows,
        });
    }

    // --- 图源 ---
    if is_searching || active_category == SettingsCategory::Sources {
        let wh_sort_items = WallhavenSorting::ALL
            .iter()
            .map(|sorting| {
                let s = *sorting;
                render_segmented_item(
                    SharedString::from(format!("wh-default-sort-{s:?}")),
                    s.label(),
                    cfg.wallhaven_sorting == s,
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.set_wallhaven_sorting(s, cx);
                    }),
                )
            })
            .collect();
        let mut wh_rows = vec![
            SettingEntry {
                search_text: "图源 wallhaven 默认排序 榜单 热门 最新 随机".into(),
                element: render_row(
                    "icons/images.svg",
                    "默认排序",
                    "打开 Wallhaven 时的初始列表顺序",
                    render_segmented_track(wh_sort_items, tokens),
                    tokens,
                ),
            },
            SettingEntry {
                search_text: "图源 wallhaven api key 密钥".into(),
                element: render_stacked_row(
                    "icons/eye-off.svg",
                    "API Key（可选）",
                    "留空仅浏览常规内容",
                    Some(
                        Button::new("save-wh-key-btn")
                            .outline()
                            .small()
                            .label("保存")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_wallhaven_key(cx);
                            }))
                            .into_any_element(),
                    ),
                    Input::new(&view.wallhaven_key_input)
                        .small()
                        .mask_toggle()
                        .into_any_element(),
                    tokens,
                ),
            },
        ];
        if !cfg.wallhaven_api_key.is_empty() {
            let purity_bytes = cfg.wallhaven_purity.as_bytes();
            let purity_items = [(0usize, "SFW"), (1usize, "Sketchy"), (2usize, "NSFW")]
                .into_iter()
                .map(|(bit, label)| {
                    let active = purity_bytes.get(bit).copied() == Some(b'1');
                    render_segmented_item(
                        SharedString::from(format!("wh-purity-{bit}")),
                        label,
                        active,
                        tokens,
                        cx.listener(move |this, _, _, cx| {
                            this.toggle_wallhaven_purity_bit(bit, cx);
                        }),
                    )
                })
                .collect();
            wh_rows.push(SettingEntry {
                search_text: "图源 wallhaven 分级 purity sfw sketchy nsfw 内容过滤".into(),
                element: render_row(
                    "icons/eye.svg",
                    "内容分级",
                    "至少保留 1 项；留空 Key 时仅 SFW",
                    render_segmented_track(purity_items, tokens),
                    tokens,
                ),
            });
        } else {
            wh_rows.push(SettingEntry {
                search_text: "图源 wallhaven 分级 purity sfw sketchy nsfw 内容过滤".into(),
                element: render_row(
                    "icons/eye.svg",
                    "内容分级",
                    "填写 API Key 后可切换 SFW / Sketchy / NSFW",
                    div().into_any_element(),
                    tokens,
                ),
            });
        }
        sections.push(SettingSection {
            category: SettingsCategory::Sources,
            title: "Wallhaven",
            header_action: None,
            rows: wh_rows,
        });

        sections.push(SettingSection {
            category: SettingsCategory::Sources,
            title: "Pexels",
            header_action: None,
            rows: vec![SettingEntry {
                search_text: "图源 pexels api key 密钥 摄影师".into(),
                element: render_stacked_row(
                    "icons/eye-off.svg",
                    "API Key",
                    "使用个人 Key，界面保留摄影师署名",
                    Some(
                        Button::new("save-pexels-key-btn")
                            .outline()
                            .small()
                            .label("保存")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_pexels_key(cx);
                            }))
                            .into_any_element(),
                    ),
                    Input::new(&view.pexels_key_input)
                        .small()
                        .mask_toggle()
                        .into_any_element(),
                    tokens,
                ),
            }],
        });

        sections.push(SettingSection {
            category: SettingsCategory::Sources,
            title: "Unsplash",
            header_action: None,
            rows: vec![SettingEntry {
                search_text: "图源 unsplash access key 密钥 署名 下载上报".into(),
                element: render_stacked_row(
                    "icons/eye-off.svg",
                    "Access Key",
                    "需保留署名，应用壁纸时自动上报下载",
                    Some(
                        Button::new("save-unsplash-key-btn")
                            .outline()
                            .small()
                            .label("保存")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_unsplash_key(cx);
                            }))
                            .into_any_element(),
                    ),
                    Input::new(&view.unsplash_key_input)
                        .small()
                        .mask_toggle()
                        .into_any_element(),
                    tokens,
                ),
            }],
        });
    }

    // --- 本地 ---
    if is_searching || active_category == SettingsCategory::Local {
        let mut local_rows = Vec::new();
        if cfg.local_folder_paths.is_empty() {
            local_rows.push(SettingEntry {
                search_text: "本地 壁纸目录 文件夹 暂无".into(),
                element: render_row(
                    "icons/folder.svg",
                    "暂无本地目录",
                    "添加后可浏览 jpg、png、webp 横屏图片",
                    div().into_any_element(),
                    tokens,
                ),
            });
        } else {
            for (idx, folder) in cfg.local_folder_paths.iter().enumerate() {
                let folder_open = folder.clone();
                let folder_clone = folder.clone();
                let path_text = folder.display().to_string();
                local_rows.push(SettingEntry {
                    search_text: format!("本地 壁纸目录 文件夹 {path_text}"),
                    element: render_row_with_tooltip(
                        SharedString::from(format!("local-dir-row-{idx}")),
                        "icons/folder.svg",
                        "已添加目录",
                        path_text,
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new(SharedString::from(format!("open-local-dir-{idx}")))
                                    .outline()
                                    .small()
                                    .label("打开")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_dir(&folder_open, cx);
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("remove-local-dir-{idx}")))
                                    .ghost()
                                    .small()
                                    .label("移除")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.remove_local_folder(&folder_clone, cx);
                                    })),
                            )
                            .into_any_element(),
                        tokens,
                    ),
                });
            }
        }

        local_rows.push(SettingEntry {
            search_text: "本地 添加目录 浏览 文件夹 路径".into(),
            element: render_stacked_row(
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
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&view.local_folder_input).small()),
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
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.add_local_folder_from_input(cx);
                            })),
                    )
                    .into_any_element(),
                tokens,
            ),
        });

        sections.push(SettingSection {
            category: SettingsCategory::Local,
            title: "壁纸目录",
            header_action: None,
            rows: local_rows,
        });
    }

    // --- 网络 ---
    if is_searching || active_category == SettingsCategory::Network {
        let proxy_items = [
            (ProxyMode::System, "跟随系统"),
            (ProxyMode::Direct, "直连"),
            (ProxyMode::Custom, "自定义"),
        ]
        .into_iter()
        .map(|(mode, label)| {
            render_segmented_item(
                SharedString::from(format!("proxy-mode-{mode:?}")),
                label,
                view.proxy_mode_selection == mode,
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.set_proxy_mode(mode, cx);
                }),
            )
        })
        .collect();

        let mut net_rows = vec![SettingEntry {
            search_text: "网络 代理 代理模式 跟随系统 直连 自定义 proxy".into(),
            element: render_row(
                "icons/refresh-cw.svg",
                "代理模式",
                "访问在线图源时使用的网络方式",
                render_segmented_track(proxy_items, tokens),
                tokens,
            ),
        }];
        if view.proxy_mode_selection == ProxyMode::Custom || is_searching {
            net_rows.push(SettingEntry {
                search_text: "网络 代理 自定义地址 http socks5 proxy".into(),
                element: render_stacked_row(
                    "icons/settings.svg",
                    "自定义代理地址",
                    "支持 HTTP 或 SOCKS5 地址",
                    Some(
                        Button::new("save-proxy-btn")
                            .primary()
                            .small()
                            .label("保存并应用")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_proxy_settings(cx);
                            }))
                            .into_any_element(),
                    ),
                    Input::new(&view.proxy_url_input).small().into_any_element(),
                    tokens,
                ),
            });
        }
        sections.push(SettingSection {
            category: SettingsCategory::Network,
            title: "代理",
            header_action: None,
            rows: net_rows,
        });
    }

    // --- 存储 ---
    if is_searching || active_category == SettingsCategory::Storage {
        sections.push(SettingSection {
            category: SettingsCategory::Storage,
            title: "缓存占用",
            header_action: None,
            rows: vec![SettingEntry {
                search_text: "存储 缓存 占用 清理缓存 缩略图 原图 内存".into(),
                element: render_row(
                    "icons/trash.svg",
                    "磁盘与内存缓存",
                    format!(
                        "缩略图 {}（{} 张） · 原图 {}（含收藏保护 {}） · 内存 {}（{} 张）",
                        CacheStats::format_mb(stats.thumb_bytes),
                        stats.thumb_count,
                        CacheStats::format_mb(stats.original_bytes),
                        CacheStats::format_mb(stats.protected_original_bytes),
                        CacheStats::format_mb(l1_bytes as u64),
                        l1_entries,
                    ),
                    Button::new("clear-cache-btn")
                        .danger()
                        .small()
                        .label("清理缓存")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.clear_disk_cache(cx);
                        }))
                        .into_any_element(),
                    tokens,
                ),
            }],
        });

        sections.push(SettingSection {
            category: SettingsCategory::Storage,
            title: "容量上限",
            header_action: None,
            rows: vec![
                SettingEntry {
                    search_text: "存储 容量上限 缩略图上限 缓存 大小".into(),
                    element: render_stacked_row(
                        "icons/image.svg",
                        "缩略图缓存上限",
                        "超出上限时自动清理最早的缩略图",
                        Some(
                            div()
                                .text_size(px(12.0))
                                .text_color(tokens.muted)
                                .child(format!("{} MB", cfg.thumb_cache_limit_mb))
                                .into_any_element(),
                        ),
                        Slider::new(&view.thumb_limit_slider)
                            .horizontal()
                            .into_any_element(),
                        tokens,
                    ),
                },
                SettingEntry {
                    search_text: "存储 容量上限 原图上限 缓存 收藏保护 大小".into(),
                    element: render_stacked_row(
                        "icons/download.svg",
                        "原图缓存上限",
                        "自动保留当前壁纸与收藏图片",
                        Some(
                            div()
                                .text_size(px(12.0))
                                .text_color(tokens.muted)
                                .child(format!("{} MB", cfg.original_cache_limit_mb))
                                .into_any_element(),
                        ),
                        Slider::new(&view.original_limit_slider)
                            .horizontal()
                            .into_any_element(),
                        tokens,
                    ),
                },
            ],
        });
    }

    // --- 系统 ---
    if is_searching || active_category == SettingsCategory::System {
        sections.push(SettingSection {
            category: SettingsCategory::System,
            title: "系统",
            header_action: None,
            rows: vec![
                SettingEntry {
                    search_text: "系统 开机自启 自启动 登录 启动".into(),
                    element: render_row(
                        "icons/play.svg",
                        "开机自启",
                        "登录 Windows 后自动在后台运行",
                        Switch::new("switch-autostart")
                            .checked(cfg.autostart)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.set_autostart(*checked, cx);
                            }))
                            .into_any_element(),
                        tokens,
                    ),
                },
                SettingEntry {
                    search_text:
                        "系统 全局快捷键 热键 hotkey ctrl alt shift 下一张 上一张 锁屏 收藏".into(),
                    element: render_row(
                        "icons/sparkles.svg",
                        "启用全局快捷键",
                        "Ctrl+Alt+Shift + N/P/L/F（下一张/上一张/锁屏/收藏）",
                        Switch::new("switch-global-hotkeys")
                            .checked(cfg.global_hotkeys_enabled)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.set_global_hotkeys_enabled(*checked, cx);
                            }))
                            .into_any_element(),
                        tokens,
                    ),
                },
                SettingEntry {
                    search_text: "系统 运行日志 日志目录 logs 打开目录".into(),
                    element: render_row_with_tooltip(
                        "system-logs-row",
                        "icons/folder-open.svg",
                        "运行日志",
                        view.logs_dir().display().to_string(),
                        Button::new("open-logs-btn")
                            .outline()
                            .small()
                            .label("打开目录")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_logs_dir(cx);
                            }))
                            .into_any_element(),
                        tokens,
                    ),
                },
            ],
        });
    }

    // --- 关于 ---
    if is_searching || active_category == SettingsCategory::About {
        sections.push(SettingSection {
            category: SettingsCategory::About,
            title: "Walldeck",
            header_action: None,
            rows: vec![
                SettingEntry {
                    search_text: "关于 版本 walldeck mit 许可证".into(),
                    element: render_row(
                        "icons/info.svg",
                        "Walldeck",
                        "Windows 11 原生静态壁纸工具 · MIT 许可证",
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(tokens.segment_track)
                            .text_size(px(12.0))
                            .text_color(tokens.text)
                            .child(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .into_any_element(),
                        tokens,
                    ),
                },
                SettingEntry {
                    search_text: "关于 github 项目主页 源码 反馈 更新日志".into(),
                    element: render_row(
                        "icons/images.svg",
                        "项目主页",
                        "查看源码、更新日志与反馈问题",
                        Button::new("about-github-btn")
                            .outline()
                            .small()
                            .label("GitHub ↗")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_attribution_url(GITHUB_URL, cx);
                            }))
                            .into_any_element(),
                        tokens,
                    ),
                },
            ],
        });
        let roaming_dir = paths.roaming_dir.clone();
        let local_dir = paths.local_dir.clone();
        sections.push(SettingSection {
            category: SettingsCategory::About,
            title: "数据位置",
            header_action: None,
            rows: vec![
                SettingEntry {
                    search_text: "关于 数据位置 配置目录 config state appdata 打开目录".into(),
                    element: render_row_with_tooltip(
                        "about-roaming-row",
                        "icons/settings.svg",
                        "配置与状态",
                        paths.roaming_dir.display().to_string(),
                        Button::new("open-roaming-dir-btn")
                            .outline()
                            .small()
                            .label("打开目录")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_dir(&roaming_dir, cx);
                            }))
                            .into_any_element(),
                        tokens,
                    ),
                },
                SettingEntry {
                    search_text: "关于 数据位置 缓存 下载目录 localappdata 打开目录".into(),
                    element: render_row_with_tooltip(
                        "about-local-row",
                        "icons/download.svg",
                        "缓存与下载",
                        paths.local_dir.display().to_string(),
                        Button::new("open-local-data-dir-btn")
                            .outline()
                            .small()
                            .label("打开目录")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_dir(&local_dir, cx);
                            }))
                            .into_any_element(),
                        tokens,
                    ),
                },
            ],
        });
    }

    // --- Build left settings rail ---
    let mut search_bar = div()
        .h(px(32.0))
        .w_full()
        .px(px(8.0))
        .rounded(px(8.0))
        .bg(tokens.surface)
        .border_1()
        .border_color(tokens.border)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(Icon::new(IconName::Search).small().text_color(tokens.muted))
        .child(
            div().flex_1().min_w_0().child(
                Input::new(&view.settings_search_input)
                    .appearance(false)
                    .xsmall(),
            ),
        );
    if is_searching {
        search_bar = search_bar.child(
            div()
                .id("settings-search-clear")
                .role(Role::Button)
                .test_support()
                .aria_label("清空搜索")
                .size(px(20.0))
                .rounded(px(4.0))
                .hover(|style| style.bg(tokens.hover))
                .flex()
                .items_center()
                .justify_center()
                .tooltip(ui_tooltip("清空搜索"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.settings_search_input.update(cx, |input, cx| {
                        input.set_value("", window, cx);
                    });
                    cx.notify();
                }))
                .child(Icon::new(IconName::Close).xsmall().text_color(tokens.muted)),
        );
    } else {
        search_bar = search_bar.child(
            div()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(tokens.segment_track)
                .text_size(px(10.0))
                .text_color(tokens.muted)
                .child("Ctrl F"),
        );
    }

    let mut nav_items = div().flex().flex_col().gap(px(2.0));
    for category in SettingsCategory::ALL {
        let cat = *category;
        let active = !is_searching && active_category == cat;
        nav_items = nav_items.child(
            div()
                .id(cat.id_str())
                .role(Role::Button)
                .test_support()
                .aria_label(cat.label())
                .w_full()
                .h(px(34.0))
                .px(px(10.0))
                .rounded(px(8.0))
                .bg(if active {
                    tokens.segment_active
                } else {
                    gpui_kit::rgba(0x00000000).into()
                })
                .border_1()
                .border_color(if active {
                    tokens.border
                } else {
                    gpui_kit::rgba(0x00000000).into()
                })
                .when(!active, |d| d.hover(|style| style.bg(tokens.hover)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(9.0))
                .text_size(px(13.0))
                .text_color(if active { tokens.text } else { tokens.muted })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_settings_category(cat, window, cx);
                }))
                .child(
                    Icon::default()
                        .path(cat.icon_path())
                        .small()
                        .text_color(if active { tokens.text } else { tokens.muted }),
                )
                .child(cat.label()),
        );
    }

    let rail = div()
        .id("settings-nav-rail")
        .w(px(220.0))
        .h_full()
        .flex_none()
        .border_r_1()
        .border_color(tokens.border)
        .px_3()
        .pt_1()
        .pb_4()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .px_1()
                .text_size(px(18.0))
                .text_color(tokens.text)
                .child("设置"),
        )
        .child(search_bar)
        .child(nav_items);

    // --- Build right content pane ---
    let mut content = div()
        .w_full()
        .max_w(px(780.0))
        .pt_2()
        .pb_8()
        .pr_6()
        .pl_2()
        .flex()
        .flex_col()
        .gap_5();

    let mut matched_any = false;
    for section in sections {
        let matched_rows: Vec<AnyElement> = section
            .rows
            .into_iter()
            .filter(|entry| !is_searching || matches_query(&search_query, &entry.search_text))
            .map(|entry| entry.element)
            .collect();
        if matched_rows.is_empty() {
            continue;
        }
        matched_any = true;
        let heading = if is_searching {
            SharedString::from(format!("{} · {}", section.category.label(), section.title))
        } else {
            SharedString::from(section.title)
        };
        content = content.child(render_section_card_with_action(
            heading,
            section.header_action,
            matched_rows,
            tokens,
        ));
    }

    if !matched_any {
        content = content.child(
            div()
                .id("settings-search-empty")
                .test_support()
                .aria_label("未找到匹配的设置")
                .w_full()
                .py_12()
                .rounded(px(12.0))
                .bg(tokens.surface)
                .border_1()
                .border_color(tokens.border)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(Icon::new(IconName::Search).small().text_color(tokens.muted))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(tokens.muted)
                        .child("未找到匹配的设置"),
                ),
        );
    }

    let pane = div()
        .id("settings-scroll")
        .flex_1()
        .h_full()
        .min_w_0()
        .min_h_0()
        .overflow_y_scroll()
        .test_support()
        .child(content);

    div()
        .id("settings-page")
        .flex_1()
        .w_full()
        .min_h_0()
        .flex()
        .flex_row()
        .child(rail)
        .child(pane)
        .into_any_element()
}

trait SettingsWhenExt: Sized {
    fn when(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }
}

impl<T> SettingsWhenExt for T {}
