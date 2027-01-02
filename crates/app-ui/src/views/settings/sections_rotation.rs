use app_domain::{AppConfig, WallpaperFitMode};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::Select;
use gpui_kit::{Context, IntoElement as _, SharedString, div};

use crate::theme::FluentTokens;
use crate::views::main_window::MainWindow;
use crate::views::primitives::{
    SegmentedControlStyle, provider_label, rem_px, render_segmented_control,
};

use super::SettingsCategory;
use super::primitives::{
    SettingSection, SettingsQuery, SwitchRowProps, push_section_if_non_empty, render_row,
    render_row_with_tooltip, render_switch_row,
};

fn format_blacklist_label(key: &str) -> (&str, &str) {
    let (provider, id) = key.split_once(':').unwrap_or(("other", key));
    (provider_label(provider), id)
}

pub(super) fn append(
    view: &MainWindow,
    cfg: &AppConfig,
    tokens: FluentTokens,
    query: &SettingsQuery,
    cx: &mut Context<MainWindow>,
    sections: &mut Vec<SettingSection>,
) {
    let mut rot_rows = Vec::new();
    if query.matches("轮换 自动轮换 启用定时 切换壁纸") {
        rot_rows.push(render_switch_row(
            SwitchRowProps {
                id: "switch-rotation-enabled",
                icon_path: "icons/clock.svg",
                title: "启用自动轮换",
                subtitle: "按设定间隔在后台自动更换壁纸",
                checked: cfg.rotation_enabled,
            },
            tokens,
            cx,
            MainWindow::set_rotation_enabled,
        ));
    }
    if cfg.rotation_enabled || query.is_searching() {
        if query.matches("轮换 轮换间隔 频率 时间 15分钟 30分钟 1小时 4小时 每日")
        {
            rot_rows.push(render_row(
                "icons/refresh-cw.svg",
                "轮换间隔",
                "每次自动切换的等待时间",
                Select::new(&view.controls.rotation_interval_select)
                    .id("rot-interval-select")
                    .small()
                    .menu_width(rem_px(180.0))
                    .accessibility_label("轮换间隔")
                    .into_any_element(),
                tokens,
            ));
        }

        if query
            .matches("轮换 轮换来源 图源 bing wallhaven pexels unsplash konachan 二次元 收藏 本地")
        {
            rot_rows.push(render_row(
                "icons/images.svg",
                "轮换来源",
                "选择自动切换时的壁纸来源",
                Select::new(&view.controls.rotation_source_select)
                    .id("rot-source-select")
                    .small()
                    .menu_width(rem_px(200.0))
                    .accessibility_label("轮换来源")
                    .into_any_element(),
                tokens,
            ));
        }
    }
    push_section_if_non_empty(
        sections,
        SettingsCategory::Rotation,
        "自动轮换",
        None,
        rot_rows,
    );

    let mut rule_rows = Vec::new();
    if query.matches("轮换 应用规则 全屏 避让 游戏 演示 跳过") {
        rule_rows.push(render_switch_row(
            SwitchRowProps {
                id: "switch-skip-fullscreen",
                icon_path: "icons/pause.svg",
                title: "全屏时自动避让",
                subtitle: "游戏或演示全屏时跳过本轮切换",
                checked: cfg.skip_fullscreen,
            },
            tokens,
            cx,
            MainWindow::set_skip_fullscreen,
        ));
    }
    if query.matches("轮换 应用规则 锁屏 同步 自动轮换 切换") {
        rule_rows.push(render_switch_row(
            SwitchRowProps {
                id: "switch-sync-lock-rotation",
                icon_path: "icons/lock.svg",
                title: "轮换时同步锁屏壁纸",
                subtitle: "自动切换桌面壁纸后同步更新锁屏",
                checked: cfg.sync_lock_screen_with_rotation,
            },
            tokens,
            cx,
            MainWindow::set_sync_lock_screen_with_rotation,
        ));
    }
    if query.matches("轮换 应用规则 默认适应模式 填充 适应 居中 跨屏 拼接") {
        let active_fit = cfg.default_fit;
        rule_rows.push(render_row(
            "icons/monitor.svg",
            "默认适应模式",
            "壁纸在屏幕上的显示方式",
            render_segmented_control(
                [
                    (WallpaperFitMode::Fill, "填充"),
                    (WallpaperFitMode::Fit, "适应"),
                    (WallpaperFitMode::Center, "居中"),
                    (WallpaperFitMode::Span, "跨屏"),
                ],
                |fit| active_fit == fit,
                SegmentedControlStyle {
                    id_prefix: "fit",
                    height_px: 26.0,
                    px_pad: 11.0,
                },
                tokens,
                cx,
                |this, fit, _, cx| this.set_default_fit(fit, cx),
            )
            .into_any_element(),
            tokens,
        ));
    }
    push_section_if_non_empty(
        sections,
        SettingsCategory::Rotation,
        "应用规则",
        None,
        rule_rows,
    );

    let blacklisted = &view.cached_blacklist;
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
    let mut blacklist_rows = Vec::new();
    if blacklisted.is_empty() {
        if query.matches("轮换 黑名单 屏蔽 恢复 暂无") {
            blacklist_rows.push(render_row(
                "icons/ban.svg",
                "暂无拉黑壁纸",
                "被拉黑的壁纸会在此列出，支持随时恢复",
                div().into_any_element(),
                tokens,
            ));
        }
    } else {
        for key in blacklisted {
            let (provider, id) = format_blacklist_label(key);
            if query.is_searching()
                && !query.matches(&format!("轮换 黑名单 屏蔽 恢复 {provider} {key}"))
            {
                continue;
            }
            let row_id = SharedString::from(format!("blacklist-row-{key}"));
            let restore_id = SharedString::from(format!("blacklist-restore-{key}"));
            let key_for_restore = key.clone();
            blacklist_rows.push(render_row_with_tooltip(
                row_id,
                "icons/ban.svg",
                "已拉黑",
                format!("{provider} · {id}"),
                Button::new(restore_id)
                    .outline()
                    .small()
                    .label("恢复")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.remove_blacklist_key(&key_for_restore, cx);
                    }))
                    .into_any_element(),
                tokens,
            ));
        }
    }
    push_section_if_non_empty(
        sections,
        SettingsCategory::Rotation,
        "黑名单",
        clear_action,
        blacklist_rows,
    );
}
