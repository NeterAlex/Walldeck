use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use app_core::{ApplicationService, CacheStats, FeedQuery, WallpaperItem};
use app_domain::{
    AppConfig, AppPaths, FeedSource, MAX_ORIGINAL_CACHE_MB, MAX_THUMB_CACHE_MB,
    MIN_ORIGINAL_CACHE_MB, MIN_THUMB_CACHE_MB, MonitorInfo, RotationInterval, WallpaperFitMode,
    WallpaperTarget, WindowBackdropMode,
};
use app_domain::{ProxyMode, RotationSource, ThemeMode, WallhavenSorting, now_epoch_secs};
use gpui_kit::base::VirtualListScrollHandle;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::{
    AnyView, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _,
    Window, div, px,
};
use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};

use crate::app_shell::AppCommand;
use crate::download::save_download_copy;
use crate::event_queue::WakeSender;
use crate::image_cache::{DEFAULT_L1_LIMIT_BYTES, L1ImageCache};
use crate::theme::{
    FluentTokens, apply_theme, apply_window_backdrop, fluent_tokens, resolve_is_dark,
    root_bg_with_backdrop, sidebar_bg_with_backdrop,
};
use crate::views::gallery::render_gallery;
use crate::views::monitor_picker::render_monitor_picker;
use crate::views::preview::render_preview_overlay;
use crate::views::settings::{SettingsCategory, render_settings};

const MAX_CONCURRENT_THUMBS: usize = 6;
const PREVIEW_FETCH_DEBOUNCE: Duration = Duration::from_millis(150);

#[derive(Debug, Clone)]
pub(crate) struct PreviewState {
    pub(crate) item: WallpaperItem,
    pub(crate) resolved_original: Option<PathBuf>,
    pub(crate) loading_original: bool,
    pub(crate) original_error: Option<String>,
    pub(crate) request_id: u64,
}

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

    fn supports_search(self) -> bool {
        matches!(
            self,
            Self::Wallhaven | Self::Pexels | Self::Unsplash | Self::Local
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

struct TooltipLabel {
    text: SharedString,
}

impl Render for TooltipLabel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded(px(5.0))
            .bg(cx.theme().background)
            .border_1()
            .border_color(cx.theme().border)
            .text_xs()
            .text_color(cx.theme().foreground)
            .child(self.text.clone())
    }
}

pub(crate) fn ui_tooltip(
    text: &'static str,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    ui_tooltip_text(SharedString::from(text))
}

pub(crate) fn ui_tooltip_text(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| TooltipLabel { text: text.clone() }).into()
}

pub struct MainWindow {
    pub(crate) service: Arc<ApplicationService>,
    pub(crate) command_tx: Option<WakeSender<AppCommand>>,
    pub(crate) l1_cache: Entity<L1ImageCache>,
    pub(crate) preview_cache: Entity<L1ImageCache>,
    pub(crate) preview_focus: FocusHandle,
    pub(crate) gallery_scroll: VirtualListScrollHandle,

    pub(crate) active_tab: NavTab,
    pub(crate) settings_category: SettingsCategory,
    pub(crate) proxy_mode_selection: ProxyMode,
    pub(crate) folder_picker_open: bool,
    pub(crate) loading: bool,
    pub(crate) filter_by_screen: bool,
    pub(crate) wallhaven_sorting: WallhavenSorting,
    pub(crate) pages: HashMap<NavTab, (Vec<WallpaperItem>, u32, bool)>,
    pub(crate) thumb_paths: HashMap<String, PathBuf>,
    pub(crate) thumb_in_flight: HashSet<String>,
    pub(crate) thumb_failed: HashSet<String>,
    pub(crate) downloads_in_flight: HashSet<String>,
    pub(crate) banner: Option<BannerMessage>,
    pub(crate) preview: Option<PreviewState>,
    preview_request_id: u64,
    pub(crate) monitor_picker_item: Option<WallpaperItem>,
    pub(crate) cache_stats: CacheStats,

    // Controls
    pub(crate) search_input: Entity<InputState>,
    pub(crate) settings_search_input: Entity<InputState>,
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
        service: Arc<ApplicationService>,
        l1_cache: Entity<L1ImageCache>,
        command_tx: Option<WakeSender<AppCommand>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let snapshot = service.snapshot();
        let cfg = snapshot.config;
        let cache_stats = service.cache_stats();

        let search_input = cx.new(|cx| InputState::new(window, cx));
        search_input.update(cx, |state, cx| {
            state.set_placeholder("搜索壁纸...", window, cx);
        });
        let settings_search_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_placeholder("搜索设置", window, cx);
            s
        });
        let wallhaven_key_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_placeholder("留空仅浏览常规内容", window, cx);
            s.set_value(cfg.wallhaven_api_key.clone(), window, cx);
            s
        });
        let pexels_key_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_placeholder("填入 Pexels API Key", window, cx);
            s.set_value(cfg.pexels_api_key.clone(), window, cx);
            s
        });
        let unsplash_key_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_placeholder("填入 Unsplash Access Key", window, cx);
            s.set_value(cfg.unsplash_access_key.clone(), window, cx);
            s
        });
        let light_kw_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_placeholder("例如：sky, minimal", window, cx);
            s.set_value(cfg.light_wallpaper_keyword.clone(), window, cx);
            s
        });
        let dark_kw_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_placeholder("例如：night, dark", window, cx);
            s.set_value(cfg.dark_wallpaper_keyword.clone(), window, cx);
            s
        });
        let local_folder_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_placeholder(r"例如：D:\Wallpapers", window, cx);
            s
        });
        let proxy_url_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_placeholder("http://127.0.0.1:7890", window, cx);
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
        subs.push(
            cx.subscribe(&search_input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.reload_active_tab(cx);
                } else if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        );
        subs.push(
            cx.subscribe(&settings_search_input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        );
        subs.push(
            cx.subscribe(&thumb_limit_slider, |this, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(val) = event {
                    let mb =
                        (val.start().round() as u64).clamp(MIN_THUMB_CACHE_MB, MAX_THUMB_CACHE_MB);
                    this.update_config(|c| c.thumb_cache_limit_mb = mb, cx);
                }
            }),
        );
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

        let preview_cache = L1ImageCache::with_limits(DEFAULT_L1_LIMIT_BYTES, 1, cx);
        let preview_focus = cx.focus_handle();

        let mut view = Self {
            service,
            command_tx,
            l1_cache,
            preview_cache,
            preview_focus,
            gallery_scroll: VirtualListScrollHandle::new(),
            active_tab: NavTab::Bing,
            settings_category: SettingsCategory::Appearance,
            proxy_mode_selection: cfg.proxy_mode,
            folder_picker_open: false,
            loading: false,
            filter_by_screen: true,
            wallhaven_sorting: cfg.wallhaven_sorting,
            pages: HashMap::new(),
            thumb_paths: HashMap::new(),
            thumb_in_flight: HashSet::new(),
            thumb_failed: HashSet::new(),
            downloads_in_flight: HashSet::new(),
            banner: None,
            preview: None,
            preview_request_id: 0,
            monitor_picker_item: None,
            cache_stats,
            search_input,
            settings_search_input,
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
        self.cache_stats = self.service.cache_stats();
        cx.notify();
    }

    pub(crate) fn config_snapshot(&self) -> AppConfig {
        self.service.snapshot().config
    }

    pub(crate) fn paths_snapshot(&self) -> AppPaths {
        self.service.snapshot().paths
    }

    pub(crate) fn logs_dir(&self) -> PathBuf {
        self.paths_snapshot().logs_dir
    }

    pub(crate) fn monitors_snapshot(&self) -> Vec<MonitorInfo> {
        self.service.snapshot().monitors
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
        self.service.snapshot().state.is_favorite(key)
    }

    pub(crate) fn is_current(&self, key: &str) -> bool {
        self.service
            .snapshot()
            .state
            .current
            .as_ref()
            .is_some_and(|c| c.entry.key == key)
    }

    pub(crate) fn thumb_path(&self, key: &str) -> Option<&PathBuf> {
        self.thumb_paths.get(key)
    }

    pub(crate) fn is_downloading(&self, key: &str) -> bool {
        self.downloads_in_flight.contains(key)
    }

    pub(crate) fn current_has_more(&self) -> bool {
        self.pages
            .get(&self.active_tab)
            .is_some_and(|(_, _, more)| *more)
    }

    pub(crate) fn visible_items(&self) -> Vec<WallpaperItem> {
        let state = self.service.snapshot().state;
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
        self.close_preview(None, cx);
        if tab == NavTab::Settings {
            self.cache_stats = self.service.cache_stats();
        } else if tab.is_feed() && !self.pages.contains_key(&tab) {
            self.load_tab(tab, 1, false, cx);
            return;
        }
        cx.notify();
    }

    pub(crate) fn open_settings_category(
        &mut self,
        category: SettingsCategory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.active_tab = NavTab::Settings;
        self.settings_category = category;
        self.monitor_picker_item = None;
        self.close_preview(None, cx);
        self.settings_search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        if category == SettingsCategory::Storage {
            self.cache_stats = self.service.cache_stats();
        }
        cx.notify();
    }

    pub fn set_settings_search_query(
        &mut self,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_search_input.update(cx, |input, cx| {
            input.set_value(query.to_string(), window, cx);
        });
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
        let service = self.service.clone();
        self.loading = true;
        if !append {
            self.banner = None;
        }
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    service.fetch(
                        match tab {
                            NavTab::Bing => FeedSource::Bing,
                            NavTab::Wallhaven => FeedSource::Wallhaven,
                            NavTab::Pexels => FeedSource::Pexels,
                            NavTab::Unsplash => FeedSource::Unsplash,
                            NavTab::Local => FeedSource::Local,
                            _ => return Err(app_core::CoreError::EmptyFeed),
                        },
                        &query,
                    )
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
        let service = self.service.clone();
        let limit_bytes = self.config_snapshot().thumb_cache_limit_mb * 1024 * 1024;
        self.thumb_in_flight.insert(key.clone());

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { service.ensure_thumbnail(&item_clone, limit_bytes) })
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

    pub(crate) fn download_wallpaper(&mut self, item: WallpaperItem, cx: &mut Context<Self>) {
        let key = item.key.clone();
        if !self.downloads_in_flight.insert(key.clone()) {
            return;
        }

        let snapshot = self.service.snapshot();
        let downloads_dir = snapshot.paths.downloads_dir;
        let original_limit_bytes = snapshot.config.original_cache_limit_mb * 1024 * 1024;
        let protected_paths = snapshot.state.protected_paths();
        let service = self.service.clone();
        self.banner = Some(BannerMessage {
            kind: BannerKind::Info,
            text: format!("正在下载图片：{}...", item.title),
            show_network_actions: false,
        });
        cx.notify();

        cx.spawn(async move |this, cx| {
            let download_item = item.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let original = service.ensure_original(
                        &download_item,
                        original_limit_bytes,
                        &protected_paths,
                    )?;
                    save_download_copy(&original, &downloads_dir, &download_item.title)
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                view.downloads_in_flight.remove(&key);
                view.banner = Some(match result {
                    Ok(path) => BannerMessage {
                        kind: BannerKind::Info,
                        text: format!("图片已下载到：{}", path.display()),
                        show_network_actions: false,
                    },
                    Err(error) => BannerMessage {
                        kind: BannerKind::Error,
                        text: format!("图片下载失败：{}", error.user_message()),
                        show_network_actions: false,
                    },
                });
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

    pub(crate) fn open_preview(
        &mut self,
        item: WallpaperItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .preview
            .as_ref()
            .is_some_and(|preview| preview.item.key == item.key)
        {
            self.preview_focus.focus(window, cx);
            return;
        }

        self.preview_request_id = self.preview_request_id.wrapping_add(1);
        let request_id = self.preview_request_id;
        self.preview_cache.update(cx, |cache, cx| {
            let _ = cache.clear_all(Some(window), cx);
        });

        let existing = self.service.existing_original_path(&item);
        let loading_original = existing.is_none();
        self.preview = Some(PreviewState {
            item: item.clone(),
            resolved_original: existing,
            loading_original,
            original_error: None,
            request_id,
        });
        self.preview_focus.focus(window, cx);
        cx.notify();

        if !loading_original {
            return;
        }

        let snapshot = self.service.snapshot();
        let original_limit_bytes = snapshot.config.original_cache_limit_mb * 1024 * 1024;
        let protected_paths = snapshot.state.protected_paths();
        let service = self.service.clone();

        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PREVIEW_FETCH_DEBOUNCE).await;
            let still_active = this
                .update(cx, |view, _| {
                    view.preview
                        .as_ref()
                        .is_some_and(|preview| preview.request_id == request_id)
                })
                .unwrap_or(false);
            if !still_active {
                return;
            }

            let item_for_fetch = item.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    service.ensure_original(&item_for_fetch, original_limit_bytes, &protected_paths)
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                let Some(preview) = view.preview.as_mut() else {
                    return;
                };
                if preview.request_id != request_id {
                    return;
                }
                preview.loading_original = false;
                match result {
                    Ok(path) => {
                        preview.resolved_original = Some(path);
                        preview.original_error = None;
                    }
                    Err(error) => {
                        tracing::debug!(key = %item.key, %error, "preview original load failed");
                        preview.original_error = Some("原图加载失败，当前显示缩略图".to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn close_preview(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.preview_request_id = self.preview_request_id.wrapping_add(1);
        let had_preview = self.preview.take().is_some();
        if had_preview {
            self.preview_cache.update(cx, |cache, cx| {
                let _ = cache.clear_all(window, cx);
            });
            cx.notify();
        }
    }

    pub(crate) fn preview_position(&self) -> Option<(usize, usize)> {
        let key = self.preview.as_ref()?.item.key.as_str();
        let items = self.visible_items();
        let idx = items.iter().position(|item| item.key == key)?;
        Some((idx, items.len()))
    }

    pub(crate) fn step_preview(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(current_key) = self.preview.as_ref().map(|p| p.item.key.clone()) else {
            return;
        };
        let items = self.visible_items();
        let Some(idx) = items.iter().position(|item| item.key == current_key) else {
            self.close_preview(Some(window), cx);
            return;
        };
        let next_idx = idx as isize + delta;
        if next_idx < 0 || next_idx as usize >= items.len() {
            return;
        }
        let target = items[next_idx as usize].clone();
        self.open_preview(target, window, cx);
    }

    pub(crate) fn blacklist_preview_item(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.preview.as_ref().map(|p| p.item.key.clone()) else {
            return;
        };
        let prev_idx = self
            .visible_items()
            .iter()
            .position(|item| item.key == key)
            .unwrap_or(0);
        self.blacklist_item(&key, cx);
        let remaining = self.visible_items();
        if remaining.is_empty() {
            self.close_preview(Some(window), cx);
        } else {
            let next_item = remaining[prev_idx.min(remaining.len() - 1)].clone();
            self.open_preview(next_item, window, cx);
        }
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.keystroke.key.as_str() {
            "escape" if self.monitor_picker_item.is_some() => {
                self.cancel_monitor_picker(cx);
                cx.stop_propagation();
            }
            "escape" if self.preview.is_some() => {
                self.close_preview(Some(window), cx);
                cx.stop_propagation();
            }
            "left" if self.preview.is_some() && self.monitor_picker_item.is_none() => {
                self.step_preview(-1, window, cx);
                cx.stop_propagation();
            }
            "right" if self.preview.is_some() && self.monitor_picker_item.is_none() => {
                self.step_preview(1, window, cx);
                cx.stop_propagation();
            }
            key if key.eq_ignore_ascii_case("f")
                && event.keystroke.modifiers.control
                && !event.keystroke.modifiers.alt
                && !event.keystroke.modifiers.platform
                && self.active_tab == NavTab::Settings
                && self.preview.is_none()
                && self.monitor_picker_item.is_none() =>
            {
                let focus = self.settings_search_input.read(cx).focus_handle(cx);
                focus.focus(window, cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn apply_item_to_target(
        &mut self,
        item: WallpaperItem,
        target: WallpaperTarget,
        cx: &mut Context<Self>,
    ) {
        let snapshot = self.service.snapshot();
        let limit_bytes = snapshot.config.original_cache_limit_mb * 1024 * 1024;
        let fit = snapshot.config.default_fit;
        let protected = snapshot.state.protected_paths();
        let service = self.service.clone();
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
                    let path = service.ensure_original(&item_dl, limit_bytes, &protected)?;
                    service.apply_wallpaper(target, &path, fit)?;
                    service.on_wallpaper_applied(&item_dl);
                    Ok::<PathBuf, app_core::CoreError>(path)
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                match res {
                    Ok(local_path) => {
                        let mut entry = item.to_entry();
                        entry.local_path = Some(local_path.clone());
                        {
                            if let Err(error) = view.service.record_applied(
                                entry,
                                local_path,
                                target_desc,
                                now_epoch_secs(),
                                false,
                            ) {
                                tracing::error!(%error, "failed to persist applied wallpaper state");
                            }
                            view.cache_stats = view.service.cache_stats();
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
        let mut entry = item.to_entry();
        if entry.local_path.is_none()
            && let Some(current) = self.service.snapshot().state.current
            && current.entry.key == entry.key
        {
            entry.local_path = Some(current.local_path);
        }
        let now_fav = match self.service.toggle_favorite(entry) {
            Ok(favorite) => favorite,
            Err(error) => {
                self.banner = Some(BannerMessage {
                    kind: BannerKind::Error,
                    text: error.user_message(),
                    show_network_actions: false,
                });
                cx.notify();
                return;
            }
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
        let was_current = self
            .service
            .snapshot()
            .state
            .current
            .is_some_and(|current| current.entry.key == key);
        if let Err(error) = self.service.blacklist_key(key.to_string()) {
            self.banner = Some(BannerMessage {
                kind: BannerKind::Error,
                text: error.user_message(),
                show_network_actions: false,
            });
            cx.notify();
            return;
        }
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

    pub(crate) fn update_config(&mut self, f: impl FnOnce(&mut AppConfig), cx: &mut Context<Self>) {
        if let Err(error) = self.service.update_config_and_schedule(f) {
            self.banner = Some(BannerMessage {
                kind: BannerKind::Error,
                text: error.user_message(),
                show_network_actions: false,
            });
        }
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
        self.service.clear_feed_caches();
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
        self.service.clear_feed_caches();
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
        self.service.clear_feed_caches();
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
        if let Err(err) = self.service.open_external_url(url) {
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
        self.add_local_folder_path(PathBuf::from(&raw), &raw, cx);
    }

    pub(crate) fn browse_local_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.folder_picker_open {
            return;
        }
        let owner_hwnd = window.window_handle().ok().and_then(|handle| match handle.as_raw() {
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
                        view.banner = Some(BannerMessage {
                            kind: BannerKind::Warning,
                            text: error.user_message(),
                            show_network_actions: false,
                        });
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn add_local_folder_path(&mut self, path: PathBuf, raw: &str, cx: &mut Context<Self>) {
        if !path.is_dir() {
            self.banner = Some(BannerMessage {
                kind: BannerKind::Warning,
                text: format!("目录不存在或无法访问：{raw}"),
                show_network_actions: false,
            });
            cx.notify();
            return;
        }
        match self.service.update_config(|config| {
            if !config.local_folder_paths.contains(&path) {
                config.local_folder_paths.push(path.clone());
            }
        }) {
            Ok(config) => self.service.set_local_folders(config.local_folder_paths),
            Err(error) => {
                self.banner = Some(BannerMessage {
                    kind: BannerKind::Error,
                    text: error.user_message(),
                    show_network_actions: false,
                });
                cx.notify();
                return;
            }
        }
        self.pages.remove(&NavTab::Local);
        self.banner = Some(BannerMessage {
            kind: BannerKind::Info,
            text: format!("已添加本地图库目录：{raw}"),
            show_network_actions: false,
        });
        cx.notify();
    }

    pub(crate) fn remove_local_folder(&mut self, path: &PathBuf, cx: &mut Context<Self>) {
        match self.service.update_config(|config| {
            config.local_folder_paths.retain(|folder| folder != path);
        }) {
            Ok(config) => self.service.set_local_folders(config.local_folder_paths),
            Err(error) => {
                self.banner = Some(BannerMessage {
                    kind: BannerKind::Error,
                    text: error.user_message(),
                    show_network_actions: false,
                });
                cx.notify();
                return;
            }
        }
        self.pages.remove(&NavTab::Local);
        cx.notify();
    }

    pub(crate) fn set_proxy_mode(&mut self, mode: ProxyMode, cx: &mut Context<Self>) {
        if mode == ProxyMode::Custom {
            self.proxy_mode_selection = ProxyMode::Custom;
            let has_saved_url = !self.config_snapshot().custom_proxy_url.trim().is_empty();
            if has_saved_url {
                if let Err(error) = self.service.apply_proxy_settings(ProxyMode::Custom, None) {
                    self.banner = Some(BannerMessage {
                        kind: BannerKind::Error,
                        text: error.user_message(),
                        show_network_actions: false,
                    });
                } else {
                    self.notify_controller(AppCommand::ConfigChanged);
                }
            }
            cx.notify();
            return;
        }

        match self.service.apply_proxy_settings(mode, None) {
            Ok(_) => {
                self.proxy_mode_selection = mode;
                self.notify_controller(AppCommand::ConfigChanged);
            }
            Err(error) => {
                self.banner = Some(BannerMessage {
                    kind: BannerKind::Error,
                    text: error.user_message(),
                    show_network_actions: false,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn save_proxy_settings(&mut self, cx: &mut Context<Self>) {
        let url = self.proxy_url_input.read(cx).value().trim().to_string();
        match self
            .service
            .apply_proxy_settings(ProxyMode::Custom, Some(url))
        {
            Ok(_) => {
                self.proxy_mode_selection = ProxyMode::Custom;
                self.notify_controller(AppCommand::ConfigChanged);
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
        match self.service.apply_autostart(enabled) {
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
        let (thumbs_rep, orig_rep) = self.service.clear_cache();
        self.thumb_paths.clear();
        self.thumb_failed.clear();
        self.l1_cache.update(cx, |c, cx| {
            let _ = c.clear_all(None, cx);
        });
        self.cache_stats = self.service.cache_stats();
        let freed = thumbs_rep.freed_bytes + orig_rep.freed_bytes;
        self.banner = Some(BannerMessage {
            kind: BannerKind::Info,
            text: format!("已清理缓存，释放 {}", CacheStats::format_mb(freed)),
            show_network_actions: false,
        });
        cx.notify();
    }

    pub(crate) fn open_logs_dir(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.service.open_logs_dir() {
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

    fn render_sidebar(
        &self,
        backdrop: WindowBackdropMode,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let sidebar_bg = sidebar_bg_with_backdrop(tokens.sidebar, backdrop);
        let border = tokens.border;
        let mut online = div().flex().flex_col().gap(px(2.0));
        for tab in [
            NavTab::Bing,
            NavTab::Wallhaven,
            NavTab::Pexels,
            NavTab::Unsplash,
        ] {
            online = online.child(self.render_nav_item(tab, tokens, cx));
        }

        let mut personal = div().flex().flex_col().gap(px(2.0));
        for tab in [NavTab::Local, NavTab::Favorites, NavTab::History] {
            personal = personal.child(self.render_nav_item(tab, tokens, cx));
        }

        div()
            .w(px(164.0))
            .h_full()
            .bg(sidebar_bg)
            .border_r_1()
            .border_color(border)
            .px_2()
            .py_2()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(online)
            .child(div().mx(px(6.0)).h(px(1.0)).bg(border))
            .child(personal)
            .child(div().flex_1())
            .child(self.render_nav_item(NavTab::Settings, tokens, cx))
    }

    fn render_nav_item(
        &self,
        tab: NavTab,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.active_tab == tab;
        let icon_color = if active { tokens.accent } else { tokens.muted };
        let tab_for_click = tab;

        div()
            .id(tab.id_str())
            .role(Role::Button)
            .test_support()
            .aria_label(tab.label())
            .w_full()
            .h(px(32.0))
            .px(px(8.0))
            .rounded(px(6.0))
            .bg(if active {
                tokens.hover
            } else {
                gpui_kit::rgba(0x00000000).into()
            })
            .hover(|style| style.bg(tokens.hover))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(div().w(px(3.0)).h(px(14.0)).rounded(px(2.0)).bg(if active {
                tokens.accent
            } else {
                gpui_kit::rgba(0x00000000).into()
            }))
            .child(
                div()
                    .w(px(16.0))
                    .h(px(16.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::default()
                            .path(tab.icon_path())
                            .small()
                            .text_color(icon_color),
                    ),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(tokens.text)
                    .child(tab.label()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.switch_tab(tab_for_click, cx);
            }))
    }

    fn render_toolbar(&self, tokens: FluentTokens, cx: &mut Context<Self>) -> impl IntoElement {
        let show_sorting = self.active_tab == NavTab::Wallhaven;
        let show_search = self.active_tab.supports_search();
        let show_screen_filter = self.active_tab.is_feed() && self.active_tab != NavTab::Bing;
        let mut left = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .flex_1();

        if show_sorting {
            let mut segments = div()
                .h(px(28.0))
                .p(px(2.0))
                .rounded(px(6.0))
                .bg(tokens.hover)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(1.0));
            for s in WallhavenSorting::ALL {
                let sorting = *s;
                let active = self.wallhaven_sorting == sorting;
                let label = match sorting {
                    WallhavenSorting::Toplist => "榜单",
                    WallhavenSorting::Hot => "热门",
                    WallhavenSorting::DateAdded => "最新",
                    WallhavenSorting::Random => "随机",
                };
                segments = segments.child(
                    div()
                        .id(SharedString::from(format!("toolbar-sort-{sorting:?}")))
                        .role(Role::Button)
                        .test_support()
                        .aria_label(label)
                        .h(px(24.0))
                        .px(px(8.0))
                        .rounded(px(5.0))
                        .bg(if active {
                            tokens.surface
                        } else {
                            gpui_kit::rgba(0x00000000).into()
                        })
                        .border_1()
                        .border_color(if active {
                            tokens.border
                        } else {
                            gpui_kit::rgba(0x00000000).into()
                        })
                        .text_size(px(12.0))
                        .text_color(if active { tokens.text } else { tokens.muted })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.wallhaven_sorting = sorting;
                            this.load_tab(NavTab::Wallhaven, 1, false, cx);
                        })),
                );
            }
            left = left.child(segments);
        }

        if show_search {
            let has_search = !self.search_input.read(cx).value().is_empty();
            let mut search = div()
                .h(px(28.0))
                .min_w(px(160.0))
                .max_w(px(260.0))
                .flex_1()
                .px(px(8.0))
                .rounded(px(6.0))
                .bg(tokens.surface)
                .border_1()
                .border_color(tokens.border)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(Icon::new(IconName::Search).small().text_color(tokens.muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&self.search_input).xsmall()),
                );
            if has_search {
                search = search.child(
                    div()
                        .id("toolbar-search-clear")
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
                            this.search_input.update(cx, |input, cx| {
                                input.set_value("", window, cx);
                            });
                            this.reload_active_tab(cx);
                        }))
                        .child(Icon::new(IconName::Close).xsmall().text_color(tokens.muted)),
                );
            }
            left = left.child(search);
        }

        let mut right = div().flex().flex_row().items_center().gap(px(4.0));
        if show_screen_filter {
            let monitors = self.monitors_snapshot();
            let primary = monitors
                .iter()
                .find(|monitor| monitor.is_primary)
                .or(monitors.first());
            let aspect = primary
                .map(|monitor| monitor.aspect_label())
                .unwrap_or("16:9");
            let filter_label = aspect;
            let active = self.filter_by_screen;
            right = right.child(
                div()
                    .id("toolbar-filter-screen")
                    .role(Role::Button)
                    .test_support()
                    .aria_label(if active {
                        "按当前屏幕比例筛选，已启用"
                    } else {
                        "按当前屏幕比例筛选，已关闭"
                    })
                    .h(px(28.0))
                    .px(px(8.0))
                    .rounded(px(6.0))
                    .bg(if active {
                        tokens.hover
                    } else {
                        gpui_kit::rgba(0x00000000).into()
                    })
                    .border_1()
                    .border_color(if active { tokens.accent } else { tokens.border })
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .text_size(px(12.0))
                    .text_color(if active { tokens.accent } else { tokens.muted })
                    .tooltip(ui_tooltip("按当前屏幕分辨率与比例筛选"))
                    .child(Icon::default().path("icons/monitor.svg").xsmall())
                    .child(filter_label)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.filter_by_screen = !this.filter_by_screen;
                        this.reload_active_tab(cx);
                    })),
            );
        }

        if self.active_tab.is_feed() {
            right = right.child(
                div()
                    .id("toolbar-refresh")
                    .role(Role::Button)
                    .test_support()
                    .aria_label("刷新")
                    .size(px(28.0))
                    .rounded(px(6.0))
                    .hover(|style| style.bg(tokens.hover))
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip(ui_tooltip("刷新"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reload_active_tab(cx);
                    }))
                    .child(
                        Icon::new(IconName::RefreshCw)
                            .small()
                            .text_color(tokens.muted),
                    ),
            );
        }

        div()
            .w_full()
            .h(px(42.0))
            .px_3()
            .border_b_1()
            .border_color(tokens.border)
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .child(left)
            .child(right)
            .child(
                div()
                    .id("active-tab-title")
                    .role(Role::Heading)
                    .test_support()
                    .aria_label(self.active_tab.label())
                    .absolute()
                    .size(px(1.0))
                    .opacity(0.0),
            )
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
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_settings_category(SettingsCategory::Network, window, cx);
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
                    .child(
                        div()
                            .text_sm()
                            .text_color(fg)
                            .truncate()
                            .child(banner.text.clone()),
                    ),
            )
            .child(actions)
    }

    fn render_status_bar(&self, tokens: FluentTokens, cx: &mut Context<Self>) -> impl IntoElement {
        let cfg = self.config_snapshot();
        let monitors = self.monitors_snapshot();
        let primary = monitors
            .iter()
            .find(|monitor| monitor.is_primary)
            .or(monitors.first());
        let monitor_label = primary.map_or_else(
            || "未检测到显示器".to_string(),
            |monitor| {
                if monitors.len() > 1 {
                    format!(
                        "{} 屏 · {}×{}",
                        monitors.len(),
                        monitor.width,
                        monitor.height
                    )
                } else {
                    format!("{}×{}", monitor.width, monitor.height)
                }
            },
        );
        let snapshot = self.service.snapshot();
        let (source_label, source_link) = {
            if let Some(curr) = &snapshot.state.current {
                let label = match curr.entry.provider_id.as_str() {
                    "bing" => "Bing 每日",
                    "wallhaven" => "Wallhaven",
                    "pexels" => "Pexels",
                    "unsplash" => "Unsplash",
                    "local" => "本地图库",
                    _ => "当前壁纸",
                };
                let link = (!curr.entry.page_url.is_empty())
                    .then(|| curr.entry.page_url.clone())
                    .or_else(|| curr.entry.author_url.clone());
                (label.to_string(), link)
            } else {
                ("尚未应用壁纸".to_string(), None)
            }
        };
        let paused = snapshot.scheduler.paused;

        let mut left = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .flex_1()
            .min_w_0()
            .child(
                Icon::default()
                    .path("icons/monitor.svg")
                    .xsmall()
                    .text_color(tokens.muted),
            )
            .child(div().text_color(tokens.muted).child(monitor_label))
            .child(div().text_color(tokens.muted).child("·"))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(tokens.text)
                    .child(source_label),
            );
        if let Some(url) = source_link {
            left = left.child(
                div()
                    .id("status-attribution-link")
                    .role(Role::Button)
                    .test_support()
                    .aria_label("查看出处")
                    .size(px(22.0))
                    .rounded(px(4.0))
                    .hover(|style| style.bg(tokens.hover))
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip(ui_tooltip("查看出处"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_attribution_url(&url, cx);
                    }))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(tokens.muted)
                            .child("↗"),
                    ),
            );
        }

        let rotation_label = if !cfg.rotation_enabled {
            "轮换: 关".to_string()
        } else if paused {
            "轮换: 暂停".to_string()
        } else {
            let interval = match cfg.rotation_interval {
                RotationInterval::Min15 => "15m",
                RotationInterval::Min30 => "30m",
                RotationInterval::Hour1 => "1h",
                RotationInterval::Hour4 => "4h",
                RotationInterval::Daily => "24h",
            };
            format!("轮换: {interval}")
        };

        div()
            .w_full()
            .h(px(32.0))
            .px_3()
            .border_t_1()
            .border_color(tokens.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_3()
            .text_size(px(12.0))
            .text_color(tokens.muted)
            .child(left)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        div()
                            .id("status-rotation-toggle")
                            .role(Role::Button)
                            .test_support()
                            .aria_label(if paused {
                                "恢复自动轮换"
                            } else if cfg.rotation_enabled {
                                "关闭自动轮换"
                            } else {
                                "开启自动轮换"
                            })
                            .h(px(24.0))
                            .px(px(8.0))
                            .rounded(px(6.0))
                            .hover(|style| style.bg(tokens.hover))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(5.0))
                            .tooltip(ui_tooltip("切换自动轮换"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let cfg = this.config_snapshot();
                                let paused = this.service.snapshot().scheduler.paused;
                                if paused {
                                    this.notify_controller(AppCommand::TogglePause);
                                    if !cfg.rotation_enabled {
                                        this.set_rotation_enabled(true, cx);
                                    }
                                } else {
                                    this.set_rotation_enabled(!cfg.rotation_enabled, cx);
                                }
                            }))
                            .child(
                                Icon::default()
                                    .path("icons/clock.svg")
                                    .xsmall()
                                    .text_color(tokens.muted),
                            )
                            .child(rotation_label),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).bg(tokens.border))
                    .child(
                        div()
                            .id("toolbar-prev")
                            .role(Role::Button)
                            .test_support()
                            .aria_label("上一张壁纸")
                            .size(px(24.0))
                            .rounded(px(5.0))
                            .hover(|style| style.bg(tokens.hover))
                            .flex()
                            .items_center()
                            .justify_center()
                            .tooltip(ui_tooltip("上一张"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.notify_controller(AppCommand::PrevWallpaper);
                                cx.notify();
                            }))
                            .child(
                                Icon::new(IconName::ChevronLeft)
                                    .xsmall()
                                    .text_color(tokens.muted),
                            ),
                    )
                    .child(
                        div()
                            .id("toolbar-next")
                            .role(Role::Button)
                            .test_support()
                            .aria_label("下一张壁纸")
                            .size(px(24.0))
                            .rounded(px(5.0))
                            .hover(|style| style.bg(tokens.hover))
                            .flex()
                            .items_center()
                            .justify_center()
                            .tooltip(ui_tooltip("下一张"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.notify_controller(AppCommand::NextWallpaper);
                                cx.notify();
                            }))
                            .child(
                                Icon::new(IconName::ChevronRight)
                                    .xsmall()
                                    .text_color(tokens.muted),
                            ),
                    ),
            )
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let config = self.config_snapshot();
        let backdrop = config.backdrop_mode;
        let tokens = fluent_tokens(config.theme_mode);
        let bg = root_bg_with_backdrop(tokens.canvas, backdrop);
        let fg = tokens.text;
        let banner = self.banner.clone();
        let preview = self.preview.clone();
        let preview_pos = preview.as_ref().and_then(|_| self.preview_position());
        let picker_item = self.monitor_picker_item.clone();
        let monitors = self.monitors_snapshot();

        let body = if self.active_tab == NavTab::Settings {
            render_settings(self, tokens, cx)
        } else {
            render_gallery(self, window, tokens, cx)
        };

        let mut main_col = div().flex_1().h_full().min_w_0().flex().flex_col();

        if self.active_tab.is_feed() {
            main_col = main_col.child(self.render_toolbar(tokens, cx));
        } else {
            main_col = main_col.child(
                div()
                    .id("active-tab-title")
                    .role(Role::Heading)
                    .test_support()
                    .aria_label(self.active_tab.label())
                    .absolute()
                    .size(px(1.0))
                    .opacity(0.0),
            );
        }

        if let Some(b) = banner {
            main_col = main_col.child(div().mx_3().mt_2().child(self.render_banner(&b, cx)));
        }

        let body = if self.active_tab == NavTab::Settings {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .w_full()
                .min_h_0()
                .child(body)
                .into_any_element()
        } else {
            body
        };
        main_col = main_col
            .child(body)
            .child(self.render_status_bar(tokens, cx));

        let mut root = div()
            .relative()
            .size_full()
            .bg(bg)
            .text_color(fg)
            .flex()
            .flex_row()
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(self.render_sidebar(backdrop, tokens, cx))
            .child(main_col);

        if let Some(preview_state) = preview {
            root = root.child(render_preview_overlay(self, &preview_state, preview_pos, cx));
        }

        if let Some(item) = picker_item {
            root = root.child(render_monitor_picker(&item, &monitors, cx));
        }

        root
    }
}
