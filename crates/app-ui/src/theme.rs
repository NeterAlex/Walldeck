use app_platform::read_apps_use_light_theme;
use app_store::ThemeMode;
use gpui_kit::App;
use gpui_kit::component::theme::{Theme, ThemeMode as ComponentThemeMode};

/// Resolves whether the UI should render in dark mode.
pub fn resolve_is_dark(mode: ThemeMode) -> bool {
    match mode {
        ThemeMode::System => !read_apps_use_light_theme(),
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
    }
}

/// Applies the selected `ThemeMode` onto `gpui-component`'s global `Theme`.
pub fn apply_theme(mode: ThemeMode, cx: &mut App) {
    let target = if resolve_is_dark(mode) {
        ComponentThemeMode::Dark
    } else {
        ComponentThemeMode::Light
    };
    Theme::change(target, None, cx);
}
