use app_core::CacheStats;
use app_domain::AppConfig;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, WindowExt as _};
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, TestSupportExt as _, div,
};

use crate::image_cache::DEFAULT_L1_LIMIT_BYTES;
use crate::theme::FluentTokens;
use crate::views::main_window::MainWindow;
use crate::views::primitives::{
    FONT_CAPTION_PX, RADIUS_SM_PX, external_link_button, numeric_text, rem_px,
};

use super::SettingsCategory;
use super::primitives::{
    SettingSection, SettingsQuery, SwitchRowProps, push_section_if_non_empty, render_open_dir_row,
    render_row, render_slider_row, render_stacked_row, render_switch_row,
};

const GITHUB_URL: &str = "https://github.com/NeterAlex/Walldeck";

fn cache_usage_row(
    id: &'static str,
    label: &'static str,
    value_text: String,
    ratio_pct: f32,
    tokens: FluentTokens,
    cx: &gpui_kit::App,
) -> gpui_kit::AnyElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(rem_px(4.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(rem_px(FONT_CAPTION_PX))
                        .text_color(tokens.text)
                        .child(label),
                )
                .child(
                    numeric_text(value_text, cx)
                        .text_size(rem_px(FONT_CAPTION_PX))
                        .text_color(tokens.muted),
                ),
        )
        .child(
            Progress::new(id)
                .value(ratio_pct.clamp(0.0, 100.0))
                .color(tokens.primary_bg)
                .accessibility_label(label)
                .small(),
        )
        .into_any_element()
}

pub(super) fn append_storage(
    view: &MainWindow,
    cfg: &AppConfig,
    tokens: FluentTokens,
    query: &SettingsQuery,
    cx: &mut Context<MainWindow>,
    sections: &mut Vec<SettingSection>,
) {
    let thumb_limit_mb = view
        .pending_thumb_limit_mb
        .unwrap_or(cfg.thumb_cache_limit_mb);
    let original_limit_mb = view
        .pending_original_limit_mb
        .unwrap_or(cfg.original_cache_limit_mb);

    if query.matches("存储 缓存 占用 清理缓存 缩略图 原图 内存") {
        let stats = view.cache_stats.clone();
        let (l1_entries, l1_bytes) = view.l1_stats(cx);
        let thumb_limit_bytes = thumb_limit_mb.saturating_mul(1024 * 1024).max(1);
        let orig_limit_bytes = original_limit_mb.saturating_mul(1024 * 1024).max(1);
        let l1_limit_bytes = DEFAULT_L1_LIMIT_BYTES.max(1);

        // Display percentages only need f32 precision.
        #[allow(clippy::cast_possible_truncation)]
        let usage_pct = |used: f64, limit: f64| (used / limit * 100.0) as f32;
        let thumb_pct = usage_pct(stats.thumb_bytes as f64, thumb_limit_bytes as f64);
        let orig_pct = usage_pct(stats.original_bytes as f64, orig_limit_bytes as f64);
        let l1_pct = usage_pct(l1_bytes as f64, l1_limit_bytes as f64);

        let thumb_bytes = stats.thumb_bytes;
        let orig_bytes = stats.original_bytes;
        let protected_bytes = stats.protected_original_bytes;
        let thumb_mb_str = CacheStats::format_mb(thumb_bytes);
        let orig_mb_str = CacheStats::format_mb(orig_bytes);
        let protected_mb_str = CacheStats::format_mb(protected_bytes);
        let l1_mb_str = CacheStats::format_mb(l1_bytes as u64);

        let body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(rem_px(10.0))
            .child(cache_usage_row(
                "cache-progress-thumb",
                "缩略图缓存",
                format!(
                    "{thumb_mb_str} / {thumb_limit_mb} MB（{} 张）",
                    stats.thumb_count
                ),
                thumb_pct,
                tokens,
                cx,
            ))
            .child(cache_usage_row(
                "cache-progress-original",
                "原图缓存",
                format!("{orig_mb_str} / {original_limit_mb} MB（含收藏保护 {protected_mb_str}）"),
                orig_pct,
                tokens,
                cx,
            ))
            .child(cache_usage_row(
                "cache-progress-l1",
                "内存缓存",
                format!(
                    "{l1_mb_str} / {} MB（{} 张）",
                    l1_limit_bytes / (1024 * 1024),
                    l1_entries
                ),
                l1_pct,
                tokens,
                cx,
            ))
            .into_any_element();

        push_section_if_non_empty(
            sections,
            SettingsCategory::Storage,
            "缓存占用",
            None,
            vec![render_stacked_row(
                "icons/trash.svg",
                "磁盘与内存缓存",
                "清理操作不会删除当前壁纸与已收藏图片",
                Some(
                    Button::new("clear-cache-btn")
                        .danger()
                        .small()
                        .label(if view.cache_clearing {
                            "清理中…"
                        } else {
                            "清理缓存"
                        })
                        .disabled(view.cache_clearing)
                        .on_click(cx.listener(move |_, _, window, cx| {
                            let weak = cx.entity().downgrade();
                            let desc = format!(
                                "将清理缩略图 {}、未受保护原图 {} 与内存缓存 {}。当前壁纸与收藏图片（{}）会被保留。",
                                CacheStats::format_mb(thumb_bytes),
                                CacheStats::format_mb(orig_bytes),
                                CacheStats::format_mb(l1_bytes as u64),
                                CacheStats::format_mb(protected_bytes),
                            );
                            window.open_alert_dialog(cx, move |alert, _, _| {
                                let weak = weak.clone();
                                alert
                                    .title("清理磁盘与内存缓存？")
                                    .description(desc.clone())
                                    .show_cancel(true)
                                    .ok_text("清理缓存")
                                    .ok_variant(ButtonVariant::Danger)
                                    .cancel_text("取消")
                                    .on_ok(move |_, _, cx| {
                                        let _ = weak.update(cx, |this, cx| {
                                            this.clear_disk_cache(cx);
                                        });
                                        true
                                    })
                            });
                        }))
                        .into_any_element(),
                ),
                body,
                tokens,
            )],
        );
    }

    let mut limit_rows = Vec::new();
    if query.matches("存储 容量上限 缩略图上限 缓存 大小") {
        limit_rows.push(render_slider_row(
            "icons/image.svg",
            "缩略图缓存上限",
            "超出上限时自动清理最早的缩略图",
            thumb_limit_mb,
            &view.controls.thumb_limit_slider,
            tokens,
            cx,
        ));
    }
    if query.matches("存储 容量上限 原图上限 缓存 收藏保护 大小") {
        limit_rows.push(render_slider_row(
            "icons/download.svg",
            "原图缓存上限",
            "自动保留当前壁纸与收藏图片",
            original_limit_mb,
            &view.controls.original_limit_slider,
            tokens,
            cx,
        ));
    }
    push_section_if_non_empty(
        sections,
        SettingsCategory::Storage,
        "容量上限",
        None,
        limit_rows,
    );
}

pub(super) fn append_system(
    view: &MainWindow,
    cfg: &AppConfig,
    tokens: FluentTokens,
    query: &SettingsQuery,
    cx: &mut Context<MainWindow>,
    sections: &mut Vec<SettingSection>,
) {
    let mut sys_rows = Vec::new();
    if query.matches("系统 开机自启 自启动 登录 启动") {
        sys_rows.push(render_switch_row(
            SwitchRowProps {
                id: "switch-autostart",
                icon_path: "icons/play.svg",
                title: "开机自启",
                subtitle: "登录 Windows 后自动在后台运行",
                checked: cfg.autostart,
            },
            tokens,
            cx,
            MainWindow::set_autostart,
        ));
    }
    if query.matches("系统 全局快捷键 热键 hotkey ctrl alt shift 下一张 上一张 锁屏 收藏")
    {
        sys_rows.push(render_switch_row(
            SwitchRowProps {
                id: "switch-global-hotkeys",
                icon_path: "icons/keyboard.svg",
                title: "启用全局快捷键",
                subtitle: "Ctrl+Alt+Shift + N/P/L/F（下一张/上一张/锁屏/收藏）",
                checked: cfg.global_hotkeys_enabled,
            },
            tokens,
            cx,
            MainWindow::set_global_hotkeys_enabled,
        ));
    }
    if query.matches("系统 运行日志 日志目录 logs 打开目录") {
        sys_rows.push(render_open_dir_row(
            "system-logs-row",
            "open-logs-btn",
            "icons/folder-open.svg",
            "运行日志",
            view.logs_dir().display().to_string(),
            tokens,
            cx.listener(|this, _, _, cx| {
                this.open_logs_dir(cx);
            }),
        ));
    }
    push_section_if_non_empty(sections, SettingsCategory::System, "系统", None, sys_rows);
}

pub(super) fn append_about(
    view: &MainWindow,
    tokens: FluentTokens,
    query: &SettingsQuery,
    cx: &mut Context<MainWindow>,
    sections: &mut Vec<SettingSection>,
) {
    let mut about_rows = Vec::new();
    if query.matches("关于 版本 walldeck mit 许可证") {
        about_rows.push(render_row(
            "icons/info.svg",
            "Walldeck",
            "Windows 11 原生静态壁纸工具 · MIT 许可证",
            numeric_text(format!("v{}", env!("CARGO_PKG_VERSION")), cx)
                .px(rem_px(8.0))
                .py(rem_px(3.0))
                .rounded(rem_px(RADIUS_SM_PX))
                .bg(tokens.segment_track)
                .text_size(rem_px(FONT_CAPTION_PX))
                .text_color(tokens.text)
                .into_any_element(),
            tokens,
        ));
    }
    if query.matches("关于 github 项目主页 源码 反馈 更新日志") {
        let main_window = cx.entity().downgrade();
        about_rows.push(render_row(
            "icons/code.svg",
            "项目主页",
            "查看源码、更新日志与反馈问题",
            div()
                .id("about-github-btn")
                .test_support()
                .child(
                    external_link_button(
                        "about-github-link",
                        "GitHub 项目主页",
                        GITHUB_URL,
                        tokens.ring,
                        move |target, _, _, cx| {
                            let _ = main_window.update(cx, |this, cx| {
                                this.open_attribution_url(target, cx);
                            });
                        },
                    )
                    .h(rem_px(28.0))
                    .px(rem_px(10.0))
                    .rounded(rem_px(RADIUS_SM_PX))
                    .bg(tokens.surface)
                    .border_color(tokens.control_border)
                    .hover(|style| style.bg(tokens.hover))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(rem_px(5.0))
                    .text_size(rem_px(FONT_CAPTION_PX))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.text)
                    .child("GitHub")
                    .child(
                        Icon::default()
                            .path("icons/external-link.svg")
                            .xsmall()
                            .text_color(tokens.muted),
                    ),
                )
                .into_any_element(),
            tokens,
        ));
    }
    push_section_if_non_empty(
        sections,
        SettingsCategory::About,
        "应用信息",
        None,
        about_rows,
    );

    let want_roaming = query.matches("关于 数据位置 配置目录 config state appdata 打开目录");
    let want_local = query.matches("关于 数据位置 缓存 下载目录 localappdata 打开目录");
    if want_roaming || want_local {
        let paths = view.paths_snapshot();
        let mut data_rows = Vec::new();
        if want_roaming {
            let roaming_dir = paths.roaming_dir.clone();
            data_rows.push(render_open_dir_row(
                "about-roaming-row",
                "open-roaming-dir-btn",
                "icons/settings.svg",
                "配置与状态",
                paths.roaming_dir.display().to_string(),
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.open_dir(&roaming_dir, cx);
                }),
            ));
        }
        if want_local {
            let local_dir = paths.local_dir.clone();
            data_rows.push(render_open_dir_row(
                "about-local-row",
                "open-local-data-dir-btn",
                "icons/download.svg",
                "缓存与下载",
                paths.local_dir.display().to_string(),
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.open_dir(&local_dir, cx);
                }),
            ));
        }
        push_section_if_non_empty(
            sections,
            SettingsCategory::About,
            "数据位置",
            None,
            data_rows,
        );
    }
}
