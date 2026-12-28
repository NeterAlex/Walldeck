use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use app_core::{CacheStats, FeedQuery, WallpaperItem};
use app_platform::{MonitorInfo, WallpaperTarget};
use app_store::{
    AppConfig, AppPaths, MAX_ORIGINAL_CACHE_MB, MAX_THUMB_CACHE_MB, MIN_ORIGINAL_CACHE_MB,
    MIN_THUMB_CACHE_MB, ProxyMode, RotationInterval, RotationSource, ThemeMode, WallpaperFitMode,
    WallhavenSorting, WindowBackdropMode, now_epoch_secs,
};
use gpui_kit::base::VirtualListScrollHandle;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, TestSupportExt as _, Window, div, px,
};

use crate::app_shell::{AppCommand, SharedAppData};
use crate::backend::SharedBackend;
use crate::event_queue::WakeSender;
use crate::image_cache::L1ImageCache;
use crate::theme::{
    apply_theme, apply_window_backdrop, resolve_is_dark, root_bg_with_backdrop,
    sidebar_bg_with_backdrop,
};
use crate::views::gallery::render_gallery;
use crate::views::monitor_picker::render_monitor_picker;
use crate::views::settings::render_settings;

const MAX_CONCURRENT_THUMBS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavTab {
    Bing,
    Wallhaven,
    Pexels,
    Unsplash,
    Local,
    Favorites,
    History,
    Settings,
}

impl NavTab {
    pub const ALL: &'static [Self] = &[
        Self::Bing,
        Self::Wallhaven,
        Self::Pexels,
        Self::Unsplash,
        Self::Local,
        Self::Favorites,
        Self::History,
        Self::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Bing => "Bing 每日",
            Self::Wallhaven => "Wallhaven",
            Self::Pexels => "Pexels",
            Self::Unsplash => "Unsplash",
            Self::Local => "本地图库",
            Self::Favorites => "我的收藏",
            Self::History => "历史记录",
            Self::Settings => "设置",
        }
    }

    pub fn id_str(self) -> &'static str {
        match self {
            Self::Bing => "tab-bing",
            Self::Wallhaven => "tab-wallhaven",
            Self::Pexels => "tab-pexels",
            Self::Unsplash => "tab-unsplash",
            Self::Local => "tab-local",
            Self::Favorites => "tab-favorites",
            Self::History => "tab-history",
            Self::Settings => "tab-settings",
        }
    }

    fn icon_path(self) -> &'static str {
        match self {
            Self::Bing => "icons/image.svg",
            Self::Wallhaven | Self::Pexels | Self::Unsplash => "icons/images.svg",
            Self::Local => "icons/folder.svg",
            Self::Favorites => "icons/heart.svg",
            Self::History => "icons/clock.svg",
            Self::Settings => "icons/settings.svg",
        }
    }

    pub fn is_feed(self) -> bool {
        matches!(
            self,
            Self::Bing | Self::Wallhaven | Self::Pexels | Self::Unsplash | Self::Local
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerKind {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone)]
pub struct BannerMessage {
    pub kind: BannerKind,
    pub text: String,
    pub show_network_actions: bool,
}

pub struct MainWindow {
    pub(crate) shared: Arc<Mutex<SharedAppData>>,
    pub(crate) backend: SharedBackend,
    pub(crate) command_tx: Option<WakeSender<AppCommand>>,
    pub(crate) l1_cache: Entity<L1ImageCache>,
    pub(crate) gallery_scroll: VirtualListScrollHandle,

    pub(crate) active_tab: NavTab,
    pub(crate) loading: bool,
    pub(crate) filter_by_screen: bool,
    pub(crate) wallhaven_sorting: WallhavenSorting,
    pub(crate) pages: HashMap<NavTab, (Vec<WallpaperItem>, u32, bool)>,
    pub(crate) thumb_paths: HashMap<String, PathBuf>,
    pub(crate) thumb_in_flight: HashSet<String>,
    pub(crate) thumb_failed: HashSet<String>,
    pub(crate) banner: Option<BannerMessage>,
    pub(crate) monitor_picker_item: Option<WallpaperItem>,
    pub(crate) cache_stats: CacheStats,

    // Controls
    pub(crate) search_input: Entity<InputState>,
    pub(crate) wallhaven_key_input: Entity<InputState>,
    pub(crate) pexels_key_input: Entity<InputState>,
    pub(crate) unsplash_key_input: Entity<InputState>,
    pub(crate) light_kw_input: Entity<InputState>,
    pub(crate) dark_kw_input: Entity<InputState>,
    pub(crate) local_folder_input: Entity<InputState>,
    pub(crate) proxy_url_input: Entity<InputState>,
    pub(crate) thumb_limit_slider: Entity<SliderState>,
    pub(crate) original_limit_slider: Entity<SliderState>,
    _subscriptions: Vec<Subscription>,
}

impl MainWindow {
    pub fn new(
        shared: Arc<Mutex<SharedAppData>>,
        backend: SharedBackend,
        l1_cache: Entity<L1ImageCache>,
        command_tx: Option<WakeSender<AppCommand>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (cfg, protected) = {
            let guard = shared.lock().unwrap_or_else(|e| e.into_inner());
            (guard.config.clone(), guard.state.protected_paths())
        };
        let cache_stats = backend.cache_stats(&protected);

        let search_input = cx.new(|cx| InputState::new(window, cx));
        let wallhaven_key_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(cfg.wallhaven_api_key.clone(), window, cx);
            s
        });
        let pexels_key_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(cfg.pexels_api_key.clone(), window, cx);
            s
        });
        let unsplash_key_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(cfg.unsplash_access_key.clone(), window, cx);
            s
        });
        let light_kw_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(cfg.light_wallpaper_keyword.clone(), window, cx);
            s
        });
        let dark_kw_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(cfg.dark_wallpaper_keyword.clone(), window, cx);
            s
        });
        let local_folder_input = cx.new(|cx| InputState::new(window, cx));
        let proxy_url_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(cfg.custom_proxy_url.clone(), window, cx);
            s
        });

        let thumb_limit_slider = cx.new(|_| {
            SliderState::new()
                .min(MIN_THUMB_CACHE_MB as f32)
                .max(MAX_THUMB_CACHE_MB as f32)
                .step(50.0)
                .default_value(cfg.thumb_cache_limit_mb as f32)
        });
        let original_limit_slider = cx.new(|_| {
            SliderState::new()
                .min(MIN_ORIGINAL_CACHE_MB as f32)
                .max(MAX_ORIGINAL_CACHE_MB as f32)
                .step(100.0)
                .default_value(cfg.original_cache_limit_mb as f32)
        });

        let mut subs = Vec::new();
        subs.push(cx.subscribe(&search_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.reload_active_tab(cx);
            }
        }));
        subs.push(cx.subscribe(
            &thumb_limit_slider,
            |this, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(val) = event {
                    let mb = (val.start().round() as u64)
                        .clamp(MIN_THUMB_CACHE_MB, MAX_THUMB_CACHE_MB);
                    this.update_config(|c| c.thumb_cache_limit_mb = mb, cx);
                }
            },
        ));
        subs.push(cx.subscribe(
            &original_limit_slider,
            |this, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(val) = event {
                    let mb = (val.start().round() as u64)
                        .clamp(MIN_ORIGINAL_CACHE_MB, MAX_ORIGINAL_CACHE_MB);
                    this.update_config(|c| c.original_cache_limit_mb = mb, cx);
                }
            },
        ));

        let mut view = Self {
            shared,
            backend,
            command_tx,
            l1_cache,
            gallery_scroll: VirtualListScrollHandle::new(),
            active_tab: NavTab::Bing,
            loading: false,
            filter_by_screen: true,
            wallhaven_sorting: cfg.wallhaven_sorting,
            pages: HashMap::new(),
            thumb_paths: HashMap::new(),
            thumb_in_flight: HashSet::new(),
            thumb_failed: HashSet::new(),
            banner: None,
            monitor_picker_item: None,
            cache_stats,
            search_input,
            wallhaven_key_input,
            pexels_key_input,
            unsplash_key_input,
            light_kw_input,
            dark_kw_input,
            local_folder_input,
            proxy_url_input,
            thumb_limit_slider,
            original_limit_slider,
            _subscriptions: subs,
        };

        view.load_tab(NavTab::Bing, 1, false, cx);
        view
    }

    pub fn sync_from_shared(&mut self, banner: Option<BannerMessage>, cx: &mut Context<Self>) {
        if let Some(b) = banner {
            self.banner = Some(b);
        }
        let protected = self
            .shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .state
            .protected_paths();
        self.cache_stats = self.backend.cache_stats(&protected);
        cx.notify();
    }

    pub(crate) fn config_snapshot(&self) -> AppConfig {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .config
            .clone()
    }

    pub(crate) fn paths_snapshot(&self) -> AppPaths {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .paths
            .clone()
    }

    pub(crate) fn logs_dir(&self) -> PathBuf {
        self.paths_snapshot().logs_dir
    }

    pub(crate) fn monitors_snapshot(&self) -> Vec<MonitorInfo> {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .monitors
            .clone()
    }

    pub(crate) fn target_card_aspect(&self) -> f32 {
        let monitors = self.monitors_snapshot();
        if let Some(primary) = monitors.iter().find(|m| m.is_primary).or(monitors.first())
            && primary.height > 0
        {
            return (primary.width as f32 / primary.height as f32).clamp(1.2, 2.4);
        }
        16.0 / 9.0
    }

    pub(crate) fn l1_stats(&self, cx: &App) -> (usize, usize) {
        let c = self.l1_cache.read(cx);
        (c.entry_count(), c.total_bytes())
    }

    pub(crate) fn is_favorite(&self, key: &str) -> bool {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .state
            .is_favorite(key)
    }

    pub(crate) fn is_current(&self, key: &str) -> bool {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .state
            .current
            .as_ref()
            .is_some_and(|c| c.entry.key == key)
    }

    pub(crate) fn thumb_path(&self, key: &str) -> Option<&PathBuf> {
        self.thumb_paths.get(key)
    }

    pub(crate) fn current_has_more(&self) -> bool {
        self.pages
            .get(&self.active_tab)
            .is_some_and(|(_, _, more)| *more)
    }

    pub(crate) fn visible_items(&self) -> Vec<WallpaperItem> {
        let guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        let state = &guard.state;
        match self.active_tab {
            NavTab::Favorites => state
                .favorites
                .iter()
                .map(WallpaperItem::from_entry)
                .collect(),
            NavTab::History => state
                .history
                .iter()
                .map(|r| WallpaperItem::from_entry(&r.entry))
                .collect(),
            NavTab::Settings => Vec::new(),
            tab => self
                .pages
                .get(&tab)
                .map(|(items, _, _)| {
                    items
                        .iter()
                        .filter(|i| !state.is_blacklisted(&i.key))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    pub fn switch_tab(&mut self, tab: NavTab, cx: &mut Context<Self>) {
        self.active_tab = tab;
        self.monitor_picker_item = None;
        if tab == NavTab::Settings {
            let protected = self
                .shared
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .state
                .protected_paths();
            self.cache_stats = self.backend.cache_stats(&protected);
        } else if tab.is_feed() && !self.pages.contains_key(&tab) {
            self.load_tab(tab, 1, false, cx);
            return;
        }
        cx.notify();
    }

    pub fn reload_active_tab(&mut self, cx: &mut Context<Self>) {
        if self.active_tab.is_feed() {
            self.load_tab(self.active_tab, 1, false, cx);
        } else {
            cx.notify();
        }
    }

    pub fn load_next_page(&mut self, cx: &mut Context<Self>) {
        if let Some((_, page, true)) = self.pages.get(&self.active_tab) {
            self.load_tab(self.active_tab, *page + 1, true, cx);
        }
    }

    fn build_query(&self, tab: NavTab, page: u32, cx: &App) -> FeedQuery {
        let cfg = self.config_snapshot();
        let monitors = self.monitors_snapshot();
        let primary = monitors.iter().find(|m| m.is_primary).or(monitors.first());
        let mut query = if self.filter_by_screen
            && let Some(m) = primary
        {
            FeedQuery::for_monitor(m)
        } else {
            FeedQuery::default()
        };
        query.keyword = self.search_input.read(cx).value().to_string();
        query.page = page.max(1);
        query.sorting = self.wallhaven_sorting;
        query.purity = cfg.wallhaven_purity;
        query.api_key = match tab {
            NavTab::Pexels => (!cfg.pexels_api_key.is_empty()).then_some(cfg.pexels_api_key),
            NavTab::Unsplash => {
                (!cfg.unsplash_access_key.is_empty()).then_some(cfg.unsplash_access_key)
            }
            _ => (!cfg.wallhaven_api_key.is_empty()).then_some(cfg.wallhaven_api_key),
        };
        query
    }

    pub fn load_tab(&mut self, tab: NavTab, page: u32, append: bool, cx: &mut Context<Self>) {
        if !tab.is_feed() {
            return;
        }
        let query = self.build_query(tab, page, cx);
        let backend = self.backend.clone();
        self.loading = true;
        if !append {
            self.banner = None;
        }
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match tab {
                        NavTab::Bing => backend.fetch_bing(&query),
                        NavTab::Wallhaven => backend.fetch_wallhaven(&query),
                        NavTab::Pexels => backend.fetch_pexels(&query),
                        NavTab::Unsplash => backend.fetch_unsplash(&query),
                        NavTab::Local => backend.fetch_local(&query),
                        _ => unreachable!(),
                    }
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                view.loading = false;
                match result {
                    Ok(feed) => {
                        if append
                            && let Some((existing, cur_page, has_more)) = view.pages.get_mut(&tab)
                        {
                            let seen: HashSet<String> =
                                existing.iter().map(|i| i.key.clone()).collect();
                            for item in feed.items {
                                if !seen.contains(&item.key) {
                                    existing.push(item);
                                }
                            }
                            *cur_page = feed.page;
                            *has_more = feed.has_more;
                        } else {
                            view.pages
                                .insert(tab, (feed.items, feed.page, feed.has_more));
                        }
                    }
                    Err(err) => {
                        tracing::warn!(tab = ?tab, error = %err, "feed load failed");
                        view.banner = Some(BannerMessage {
                            kind: BannerKind::Error,
                            text: err.user_message(),
                            show_network_actions: err.is_network_or_proxy()
                                || err.is_rate_limited()
                                || (tab != NavTab::Local
                                    && !matches!(err, app_core::CoreError::ApiKeyRequired(_))),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn request_thumbnail_if_needed(
        &mut self,
        item: &WallpaperItem,
        cx: &mut Context<Self>,
    ) {
        if self.thumb_paths.contains_key(&item.key)
            || self.thumb_in_flight.contains(&item.key)
            || self.thumb_failed.contains(&item.key)
            || self.thumb_in_flight.len() >= MAX_CONCURRENT_THUMBS
        {
            return;
        }
        let key = item.key.clone();
        let item_clone = item.clone();
        let backend = self.backend.clone();
        let limit_bytes = self.config_snapshot().thumb_cache_limit_mb * 1024 * 1024;
        self.thumb_in_flight.insert(key.clone());

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.ensure_thumbnail(&item_clone, limit_bytes) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.thumb_in_flight.remove(&key);
                match res {
                    Ok(path) => {
                        view.thumb_paths.insert(key, path);
                    }
                    Err(err) => {
                        tracing::debug!(key = %key, error = %err, "thumbnail load failed");
                        view.thumb_failed.insert(key);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn on_click_apply_item(&mut self, item: WallpaperItem, cx: &mut Context<Self>) {
        let monitors = self.monitors_snapshot();
        if monitors.len() > 1 {
            self.monitor_picker_item = Some(item);
            cx.notify();
        } else {
            self.apply_item_to_target(item, WallpaperTarget::All, cx);
        }
    }

    pub fn confirm_monitor_target(
        &mut self,
        item: WallpaperItem,
        target: WallpaperTarget,
        cx: &mut Context<Self>,
    ) {
        self.monitor_picker_item = None;
        self.apply_item_to_target(item, target, cx);
    }

    pub fn cancel_monitor_picker(&mut self, cx: &mut Context<Self>) {
        self.monitor_picker_item = None;
        cx.notify();
    }

    fn apply_item_to_target(
        &mut self,
        item: WallpaperItem,
        target: WallpaperTarget,
        cx: &mut Context<Self>,
    ) {
        let (cfg_snapshot, limit_bytes, fit, protected) = {
            let guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            (
                guard.config.clone(),
                guard.config.original_cache_limit_mb * 1024 * 1024,
                guard.config.default_fit,
                guard.state.protected_paths(),
            )
        };
        let backend = self.backend.clone();
        let target_desc = match &target {
            WallpaperTarget::All => "全部屏幕".to_string(),
            WallpaperTarget::Span => "跨屏拼接".to_string(),
            WallpaperTarget::Monitor(id) => format!("显示器 {id}"),
        };
        self.banner = Some(BannerMessage {
            kind: BannerKind::Info,
            text: format!("正在下载并应用：{}...", item.title),
            show_network_actions: false,
        });
        cx.notify();

        cx.spawn(async move |this, cx| {
            let item_dl = item.clone();
            let res = cx
                .background_executor()
                .spawn(async move {
                    let path = backend.ensure_original(&item_dl, limit_bytes, &protected)?;
                    backend.apply_wallpaper(target, &path, fit)?;
                    backend.on_wallpaper_applied(&item_dl, &cfg_snapshot);
                    Ok::<PathBuf, app_core::CoreError>(path)
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                match res {
                    Ok(local_path) => {
                        let mut entry = item.to_entry();
                        entry.local_path = Some(local_path.clone());
                        {
                            let mut guard = view.shared.lock().unwrap_or_else(|e| e.into_inner());
                            guard.state.record_applied(
                                entry,
                                local_path,
                                target_desc,
                                now_epoch_secs(),
                            );
                            let _ = guard.state.save(&guard.paths.state_file);
                            view.cache_stats = view
                                .backend
                                .cache_stats(&guard.state.protected_paths());
                        }
                        view.banner = Some(BannerMessage {
                            kind: BannerKind::Info,
                            text: format!("已应用壁纸：{}", item.title),
                            show_network_actions: false,
                        });
                        view.notify_controller(AppCommand::SyncTray);
                    }
                    Err(err) => {
                        tracing::error!(error = %err, "failed to apply wallpaper");
                        view.banner = Some(BannerMessage {
                            kind: BannerKind::Error,
                            text: err.user_message(),
                            show_network_actions: err.is_network_or_proxy(),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_favorite_item(&mut self, item: WallpaperItem, cx: &mut Context<Self>) {
        let now_fav = {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            let mut entry = item.to_entry();
            if entry.local_path.is_none()
                && let Some(curr) = &guard.state.current
                && curr.entry.key == entry.key
            {
                entry.local_path = Some(curr.local_path.clone());
            }
            let fav = guard.state.toggle_favorite(entry);
            let _ = guard.state.save(&guard.paths.state_file);
            fav
        };
        self.banner = Some(BannerMessage {
            kind: BannerKind::Info,
            text: if now_fav {
                format!("已收藏：{}", item.title)
            } else {
                format!("已取消收藏：{}", item.title)
            },
            show_network_actions: false,
        });
        self.notify_controller(AppCommand::SyncTray);
        cx.notify();
    }

    pub fn blacklist_item(&mut self, key: &str, cx: &mut Context<Self>) {
        let was_current = {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            let curr = guard
                .state
                .current
                .as_ref()
                .is_some_and(|c| c.entry.key == key);
            guard.state.blacklist_key(key);
            let _ = guard.state.save(&guard.paths.state_file);
            curr
        };
        if was_current {
            self.notify_controller(AppCommand::NextWallpaper);
        } else {
            self.notify_controller(AppCommand::SyncTray);
        }
        self.banner = Some(BannerMessage {
            kind: BannerKind::Info,
            text: "已拉黑该壁纸，后续将自动跳过".to_string(),
            show_network_actions: false,
        });
        cx.notify();
    }

    pub(crate) fn update_config(
        &mut self,
        f: impl FnOnce(&mut AppConfig),
        cx: &mut Context<Self>,
    ) {
        let cfg = {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            f(&mut guard.config);
            guard.config.sanitize();
            let _ = guard.config.save(&guard.paths.config_file);
            guard.config.clone()
        };
        let _ = cfg;
        self.notify_controller(AppCommand::ConfigChanged);
        cx.notify();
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
        self.wallhaven_sorting = sorting;
        self.update_config(|c| c.wallhaven_sorting = sorting, cx);
        if self.active_tab == NavTab::Wallhaven {
            self.load_tab(NavTab::Wallhaven, 1, false, cx);
        }
    }

    pub(crate) fn save_wallhaven_key(&mut self, cx: &mut Context<Self>) {
        let key = self.wallhaven_key_input.read(cx).value().trim().to_string();
        self.update_config(|c| c.wallhaven_api_key = key, cx);
        self.backend.clear_feed_caches();
        self.banner = Some(BannerMessage {
            kind: BannerKind::Info,
            text: "Wallhaven API Key 已保存".to_string(),
            show_network_actions: false,
        });
        cx.notify();
    }

    pub(crate) fn save_pexels_key(&mut self, cx: &mut Context<Self>) {
        let key = self.pexels_key_input.read(cx).value().trim().to_string();
        self.update_config(|c| c.pexels_api_key = key, cx);
        self.backend.clear_feed_caches();
        self.pages.remove(&NavTab::Pexels);
        self.banner = Some(BannerMessage {
            kind: BannerKind::Info,
            text: "Pexels API Key 已保存".to_string(),
            show_network_actions: false,
        });
        cx.notify();
    }

    pub(crate) fn save_unsplash_key(&mut self, cx: &mut Context<Self>) {
        let key = self.unsplash_key_input.read(cx).value().trim().to_string();
        self.update_config(|c| c.unsplash_access_key = key, cx);
        self.backend.clear_feed_caches();
        self.pages.remove(&NavTab::Unsplash);
        self.banner = Some(BannerMessage {
            kind: BannerKind::Info,
            text: "Unsplash Access Key 已保存".to_string(),
            show_network_actions: false,
        });
        cx.notify();
    }

    pub(crate) fn set_backdrop_mode(
        &mut self,
        mode: WindowBackdropMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.update_config(|c| c.backdrop_mode = mode, cx);
        let is_dark = resolve_is_dark(self.config_snapshot().theme_mode);
        apply_window_backdrop(mode, is_dark, window);
        cx.notify();
    }

    pub(crate) fn set_sync_wallpaper_with_theme(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.update_config(|c| c.sync_wallpaper_with_theme = enabled, cx);
    }

    pub(crate) fn save_theme_keywords(&mut self, cx: &mut Context<Self>) {
        let light_kw = self.light_kw_input.read(cx).value().trim().to_string();
        let dark_kw = self.dark_kw_input.read(cx).value().trim().to_string();
        self.update_config(
            |c| {
                c.light_wallpaper_keyword = light_kw;
                c.dark_wallpaper_keyword = dark_kw;
            },
            cx,
        );
        self.banner = Some(BannerMessage {
            kind: BannerKind::Info,
            text: "深浅色壁纸搜索偏好已保存".to_string(),
            show_network_actions: false,
        });
        cx.notify();
    }

    pub(crate) fn open_attribution_url(&mut self, url: &str, cx: &mut Context<Self>) {
        if let Err(err) = self.backend.open_external_url(url) {
            self.banner = Some(BannerMessage {
                kind: BannerKind::Warning,
                text: err.user_message(),
                show_network_actions: false,
            });
            cx.notify();
        }
    }

    pub(crate) fn add_local_folder_from_input(&mut self, cx: &mut Context<Self>) {
        let raw = self.local_folder_input.read(cx).value().trim().to_string();
        if raw.is_empty() {
            return;
        }
        let path = PathBuf::from(&raw);
        if !path.is_dir() {
            self.banner = Some(BannerMessage {
                kind: BannerKind::Warning,
                text: format!("目录不存在或无法访问：{raw}"),
                show_network_actions: false,
            });
            cx.notify();
            return;
        }
        let updated = {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            if !guard.config.local_folder_paths.contains(&path) {
                guard.config.local_folder_paths.push(path);
                let _ = guard.config.save(&guard.paths.config_file);
            }
            guard.config.local_folder_paths.clone()
        };
        self.backend.set_local_folders(updated);
        self.pages.remove(&NavTab::Local);
        self.banner = Some(BannerMessage {
            kind: BannerKind::Info,
            text: format!("已添加本地图库目录：{raw}"),
            show_network_actions: false,
        });
        cx.notify();
    }

    pub(crate) fn remove_local_folder(&mut self, path: &PathBuf, cx: &mut Context<Self>) {
        let updated = {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            guard.config.local_folder_paths.retain(|p| p != path);
            let _ = guard.config.save(&guard.paths.config_file);
            guard.config.local_folder_paths.clone()
        };
        self.backend.set_local_folders(updated);
        self.pages.remove(&NavTab::Local);
        cx.notify();
    }

    pub(crate) fn set_proxy_mode(&mut self, mode: ProxyMode, cx: &mut Context<Self>) {
        self.update_config(|c| c.proxy_mode = mode, cx);
    }

    pub(crate) fn save_proxy_settings(&mut self, cx: &mut Context<Self>) {
        let url = self.proxy_url_input.read(cx).value().trim().to_string();
        let cfg = {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            guard.config.custom_proxy_url = url;
            guard.config.sanitize();
            let _ = guard.config.save(&guard.paths.config_file);
            guard.config.clone()
        };
        match self.backend.reload_proxy(&cfg) {
            Ok(()) => {
                self.banner = Some(BannerMessage {
                    kind: BannerKind::Info,
                    text: "代理设置已保存并立即生效".to_string(),
                    show_network_actions: false,
                });
            }
            Err(err) => {
                self.banner = Some(BannerMessage {
                    kind: BannerKind::Error,
                    text: err.user_message(),
                    show_network_actions: false,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn set_theme_mode(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        self.update_config(|c| c.theme_mode = mode, cx);
        apply_theme(mode, cx);
        cx.notify();
    }

    pub(crate) fn set_autostart(&mut self, enabled: bool, cx: &mut Context<Self>) {
        match self.backend.apply_autostart(enabled) {
            Ok(()) => {
                self.update_config(|c| c.autostart = enabled, cx);
                self.banner = Some(BannerMessage {
                    kind: BannerKind::Info,
                    text: if enabled {
                        "已开启开机自启"
                    } else {
                        "已关闭开机自启"
                    }
                    .to_string(),
                    show_network_actions: false,
                });
            }
            Err(err) => {
                self.banner = Some(BannerMessage {
                    kind: BannerKind::Error,
                    text: err.user_message(),
                    show_network_actions: false,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn clear_disk_cache(&mut self, cx: &mut Context<Self>) {
        let protected = self
            .shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .state
            .protected_paths();
        let (thumbs_rep, orig_rep) = self.backend.clear_cache(&protected);
        self.thumb_paths.clear();
        self.thumb_failed.clear();
        self.l1_cache.update(cx, |c, cx| {
            let _ = c.clear_all(None, cx);
        });
        self.cache_stats = self.backend.cache_stats(&protected);
        let freed = thumbs_rep.freed_bytes + orig_rep.freed_bytes;
        self.banner = Some(BannerMessage {
            kind: BannerKind::Info,
            text: format!("已清理缓存，释放 {}", CacheStats::format_mb(freed)),
            show_network_actions: false,
        });
        cx.notify();
    }

    pub(crate) fn open_logs_dir(&mut self, cx: &mut Context<Self>) {
        let dir = self.logs_dir();
        if let Err(err) = self.backend.open_logs_dir(&dir) {
            self.banner = Some(BannerMessage {
                kind: BannerKind::Error,
                text: err.user_message(),
                show_network_actions: false,
            });
            cx.notify();
        }
    }

    pub(crate) fn notify_controller(&self, cmd: AppCommand) {
        if let Some(tx) = &self.command_tx {
            tx.send(cmd);
        }
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let backdrop = self.config_snapshot().backdrop_mode;
        let sidebar_bg = sidebar_bg_with_backdrop(cx.theme().sidebar, backdrop);
        let border = cx.theme().border;
        let fg = cx.theme().foreground;
        let muted_fg = cx.theme().muted_foreground;
        let monitors = self.monitors_snapshot();
        let mon_summary = if monitors.len() > 1 {
            format!("{} 屏在线", monitors.len())
        } else if let Some(m) = monitors.first() {
            format!("{}×{} · {}", m.width, m.height, m.aspect_label())
        } else {
            "未检测到显示器".to_string()
        };
        let paused = self
            .shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .scheduler
            .paused;
        let cfg = self.config_snapshot();
        let rot_text = if !cfg.rotation_enabled {
            "自动轮换已关闭"
        } else if paused {
            "自动轮换已暂停"
        } else {
            "自动轮换运行中"
        };

        let mut nav = div().flex().flex_col().gap_1().flex_1();
        for tab in NavTab::ALL {
            let tab = *tab;
            let active = self.active_tab == tab;
            let btn = Button::new(tab.id_str())
                .w_full()
                .justify_start()
                .icon(Icon::default().path(tab.icon_path()))
                .label(tab.label())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.switch_tab(tab, cx);
                }));
            nav = nav.child(if active { btn.primary() } else { btn.ghost() });
        }

        div()
            .w(px(216.0))
            .h_full()
            .bg(sidebar_bg)
            .border_r_1()
            .border_color(border)
            .p_3()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .px_2()
                    .py_1()
                    .flex()
                    .flex_col()
                    .child(div().text_lg().text_color(fg).child("Walldeck"))
                    .child(div().text_xs().text_color(muted_fg).child("Windows 11 静态壁纸")),
            )
            .child(nav)
            .child(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(fg).child(mon_summary))
                    .child(div().text_xs().text_color(muted_fg).child(rot_text)),
            )
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let fg = cx.theme().foreground;
        let show_search = self.active_tab.is_feed();

        let mut right = div().flex().flex_row().items_center().gap_2();

        if self.active_tab == NavTab::Wallhaven {
            for s in WallhavenSorting::ALL {
                let sorting = *s;
                let active = self.wallhaven_sorting == sorting;
                let btn = Button::new(SharedString::from(format!("toolbar-sort-{sorting:?}")))
                    .xsmall()
                    .label(s.label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.wallhaven_sorting = sorting;
                        this.load_tab(NavTab::Wallhaven, 1, false, cx);
                    }));
                right = right.child(if active { btn.primary() } else { btn.ghost() });
            }
        }

        if show_search {
            right = right
                .child(div().w(px(200.0)).child(Input::new(&self.search_input)))
                .child(
                    Button::new("toolbar-filter-screen")
                        .xsmall()
                        .label(if self.filter_by_screen {
                            "按屏筛选: 开"
                        } else {
                            "按屏筛选: 关"
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.filter_by_screen = !this.filter_by_screen;
                            this.reload_active_tab(cx);
                        })),
                )
                .child(
                    Button::new("toolbar-refresh")
                        .ghost()
                        .small()
                        .icon(IconName::RefreshCw)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reload_active_tab(cx);
                        })),
                );
        }

        right = right
            .child(
                Button::new("toolbar-prev")
                    .ghost()
                    .small()
                    .label("上一张")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.notify_controller(AppCommand::PrevWallpaper);
                        cx.notify();
                    })),
            )
            .child(
                Button::new("toolbar-next")
                    .outline()
                    .small()
                    .label("下一张")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.notify_controller(AppCommand::NextWallpaper);
                        cx.notify();
                    })),
            );

        div()
            .w_full()
            .pb_3()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .id("active-tab-title")
                    .role(Role::Heading)
                    .test_support()
                    .aria_label(self.active_tab.label())
                    .text_xl()
                    .text_color(fg)
                    .child(self.active_tab.label()),
            )
            .child(right)
    }

    fn render_banner(&self, banner: &BannerMessage, cx: &mut Context<Self>) -> impl IntoElement {
        let (bg, border, icon) = match banner.kind {
            BannerKind::Error => (
                gpui_kit::rgba(0xef444422),
                gpui_kit::rgba(0xef444466),
                IconName::TriangleAlert,
            ),
            BannerKind::Warning => (
                gpui_kit::rgba(0xf59e0b22),
                gpui_kit::rgba(0xf59e0b66),
                IconName::TriangleAlert,
            ),
            BannerKind::Info => (
                gpui_kit::rgba(0x3b82f622),
                gpui_kit::rgba(0x3b82f666),
                IconName::Info,
            ),
        };
        let fg = cx.theme().foreground;
        let mut actions = div().flex().flex_row().items_center().gap_2();
        if banner.show_network_actions {
            actions = actions
                .child(
                    Button::new("banner-retry-btn")
                        .outline()
                        .xsmall()
                        .label("重试")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reload_active_tab(cx);
                        })),
                )
                .child(
                    Button::new("banner-proxy-btn")
                        .outline()
                        .xsmall()
                        .label("配置代理")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.switch_tab(NavTab::Settings, cx);
                        })),
                )
                .child(
                    Button::new("banner-local-btn")
                        .outline()
                        .xsmall()
                        .label("切换本地图库")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.switch_tab(NavTab::Local, cx);
                        })),
                );
        }
        actions = actions.child(
            Button::new("banner-dismiss-btn")
                .ghost()
                .xsmall()
                .icon(IconName::Close)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.banner = None;
                    cx.notify();
                })),
        );

        div()
            .id("status-banner")
            .role(Role::Status)
            .test_support()
            .aria_label(banner.text.clone())
            .w_full()
            .mb_3()
            .px_3()
            .py_2()
            .rounded(px(8.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .flex_1()
                    .min_w_0()
                    .child(Icon::new(icon).small().text_color(fg))
                    .child(div().text_sm().text_color(fg).truncate().child(banner.text.clone())),
            )
            .child(actions)
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted_fg = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let (current_label, attr_link) = {
            let guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(curr) = &guard.state.current {
                let text = if let Some(author) = &curr.entry.author_name {
                    format!("当前：{} · Photo by {author}", curr.entry.title)
                } else {
                    format!("当前：{}", curr.entry.title)
                };
                let link = curr
                    .entry
                    .author_url
                    .clone()
                    .or_else(|| (!curr.entry.page_url.is_empty()).then(|| curr.entry.page_url.clone()));
                (text, link)
            } else {
                ("当前：尚未应用壁纸".to_string(), None)
            }
        };
        let (l1_count, l1_bytes) = self.l1_stats(cx);

        let mut left = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(current_label);
        if let Some(url) = attr_link {
            left = left.child(
                Button::new("status-attribution-link")
                    .ghost()
                    .xsmall()
                    .label("查看出处")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_attribution_url(&url, cx);
                    })),
            );
        }

        div()
            .w_full()
            .pt_2()
            .border_t_1()
            .border_color(border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .text_xs()
            .text_color(muted_fg)
            .child(left)
            .child(format!(
                "L1 缓存：{l1_count} 张 ({}) · L2 缩略图：{}",
                CacheStats::format_mb(l1_bytes as u64),
                CacheStats::format_mb(self.cache_stats.thumb_bytes),
            ))
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let backdrop = self.config_snapshot().backdrop_mode;
        let bg = root_bg_with_backdrop(cx.theme().background, backdrop);
        let fg = cx.theme().foreground;
        let banner = self.banner.clone();
        let picker_item = self.monitor_picker_item.clone();
        let monitors = self.monitors_snapshot();

        let body = if self.active_tab == NavTab::Settings {
            render_settings(self, cx)
        } else {
            render_gallery(self, window, cx)
        };

        let mut main_col = div()
            .flex_1()
            .h_full()
            .min_w_0()
            .p_5()
            .flex()
            .flex_col()
            .child(self.render_toolbar(cx));

        if let Some(b) = banner {
            main_col = main_col.child(self.render_banner(&b, cx));
        }

        main_col = main_col.child(body).child(self.render_status_bar(cx));

        let mut root = div()
            .relative()
            .size_full()
            .bg(bg)
            .text_color(fg)
            .flex()
            .flex_row()
            .child(self.render_sidebar(cx))
            .child(main_col);

        if let Some(item) = picker_item {
            root = root.child(render_monitor_picker(&item, &monitors, cx));
        }

        root
    }
}
