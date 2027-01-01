use app_core::CacheStats;
use app_domain::AppConfig;
use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _};
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, div,
};

use crate::theme::FluentTokens;
use crate::views::main_window::MainWindow;
use crate::views::primitives::{focus_ring_visible, rem_px};

use super::SettingsCategory;
use super::primitives::{
    SettingSection, SettingsQuery, push_section_if_non_empty, render_row, render_row_with_tooltip,
    render_stacked_row,
};

const GITHUB_URL: &str = "https://github.com/NeterAlex/Walldeck";

pub(super) fn append_storage(
    view: &MainWindow,
    cfg: &AppConfig,
    tokens: FluentTokens,
    query: &SettingsQuery,
    cx: &mut Context<MainWindow>,
    sections: &mut Vec<SettingSection>,
) {
    if query.matches("存储 缓存 占用 清理缓存 缩略图 原图 内存") {
        let stats = &view.cache_stats;
        let (l1_entries, l1_bytes) = view.l1_stats(cx);
        push_section_if_non_empty(
            sections,
            SettingsCategory::Storage,
            "缓存占用",
            None,
            vec![render_row(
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
                    .label(if view.cache_clearing {
                        "清理中…"
                    } else {
                        "清理缓存"
                    })
                    .disabled(view.cache_clearing)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.clear_disk_cache(cx);
                    }))
                    .into_any_element(),
                tokens,
            )],
        );
    }

    let mut limit_rows = Vec::new();
    let thumb_limit_mb = view
        .pending_thumb_limit_mb
        .unwrap_or(cfg.thumb_cache_limit_mb);
    if query.matches("存储 容量上限 缩略图上限 缓存 大小") {
        limit_rows.push(render_stacked_row(
            "icons/image.svg",
            "缩略图缓存上限",
            "超出上限时自动清理最早的缩略图",
            Some(
                div()
                    .text_size(crate::views::primitives::rem_px(12.0))
                    .text_color(tokens.muted)
                    .child(format!("{thumb_limit_mb} MB"))
                    .into_any_element(),
            ),
            Slider::new(&view.thumb_limit_slider)
                .horizontal()
                .accessibility_label("缩略图缓存上限")
                .into_any_element(),
            tokens,
        ));
    }
    let original_limit_mb = view
        .pending_original_limit_mb
        .unwrap_or(cfg.original_cache_limit_mb);
    if query.matches("存储 容量上限 原图上限 缓存 收藏保护 大小") {
        limit_rows.push(render_stacked_row(
            "icons/download.svg",
            "原图缓存上限",
            "自动保留当前壁纸与收藏图片",
            Some(
                div()
                    .text_size(crate::views::primitives::rem_px(12.0))
                    .text_color(tokens.muted)
                    .child(format!("{original_limit_mb} MB"))
                    .into_any_element(),
            ),
            Slider::new(&view.original_limit_slider)
                .horizontal()
                .accessibility_label("原图缓存上限")
                .into_any_element(),
            tokens,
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
        sys_rows.push(render_row(
            "icons/play.svg",
            "开机自启",
            "登录 Windows 后自动在后台运行",
            Switch::new("switch-autostart")
                .accessibility_label("开机自启")
                .checked(cfg.autostart)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.set_autostart(*checked, cx);
                }))
                .into_any_element(),
            tokens,
        ));
    }
    if query.matches("系统 全局快捷键 热键 hotkey ctrl alt shift 下一张 上一张 锁屏 收藏")
    {
        sys_rows.push(render_row(
            "icons/sparkles.svg",
            "启用全局快捷键",
            "Ctrl+Alt+Shift + N/P/L/F（下一张/上一张/锁屏/收藏）",
            Switch::new("switch-global-hotkeys")
                .accessibility_label("启用全局快捷键")
                .checked(cfg.global_hotkeys_enabled)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.set_global_hotkeys_enabled(*checked, cx);
                }))
                .into_any_element(),
            tokens,
        ));
    }
    if query.matches("系统 运行日志 日志目录 logs 打开目录") {
        sys_rows.push(render_row_with_tooltip(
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
            div()
                .px(crate::views::primitives::rem_px(8.0))
                .py(crate::views::primitives::rem_px(3.0))
                .rounded(crate::views::primitives::rem_px(6.0))
                .bg(tokens.segment_track)
                .text_size(crate::views::primitives::rem_px(12.0))
                .text_color(tokens.text)
                .child(format!("v{}", env!("CARGO_PKG_VERSION")))
                .into_any_element(),
            tokens,
        ));
    }
    if query.matches("关于 github 项目主页 源码 反馈 更新日志") {
        about_rows.push(render_row(
            "icons/images.svg",
            "项目主页",
            "查看源码、更新日志与反馈问题",
            focus_ring_visible(
                BaseButton::new("about-github-btn")
                    .accessibility_label("GitHub 项目主页")
                    .h(rem_px(28.0))
                    .px(rem_px(10.0))
                    .rounded(rem_px(6.0))
                    .bg(tokens.surface)
                    .border_1()
                    .border_color(tokens.border)
                    .hover(|style| style.bg(tokens.hover))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(rem_px(5.0))
                    .text_size(rem_px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.text)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_attribution_url(GITHUB_URL, cx);
                    }))
                    .child("GitHub")
                    .child(
                        Icon::default()
                            .path("icons/external-link.svg")
                            .xsmall()
                            .text_color(tokens.muted),
                    ),
                tokens.ring,
            )
            .into_any_element(),
            tokens,
        ));
    }
    push_section_if_non_empty(
        sections,
        SettingsCategory::About,
        "Walldeck",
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
            data_rows.push(render_row_with_tooltip(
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
            ));
        }
        if want_local {
            let local_dir = paths.local_dir.clone();
            data_rows.push(render_row_with_tooltip(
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
