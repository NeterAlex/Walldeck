use app_domain::{AppConfig, ThemeMode, WindowBackdropMode};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::{Context, Entity, IntoElement as _, ParentElement as _, Styled as _, div};

use crate::theme::FluentTokens;
use crate::views::main_window::MainWindow;
use crate::views::primitives::{
    FONT_CAPTION_PX, SegmentedControlStyle, rem_px, render_segmented_control,
};

use super::SettingsCategory;
use super::primitives::{
    SettingSection, SettingsQuery, SwitchRowProps, push_section_if_non_empty, render_row,
    render_stacked_row, render_switch_row,
};

fn keyword_input_column(
    label: &'static str,
    input: &Entity<InputState>,
    aria_label: &'static str,
    tokens: FluentTokens,
) -> gpui_kit::Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(rem_px(FONT_CAPTION_PX))
                .text_color(tokens.muted)
                .child(label),
        )
        .child(Input::new(input).small().aria_label(aria_label))
}

pub(super) fn append(
    view: &MainWindow,
    cfg: &AppConfig,
    tokens: FluentTokens,
    query: &SettingsQuery,
    cx: &mut Context<MainWindow>,
    sections: &mut Vec<SettingSection>,
) {
    let mut theme_rows = Vec::new();
    if query.matches("外观 主题 外观模式 浅色 深色 跟随系统 theme light dark system")
    {
        let active_theme = cfg.theme_mode;
        theme_rows.push(render_row(
            "icons/eye.svg",
            "外观模式",
            "浅色、深色，或跟随系统设置",
            render_segmented_control(
                [
                    (ThemeMode::Light, "浅色"),
                    (ThemeMode::Dark, "深色"),
                    (ThemeMode::System, "跟随系统"),
                ],
                |mode| active_theme == mode,
                SegmentedControlStyle {
                    id_prefix: "theme-mode",
                    height_px: 26.0,
                    px_pad: 11.0,
                },
                tokens,
                cx,
                |this, mode, window, cx| this.set_theme_mode(mode, window, cx),
            )
            .into_any_element(),
            tokens,
        ));
    }
    push_section_if_non_empty(
        sections,
        SettingsCategory::Appearance,
        "主题",
        None,
        theme_rows,
    );

    let mut window_rows = Vec::new();
    if query.matches("外观 窗口 窗口材质 纯色 mica mica alt acrylic 模糊 透明 backdrop")
    {
        let active_backdrop = cfg.backdrop_mode;
        window_rows.push(render_stacked_row(
            "icons/monitor.svg",
            "窗口材质",
            "纯色最省资源，其余为系统半透明材质",
            None,
            render_segmented_control(
                [
                    (WindowBackdropMode::None, "纯色"),
                    (WindowBackdropMode::Mica, "Mica"),
                    (WindowBackdropMode::MicaAlt, "Mica Alt"),
                    (WindowBackdropMode::Acrylic, "Acrylic"),
                ],
                |mode| active_backdrop == mode,
                SegmentedControlStyle {
                    id_prefix: "backdrop-mode",
                    height_px: 26.0,
                    px_pad: 11.0,
                },
                tokens,
                cx,
                |this, mode, window, cx| this.set_backdrop_mode(mode, window, cx),
            )
            .into_any_element(),
            tokens,
        ));
    }
    if query.matches("外观 动画 动态效果 减弱动态 motion reduced") {
        let active_motion = cfg.motion_mode;
        window_rows.push(render_row(
            "icons/sparkles.svg",
            "动态效果",
            "跟随系统「动画效果」设置，或手动开启/减弱",
            render_segmented_control(
                app_domain::MotionMode::ALL
                    .iter()
                    .copied()
                    .map(|mode| (mode, mode.label())),
                |mode| active_motion == mode,
                SegmentedControlStyle {
                    id_prefix: "motion-mode",
                    height_px: 26.0,
                    px_pad: 11.0,
                },
                tokens,
                cx,
                |this, mode, _, cx| this.set_motion_mode(mode, cx),
            )
            .into_any_element(),
            tokens,
        ));
    }
    push_section_if_non_empty(
        sections,
        SettingsCategory::Appearance,
        "窗口",
        None,
        window_rows,
    );

    let mut sync_rows = Vec::new();
    if query.matches("外观 主题联动 随系统深浅色切换壁纸 亮度 自动") {
        sync_rows.push(render_switch_row(
            SwitchRowProps {
                id: "switch-sync-wallpaper-theme",
                icon_path: "icons/image.svg",
                title: "随系统深浅色换壁纸",
                subtitle: "深浅色切换时匹配对应亮度的壁纸",
                checked: cfg.sync_wallpaper_with_theme,
            },
            tokens,
            cx,
            MainWindow::set_sync_wallpaper_with_theme,
        ));
    }
    if (cfg.sync_wallpaper_with_theme || query.is_searching())
        && query.matches("外观 主题联动 浅色关键词 深色关键词 搜索偏好")
    {
        let light_dirty = view.controls.light_kw_input.read(cx).value().trim()
            != cfg.light_wallpaper_keyword.trim();
        let dark_dirty = view.controls.dark_kw_input.read(cx).value().trim()
            != cfg.dark_wallpaper_keyword.trim();
        let kw_dirty = light_dirty || dark_dirty;
        sync_rows.push(render_stacked_row(
            "icons/search.svg",
            "搜索关键词偏好",
            "可选，在线轮换时分别用于浅色与深色模式",
            Some(
                Button::new("save-theme-kw-btn")
                    .primary()
                    .small()
                    .label("保存")
                    .disabled(!kw_dirty)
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
                .child(keyword_input_column(
                    "浅色",
                    &view.controls.light_kw_input,
                    "浅色壁纸搜索关键词",
                    tokens,
                ))
                .child(keyword_input_column(
                    "深色",
                    &view.controls.dark_kw_input,
                    "深色壁纸搜索关键词",
                    tokens,
                ))
                .into_any_element(),
            tokens,
        ));
    }
    push_section_if_non_empty(
        sections,
        SettingsCategory::Appearance,
        "主题联动",
        None,
        sync_rows,
    );
}
