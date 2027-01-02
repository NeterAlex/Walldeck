use std::path::{Path, PathBuf};

use app_core::CacheStats;
use app_domain::AppConfig;
use app_domain::KonachanSorting;
use app_domain::ProxyMode;
use app_domain::RotationInterval;
use app_domain::RotationSource;
use app_domain::ThemeMode;
use app_domain::WallhavenSorting;
use app_domain::WallpaperFitMode;
use app_domain::WindowBackdropMode;
use gpui_kit::Context;
use gpui_kit::Window;
use raw_window_handle::HasWindowHandle as _;
use raw_window_handle::RawWindowHandle;

use crate::app_shell::AppCommand;
use crate::theme::apply_theme;
use crate::theme::apply_window_backdrop;
use crate::theme::resolve_is_dark;

use super::BannerKind;
use super::MainWindow;
use super::NavTab;
use super::toast::ToastKind;

impl MainWindow {
    pub(crate) fn update_config(
        &mut self,
        f: impl FnOnce(&mut AppConfig),
        cx: &mut Context<Self>,
    ) -> bool {
        if let Err(error) = self.service.update_config_and_schedule(f) {
            self.set_banner(BannerKind::Error, error.user_message(), false);
            cx.notify();
            return false;
        }
        self.refresh_cached_config();
        self.refresh_sidebar_summary();
        self.notify_controller(AppCommand::ConfigChanged);
        cx.notify();
        true
    }

    pub(crate) fn set_rotation_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.update_config(|c| c.rotation_enabled = enabled, cx);
    }

    pub(crate) fn set_skip_fullscreen(&mut self, skip: bool, cx: &mut Context<Self>) {
        self.update_config(|c| c.skip_fullscreen = skip, cx);
    }

    pub(crate) fn set_rotation_interval(
        &mut self,
        interval: RotationInterval,
        cx: &mut Context<Self>,
    ) {
        self.update_config(|c| c.rotation_interval = interval, cx);
    }

    pub(crate) fn set_rotation_source(&mut self, source: RotationSource, cx: &mut Context<Self>) {
        self.update_config(|c| c.rotation_source = source, cx);
    }

    pub(crate) fn set_default_fit(&mut self, fit: WallpaperFitMode, cx: &mut Context<Self>) {
        self.update_config(|c| c.default_fit = fit, cx);
    }

    pub(crate) fn set_wallhaven_sorting(
        &mut self,
        sorting: WallhavenSorting,
        cx: &mut Context<Self>,
    ) {
        if !self.update_config(|c| c.wallhaven_sorting = sorting, cx) {
            return;
        }
        if self.active_tab == NavTab::Wallhaven {
            self.load_tab(NavTab::Wallhaven, 1, false, cx);
        }
    }

    pub(crate) fn set_konachan_sorting(
        &mut self,
        sorting: KonachanSorting,
        cx: &mut Context<Self>,
    ) {
        if !self.update_config(|c| c.konachan_sorting = sorting, cx) {
            return;
        }
        if self.active_tab == NavTab::Konachan {
            self.load_tab(NavTab::Konachan, 1, false, cx);
        }
    }

    fn save_api_key(
        &mut self,
        input: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
        tab: NavTab,
        toast_text: &'static str,
        assign: impl FnOnce(&mut AppConfig, String),
        cx: &mut Context<Self>,
    ) {
        let key = input.read(cx).value().trim().to_string();
        if !self.update_config(|c| assign(c, key), cx) {
            return;
        }
        self.invalidate_tab_pages(tab);
        self.clear_banner();
        self.push_toast(ToastKind::Success, toast_text, Some("settings"), cx);
    }

    pub(crate) fn save_wallhaven_key(&mut self, cx: &mut Context<Self>) {
        let input = self.controls.wallhaven_key_input.clone();
        self.save_api_key(
            &input,
            NavTab::Wallhaven,
            "Wallhaven API Key 已保存",
            |c, key| c.wallhaven_api_key = key,
            cx,
        );
    }

    pub(crate) fn save_pexels_key(&mut self, cx: &mut Context<Self>) {
        let input = self.controls.pexels_key_input.clone();
        self.save_api_key(
            &input,
            NavTab::Pexels,
            "Pexels API Key 已保存",
            |c, key| c.pexels_api_key = key,
            cx,
        );
    }

    pub(crate) fn save_unsplash_key(&mut self, cx: &mut Context<Self>) {
        let input = self.controls.unsplash_key_input.clone();
        self.save_api_key(
            &input,
            NavTab::Unsplash,
            "Unsplash Access Key 已保存",
            |c, key| c.unsplash_access_key = key,
            cx,
        );
    }

    pub(crate) fn set_backdrop_mode(
        &mut self,
        mode: WindowBackdropMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.update_config(|c| c.backdrop_mode = mode, cx) {
            return;
        }
        let is_dark = resolve_is_dark(self.cached_config.theme_mode);
        apply_window_backdrop(mode, is_dark, window, cx);
    }

    pub(crate) fn set_sync_wallpaper_with_theme(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.update_config(|c| c.sync_wallpaper_with_theme = enabled, cx);
    }

    pub(crate) fn set_sync_lock_screen_with_rotation(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        self.update_config(|c| c.sync_lock_screen_with_rotation = enabled, cx);
    }

    pub(crate) fn set_global_hotkeys_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.update_config(|c| c.global_hotkeys_enabled = enabled, cx);
    }

    pub(crate) fn toggle_wallhaven_purity_bit(&mut self, index: usize, cx: &mut Context<Self>) {
        let cfg = self.config_snapshot();
        if cfg.wallhaven_api_key.trim().is_empty() || index >= 3 {
            return;
        }
        let mut bytes = cfg.wallhaven_purity.as_bytes().to_vec();
        if bytes.len() != 3 {
            bytes = b"100".to_vec();
        }
        bytes[index] = if bytes[index] == b'1' { b'0' } else { b'1' };
        if bytes == b"000" {
            self.set_banner(
                BannerKind::Warning,
                "Wallhaven 分级至少需要保留 1 项",
                false,
            );
            cx.notify();
            return;
        }
        let next = String::from_utf8(bytes).unwrap_or_else(|_| "100".to_string());
        if !self.update_config(|c| c.wallhaven_purity = next, cx) {
            return;
        }
        self.service.clear_feed_caches();
        self.invalidate_tab_pages(NavTab::Wallhaven);
        if self.active_tab == NavTab::Wallhaven {
            self.load_tab(NavTab::Wallhaven, 1, false, cx);
        }
    }

    pub(crate) fn remove_blacklist_key(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Err(error) = self.service.remove_blacklist(key) {
            self.set_banner(BannerKind::Error, error.user_message(), false);
        } else {
            self.push_toast(
                ToastKind::Success,
                "已从黑名单恢复该壁纸",
                Some("blacklist"),
                cx,
            );
        }
        cx.notify();
    }

    pub(crate) fn clear_blacklist(&mut self, cx: &mut Context<Self>) {
        let removed = self.service.sorted_blacklist();
        if let Err(error) = self.service.clear_blacklist() {
            self.set_banner(BannerKind::Error, error.user_message(), false);
        } else if removed.is_empty() {
            self.push_toast(ToastKind::Success, "黑名单已为空", Some("blacklist"), cx);
        } else {
            let count = removed.len();
            self.push_toast_with_action(
                ToastKind::Success,
                format!("已清空黑名单（{count} 项）"),
                Some("blacklist"),
                Some(super::toast::ToastUndo::ClearBlacklist {
                    keys: removed.into(),
                }),
                cx,
            );
        }
        cx.notify();
    }

    pub(crate) fn restore_blacklist_keys(&mut self, keys: &[String], cx: &mut Context<Self>) {
        let count = keys.len();
        if let Err(error) = self.service.restore_blacklist(keys.to_vec()) {
            self.set_banner(BannerKind::Error, error.user_message(), false);
        } else {
            self.push_toast(
                ToastKind::Success,
                format!("已恢复 {count} 项黑名单记录"),
                Some("blacklist"),
                cx,
            );
        }
        cx.notify();
    }

    fn report_if_err(&mut self, res: Result<(), app_core::CoreError>, cx: &mut Context<Self>) {
        if let Err(error) = res {
            self.set_banner(BannerKind::Error, error.user_message(), false);
            cx.notify();
        }
    }

    pub(crate) fn open_dir(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let res = self.service.open_dir(path);
        self.report_if_err(res, cx);
    }

    pub(crate) fn reveal_file(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let res = self.service.reveal_file(path);
        self.report_if_err(res, cx);
    }

    pub(crate) fn save_theme_keywords(&mut self, cx: &mut Context<Self>) {
        let light_kw = self
            .controls
            .light_kw_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let dark_kw = self
            .controls
            .dark_kw_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if !self.update_config(
            |c| {
                c.light_wallpaper_keyword = light_kw;
                c.dark_wallpaper_keyword = dark_kw;
            },
            cx,
        ) {
            return;
        }
        self.push_toast(
            ToastKind::Success,
            "深浅色壁纸搜索偏好已保存",
            Some("settings"),
            cx,
        );
    }

    pub(crate) fn open_attribution_url(&mut self, url: &str, cx: &mut Context<Self>) {
        if let Err(err) = self.service.open_external_url(url) {
            self.set_banner(BannerKind::Warning, err.user_message(), false);
            cx.notify();
        }
    }

    pub(crate) fn add_local_folder_from_input(&mut self, cx: &mut Context<Self>) {
        let raw = self
            .controls
            .local_folder_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if raw.is_empty() {
            return;
        }
        self.add_local_folder_path(PathBuf::from(&raw), &raw, cx);
    }

    pub(crate) fn browse_local_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.folder_picker_open {
            return;
        }
        let owner_hwnd = window
            .window_handle()
            .ok()
            .and_then(|handle| match handle.as_raw() {
                RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
                _ => None,
            });
        let service = self.service.clone();
        self.folder_picker_open = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { service.pick_folder(owner_hwnd) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.folder_picker_open = false;
                match result {
                    Ok(Some(path)) => {
                        let raw = path.display().to_string();
                        view.add_local_folder_path(path, &raw, cx);
                    }
                    Ok(None) => cx.notify(),
                    Err(error) => {
                        view.set_banner(BannerKind::Warning, error.user_message(), false);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn add_local_folder_path(
        &mut self,
        path: PathBuf,
        raw: &str,
        cx: &mut Context<Self>,
    ) {
        let raw = raw.to_string();
        let service = self.service.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    if !path.is_dir() {
                        return Err(None);
                    }
                    service
                        .update_config(|config| {
                            if !config.local_folder_paths.contains(&path) {
                                config.local_folder_paths.push(path.clone());
                            }
                        })
                        .map(|_| ())
                        .map_err(Some)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                match result {
                    Ok(()) => {
                        view.finish_local_folder_change(cx);
                        view.clear_banner();
                        view.push_toast(
                            ToastKind::Success,
                            format!("已添加本地图库目录：{raw}"),
                            Some("local-folder"),
                            cx,
                        );
                    }
                    Err(None) => {
                        view.set_banner(
                            BannerKind::Warning,
                            format!("目录不存在或无法访问：{raw}"),
                            false,
                        );
                    }
                    Err(Some(error)) => {
                        view.set_banner(BannerKind::Error, error.user_message(), false);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn finish_local_folder_change(&mut self, cx: &mut Context<Self>) {
        self.refresh_cached_config();
        self.notify_controller(AppCommand::ConfigChanged);
        self.invalidate_tab_pages(NavTab::Local);
        if self.active_tab == NavTab::Local {
            self.load_tab(NavTab::Local, 1, false, cx);
        }
    }

    fn update_local_folders(
        &mut self,
        mutate: impl FnOnce(&mut Vec<PathBuf>),
        cx: &mut Context<Self>,
    ) -> bool {
        if let Err(error) = self
            .service
            .update_config(|config| mutate(&mut config.local_folder_paths))
        {
            self.set_banner(BannerKind::Error, error.user_message(), false);
            cx.notify();
            return false;
        }
        true
    }

    pub(crate) fn remove_local_folder(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !self.update_local_folders(|folders| folders.retain(|folder| folder != path), cx) {
            return;
        }
        if self.tab_filters.local_folder.as_deref() == Some(path) {
            self.tab_filters.local_folder = None;
        }
        self.finish_local_folder_change(cx);
        self.push_toast_with_action(
            ToastKind::Info,
            format!("已移除本地目录：{}", path.display()),
            Some("local-folder"),
            Some(super::toast::ToastUndo::RemoveFolder {
                path: path.to_path_buf(),
            }),
            cx,
        );
        cx.notify();
    }

    pub(crate) fn undo_remove_local_folder(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.update_local_folders(
            |folders| {
                if !folders.contains(&path) {
                    folders.push(path.clone());
                }
            },
            cx,
        ) {
            return;
        }
        self.finish_local_folder_change(cx);
        self.push_toast(
            ToastKind::Success,
            format!("已恢复本地目录：{}", path.display()),
            Some("local-folder"),
            cx,
        );
        cx.notify();
    }

    fn finish_proxy_apply(&mut self, mode: ProxyMode) {
        self.proxy_mode_selection = mode;
        self.proxy_url_error = None;
        self.refresh_cached_config();
        self.notify_controller(AppCommand::ConfigChanged);
    }

    pub(crate) fn set_proxy_mode(&mut self, mode: ProxyMode, cx: &mut Context<Self>) {
        self.proxy_url_error = None;
        if mode == ProxyMode::Custom {
            self.proxy_mode_selection = ProxyMode::Custom;
            let has_saved_url = !self.config_snapshot().custom_proxy_url.trim().is_empty();
            if has_saved_url {
                match self.service.apply_proxy_settings(ProxyMode::Custom, None) {
                    Ok(_) => self.finish_proxy_apply(ProxyMode::Custom),
                    Err(error) => self.proxy_url_error = Some(error.user_message().into()),
                }
            }
            cx.notify();
            return;
        }

        match self.service.apply_proxy_settings(mode, None) {
            Ok(_) => self.finish_proxy_apply(mode),
            Err(error) => self.set_banner(BannerKind::Error, error.user_message(), false),
        }
        cx.notify();
    }

    pub(crate) fn save_proxy_settings(&mut self, cx: &mut Context<Self>) {
        let url = self
            .controls
            .proxy_url_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        match self
            .service
            .apply_proxy_settings(ProxyMode::Custom, Some(url))
        {
            Ok(_) => {
                self.finish_proxy_apply(ProxyMode::Custom);
                self.clear_banner();
                self.push_toast(
                    ToastKind::Success,
                    "代理设置已保存并立即生效",
                    Some("settings"),
                    cx,
                );
            }
            Err(err) => {
                self.proxy_url_error = Some(err.user_message().into());
            }
        }
        cx.notify();
    }

    pub(crate) fn set_theme_mode(
        &mut self,
        mode: ThemeMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.update_config(|c| c.theme_mode = mode, cx) {
            return;
        }
        apply_theme(mode, cx);
        let backdrop = self.cached_config.backdrop_mode;
        apply_window_backdrop(backdrop, resolve_is_dark(mode), window, cx);
    }

    pub(crate) fn set_motion_mode(&mut self, mode: app_domain::MotionMode, cx: &mut Context<Self>) {
        if !self.update_config(|c| c.motion_mode = mode, cx) {
            return;
        }
        crate::theme::apply_motion_preference(mode, cx);
    }

    pub(crate) fn set_autostart(&mut self, enabled: bool, cx: &mut Context<Self>) {
        match self.service.apply_autostart(enabled) {
            Ok(()) => {
                if !self.update_config(|c| c.autostart = enabled, cx) {
                    return;
                }
                self.clear_banner();
                self.push_toast(
                    ToastKind::Success,
                    if enabled {
                        "已开启开机自启"
                    } else {
                        "已关闭开机自启"
                    },
                    Some("settings"),
                    cx,
                );
            }
            Err(err) => {
                self.set_banner(BannerKind::Error, err.user_message(), false);
                cx.notify();
            }
        }
    }

    pub(crate) fn schedule_cache_limit_save(&mut self, cx: &mut Context<Self>) {
        let thumb_mb = self.pending_thumb_limit_mb;
        let original_mb = self.pending_original_limit_mb;
        let service = self.service.clone();
        self.cache_limit_save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(250))
                .await;
            let result = cx
                .background_executor()
                .spawn(async move {
                    service.update_config_and_schedule(|c| {
                        if let Some(mb) = thumb_mb {
                            c.thumb_cache_limit_mb = mb;
                        }
                        if let Some(mb) = original_mb {
                            c.original_cache_limit_mb = mb;
                        }
                    })
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.pending_thumb_limit_mb == thumb_mb {
                    view.pending_thumb_limit_mb = None;
                }
                if view.pending_original_limit_mb == original_mb {
                    view.pending_original_limit_mb = None;
                }
                match result {
                    Ok(_) => view.notify_controller(AppCommand::ConfigChanged),
                    Err(error) => {
                        view.set_banner(BannerKind::Error, error.user_message(), false);
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(crate) fn clear_disk_cache(&mut self, cx: &mut Context<Self>) {
        if self.cache_clearing {
            return;
        }
        self.cache_clearing = true;
        let service = self.service.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (thumbs_rep, orig_rep, stats) = cx
                .background_executor()
                .spawn(async move {
                    let (thumbs_rep, orig_rep) = service.clear_cache();
                    let stats = service.cache_stats();
                    (thumbs_rep, orig_rep, stats)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.cache_clearing = false;
                view.clear_thumb_caches();
                view.pending_gpu_cache_clear = true;
                view.cache_stats = stats;
                let freed = thumbs_rep.freed_bytes.saturating_add(orig_rep.freed_bytes);
                view.push_toast(
                    ToastKind::Success,
                    format!("已清理缓存，释放 {}", CacheStats::format_mb(freed)),
                    Some("cache"),
                    cx,
                );
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn open_logs_dir(&mut self, cx: &mut Context<Self>) {
        let res = self.service.open_logs_dir();
        self.report_if_err(res, cx);
    }

    pub(crate) fn notify_controller(&self, cmd: AppCommand) {
        if let Some(tx) = &self.command_tx {
            let _ = tx.send(cmd);
        }
    }

    pub(crate) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
        cx.notify();
    }

    pub(crate) fn toggle_light_dark_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = if resolve_is_dark(self.config_snapshot().theme_mode) {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        self.set_theme_mode(next, window, cx);
    }
}
