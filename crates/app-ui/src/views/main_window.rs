use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use app_core::{
    ApplicationService, BING_ARCHIVE_MIN_YM, CacheStats, FeedQuery, GalleryStateFlags,
    WallpaperItem, clamp_year_month, extract_ohr_id, matches_all_terms, shift_year_month,
};
use app_domain::{
    AppConfig, AppPaths, AspectFilter, CollectionSortMode, ColorSwatch, FeedSource,
    KonachanSorting, LocalSortMode, MAX_ORIGINAL_CACHE_MB, MAX_THUMB_CACHE_MB,
    MIN_ORIGINAL_CACHE_MB, MIN_THUMB_CACHE_MB, MonitorInfo, OrientationFilter, ResolutionTier,
    RotationInterval, UnsplashOrder, WallhavenTopRange, WallpaperFitMode, WallpaperTarget,
    WindowBackdropMode, current_year_month,
};
use app_domain::{ProxyMode, RotationSource, ThemeMode, WallhavenSorting, now_epoch_secs};
use gpui_kit::base::VirtualListScrollHandle;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::{
    AnyView, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, ObjectFit, ParentElement as _, Render,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    Subscription, TestSupportExt as _, Window, WindowControlArea, div, img, px, rgba,
};
use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};

use crate::app_shell::AppCommand;
use crate::download::save_download_copy;
use crate::event_queue::WakeSender;
use crate::image_cache::{DEFAULT_L1_LIMIT_BYTES, L1ImageCache};
use crate::theme::{
    FluentTokens, apply_theme, apply_window_backdrop, fluent_tokens, panel_bg_with_backdrop,
    resolve_is_dark, root_bg_with_backdrop, sidebar_bg_with_backdrop,
};
use crate::views::filters::{
    CollectionSourceFilter, FilterChipKind, TabFilterState, render_active_filter_chips,
    render_filter_popover, render_search_suggestions,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArchivePickerKind {
    Year,
    Month,
}

struct VisibleItemsCache {
    tab: NavTab,
    pages_rev: u64,
    flags_rev: u64,
    filter_rev: u64,
    query: String,
    items: Rc<Vec<WallpaperItem>>,
}

#[derive(Debug, Default)]
pub(crate) struct TabPaginationState {
    pub(crate) loading_initial: bool,
    pub(crate) loading_more: bool,
    pub(crate) load_more_error: Option<String>,
    /// Stops automatic retries after an append error, empty delta, or short-list backfill.
    pub(crate) auto_load_halted: bool,
    /// Allows one automatic backfill on short viewports (e.g. tall 4K screens).
    pub(crate) auto_fill_budget: u8,
    /// Oldest `(year, month)` loaded into Bing's continuous archive feed.
    pub(crate) bing_oldest_ym: Option<(i32, u32)>,
    /// Scroll offset at the previous auto-load trigger to avoid duplicate fires without scrolling.
    pub(crate) last_trigger_offset_y: Option<f32>,
    /// Coalesces `window.defer` triggers emitted during virtual list prepaint/measure.
    pub(crate) auto_load_queued: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavTab {
    Bing,
    Wallhaven,
    Pexels,
    Unsplash,
    Konachan,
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
        Self::Konachan,
        Self::Local,
        Self::Favorites,
        Self::History,
        Self::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Bing => "Bing",
            Self::Wallhaven => "Wallhaven",
            Self::Pexels => "Pexels",
            Self::Unsplash => "Unsplash",
            Self::Konachan => "Konachan",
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
            Self::Konachan => "tab-konachan",
            Self::Local => "tab-local",
            Self::Favorites => "tab-favorites",
            Self::History => "tab-history",
            Self::Settings => "tab-settings",
        }
    }

    fn icon_path(self) -> &'static str {
        match self {
            Self::Bing => "icons/sparkles.svg",
            Self::Wallhaven => "icons/images.svg",
            Self::Pexels => "icons/camera.svg",
            Self::Unsplash => "icons/compass.svg",
            Self::Konachan => "icons/star.svg",
            Self::Local => "icons/folder.svg",
            Self::Favorites => "icons/heart.svg",
            Self::History => "icons/clock.svg",
            Self::Settings => "icons/settings.svg",
        }
    }

    pub fn is_feed(self) -> bool {
        matches!(
            self,
            Self::Bing
                | Self::Wallhaven
                | Self::Pexels
                | Self::Unsplash
                | Self::Konachan
                | Self::Local
        )
    }

    pub(crate) fn is_online_tag_feed(self) -> bool {
        matches!(
            self,
            Self::Wallhaven | Self::Pexels | Self::Unsplash | Self::Konachan
        )
    }

    fn supports_search(self) -> bool {
        self != Self::Settings
    }

    fn supports_filter(self) -> bool {
        self != Self::Settings
    }

    fn search_placeholder(self) -> &'static str {
        match self {
            Self::Bing => "搜索 Bing 当月（支持空格多词）...",
            Self::Wallhaven => "搜索 Wallhaven（回车搜索）...",
            Self::Pexels => "搜索 Pexels（回车搜索）...",
            Self::Unsplash => "搜索 Unsplash（回车搜索）...",
            Self::Konachan => "输入英文标签（如 scenery、sky）...",
            Self::Local => "筛选本地图库文件名...",
            Self::Favorites => "筛选收藏标题、作者或图源...",
            Self::History => "筛选历史标题、作者或图源...",
            Self::Settings => "搜索壁纸...",
        }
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
    pub(crate) filter_focus: FocusHandle,
    scroll_handles: HashMap<NavTab, VirtualListScrollHandle>,

    pub(crate) active_tab: NavTab,
    pub(crate) settings_category: SettingsCategory,
    pub(crate) sidebar_collapsed: bool,
    pub(crate) proxy_mode_selection: ProxyMode,
    pub(crate) folder_picker_open: bool,
    pub(crate) tab_filters: TabFilterState,
    pub(crate) filter_popover_open: bool,
    pub(crate) search_suggest_open: bool,
    search_terms: HashMap<NavTab, String>,
    pending_search_sync: Option<String>,
    local_filter_seq: u64,
    pub(crate) wallhaven_sorting: WallhavenSorting,
    pub(crate) konachan_sorting: KonachanSorting,
    pub(crate) archive_year: i32,
    pub(crate) archive_month: u32,
    pub(crate) archive_picker: Option<ArchivePickerKind>,
    pub(crate) pages: HashMap<NavTab, (Vec<WallpaperItem>, u32, bool)>,
    pub(crate) pagination: HashMap<NavTab, TabPaginationState>,
    tab_load_seq: HashMap<NavTab, u64>,
    pages_rev: u64,
    filter_rev: u64,
    cached_flags: GalleryStateFlags,
    cached_visible: Option<VisibleItemsCache>,
    pub(crate) thumb_paths: HashMap<String, PathBuf>,
    pub(crate) thumb_in_flight: HashSet<String>,
    pub(crate) thumb_failed: HashSet<String>,
    pub(crate) downloads_in_flight: HashSet<String>,
    pub(crate) lock_screen_applying: bool,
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
            state.set_placeholder(NavTab::Bing.search_placeholder(), window, cx);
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
            cx.subscribe(&search_input, |this, _, event: &InputEvent, cx| match event {
                InputEvent::Focus => {
                    if this.active_tab.supports_search() {
                        let has_recent = !this.service.snapshot().state.recent_searches.is_empty();
                        let is_online = this.active_tab.is_online_tag_feed();
                        if has_recent || is_online {
                            this.filter_popover_open = false;
                            this.archive_picker = None;
                            this.search_suggest_open = true;
                            cx.notify();
                        }
                    }
                }
                InputEvent::PressEnter { .. } => {
                    let kw = this.search_input.read(cx).value().trim().to_string();
                    this.search_terms.insert(this.active_tab, kw.clone());
                    this.search_suggest_open = false;
                    if this.active_tab.is_feed()
                        && !kw.is_empty()
                        && let Err(error) = this.service.push_recent_search(&kw)
                    {
                        tracing::warn!(%error, "failed to persist recent search");
                    }
                    this.reload_active_tab(cx);
                }
                InputEvent::Change => {
                    let val = this.search_input.read(cx).value().to_string();
                    let prev = this
                        .search_terms
                        .get(&this.active_tab)
                        .map(String::as_str)
                        .unwrap_or("");
                    if val == prev {
                        return;
                    }
                    let term_changed = val.trim() != prev.trim();
                    this.search_terms.insert(this.active_tab, val);
                    if matches!(this.active_tab, NavTab::Bing | NavTab::Local) {
                        if term_changed {
                            this.schedule_local_feed_filter(cx);
                        }
                    } else {
                        cx.notify();
                    }
                }
                _ => {}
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
        let filter_focus = cx.focus_handle();

        let cached_flags = service.gallery_state_flags_if_changed(0).unwrap_or_default();
        let (archive_year, archive_month) = current_year_month();
        let mut view = Self {
            service,
            command_tx,
            l1_cache,
            preview_cache,
            preview_focus,
            filter_focus,
            scroll_handles: HashMap::new(),
            active_tab: NavTab::Bing,
            settings_category: SettingsCategory::Appearance,
            sidebar_collapsed: false,
            proxy_mode_selection: cfg.proxy_mode,
            folder_picker_open: false,
            tab_filters: TabFilterState::default(),
            filter_popover_open: false,
            search_suggest_open: false,
            search_terms: HashMap::new(),
            pending_search_sync: None,
            local_filter_seq: 0,
            wallhaven_sorting: cfg.wallhaven_sorting,
            konachan_sorting: cfg.konachan_sorting,
            archive_year,
            archive_month,
            archive_picker: None,
            pages: HashMap::new(),
            pagination: HashMap::new(),
            tab_load_seq: HashMap::new(),
            pages_rev: 1,
            filter_rev: 1,
            cached_flags,
            cached_visible: None,
            thumb_paths: HashMap::new(),
            thumb_in_flight: HashSet::new(),
            thumb_failed: HashSet::new(),
            downloads_in_flight: HashSet::new(),
            lock_screen_applying: false,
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

    pub fn scroll_handle(&mut self, tab: NavTab) -> VirtualListScrollHandle {
        self.scroll_handles
            .entry(tab)
            .or_insert_with(VirtualListScrollHandle::new)
            .clone()
    }

    pub(crate) fn refresh_gallery_flags(&mut self) {
        if let Some(flags) = self
            .service
            .gallery_state_flags_if_changed(self.cached_flags.rev)
        {
            self.cached_flags = flags;
        }
    }

    pub(crate) fn is_favorite(&self, key: &str) -> bool {
        self.cached_flags.favorite_keys.contains(key)
    }

    pub(crate) fn is_current(&self, key: &str) -> bool {
        self.cached_flags.current_key.as_deref() == Some(key)
    }

    pub(crate) fn is_lock_screen(&self, key: &str) -> bool {
        self.cached_flags.lock_screen_key.as_deref() == Some(key)
    }

    pub(crate) fn thumb_path(&self, key: &str) -> Option<&PathBuf> {
        self.thumb_paths.get(key)
    }

    pub(crate) fn is_downloading(&self, key: &str) -> bool {
        self.downloads_in_flight.contains(key)
    }

    pub(crate) fn is_loading_initial(&self, tab: NavTab) -> bool {
        self.pagination
            .get(&tab)
            .is_some_and(|p| p.loading_initial)
    }

    pub(crate) fn is_loading_more(&self, tab: NavTab) -> bool {
        self.pagination.get(&tab).is_some_and(|p| p.loading_more)
    }

    pub(crate) fn load_more_error(&self, tab: NavTab) -> Option<&str> {
        self.pagination
            .get(&tab)
            .and_then(|p| p.load_more_error.as_deref())
    }

    pub(crate) fn bing_next_archive_ym(&self) -> Option<(i32, u32)> {
        if !self.search_terms.get(&NavTab::Bing).is_none_or(|s| s.trim().is_empty()) {
            return None;
        }
        let cur = self
            .pagination
            .get(&NavTab::Bing)
            .and_then(|p| p.bing_oldest_ym)
            .unwrap_or((self.archive_year, self.archive_month));
        if cur <= BING_ARCHIVE_MIN_YM {
            return None;
        }
        let prev = shift_year_month(cur.0, cur.1, -1, current_year_month());
        (prev != cur).then_some(prev)
    }

    pub(crate) fn has_more_for(&self, tab: NavTab) -> bool {
        if tab == NavTab::Bing {
            return self.bing_next_archive_ym().is_some();
        }
        self.pages.get(&tab).is_some_and(|(_, _, more)| *more)
    }

    pub(crate) fn active_search_term(&self) -> &str {
        self.search_terms
            .get(&self.active_tab)
            .map(String::as_str)
            .unwrap_or("")
    }

    pub(crate) fn visible_items_rc(&mut self) -> Rc<Vec<WallpaperItem>> {
        self.refresh_gallery_flags();
        let tab = self.active_tab;
        let query = self
            .search_terms
            .get(&tab)
            .map(String::as_str)
            .unwrap_or("");
        if let Some(cache) = &self.cached_visible
            && cache.tab == tab
            && cache.pages_rev == self.pages_rev
            && cache.flags_rev == self.cached_flags.rev
            && cache.filter_rev == self.filter_rev
            && cache.query.as_str() == query
        {
            return Rc::clone(&cache.items);
        }
        let built = Rc::new(self.compute_visible_items(tab, query));
        self.cached_visible = Some(VisibleItemsCache {
            tab,
            pages_rev: self.pages_rev,
            flags_rev: self.cached_flags.rev,
            filter_rev: self.filter_rev,
            query: query.to_string(),
            items: Rc::clone(&built),
        });
        built
    }

    fn compute_visible_items(&self, tab: NavTab, query: &str) -> Vec<WallpaperItem> {
        match tab {
            NavTab::Favorites | NavTab::History => {
                let state = self.service.snapshot().state;
                let (source_filter, res_tier, sort_mode) = if tab == NavTab::Favorites {
                    (
                        self.tab_filters.fav_source,
                        self.tab_filters.fav_resolution,
                        self.tab_filters.fav_sort,
                    )
                } else {
                    (
                        self.tab_filters.hist_source,
                        self.tab_filters.hist_resolution,
                        self.tab_filters.hist_sort,
                    )
                };
                let (min_w, min_h) = res_tier.min_dims(None);
                let mut items: Vec<WallpaperItem> = if tab == NavTab::Favorites {
                    state
                        .favorites
                        .iter()
                        .map(WallpaperItem::from_entry)
                        .collect()
                } else {
                    state
                        .history
                        .iter()
                        .map(|r| WallpaperItem::from_entry(&r.entry))
                        .collect()
                };
                items.retain(|item| {
                    if !source_filter.matches(&item.provider_id) {
                        return false;
                    }
                    if !OrientationFilter::Any.matches_min_dims(
                        item.width,
                        item.height,
                        min_w,
                        min_h,
                    ) {
                        return false;
                    }
                    if !query.trim().is_empty() {
                        let hay = format!(
                            "{} {} {}",
                            item.title,
                            item.author_name.as_deref().unwrap_or(""),
                            item.provider_id
                        );
                        if !matches_all_terms(&hay, query) {
                            return false;
                        }
                    }
                    true
                });
                if sort_mode == CollectionSortMode::Resolution {
                    items.sort_by(|a, b| {
                        let area_a = u64::from(a.width) * u64::from(a.height);
                        let area_b = u64::from(b.width) * u64::from(b.height);
                        area_b.cmp(&area_a)
                    });
                }
                items
            }
            NavTab::Settings => Vec::new(),
            feed_tab => self
                .pages
                .get(&feed_tab)
                .map(|(items, _, _)| {
                    items
                        .iter()
                        .filter(|i| !self.cached_flags.blacklist_keys.contains(&i.key))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    fn invalidate_tab_pages(&mut self, tab: NavTab) {
        self.pages.remove(&tab);
        self.pagination.remove(&tab);
        self.pages_rev = self.pages_rev.wrapping_add(1);
    }

    pub fn switch_tab(&mut self, tab: NavTab, cx: &mut Context<Self>) {
        let prev = self.active_tab;
        if prev != NavTab::Settings {
            let cur = self.search_input.read(cx).value().to_string();
            self.search_terms.insert(prev, cur);
        }
        self.active_tab = tab;
        self.monitor_picker_item = None;
        self.archive_picker = None;
        self.filter_popover_open = false;
        self.search_suggest_open = false;
        self.close_preview(None, cx);
        let next_term = self.search_terms.get(&tab).cloned().unwrap_or_default();
        self.pending_search_sync = Some(next_term);
        if tab == NavTab::Settings {
            self.cache_stats = self.service.cache_stats();
        } else if tab.is_feed() && !self.pages.contains_key(&tab) {
            self.load_tab(tab, 1, false, cx);
            return;
        }
        cx.notify();
    }

    pub(crate) fn switch_tab_with_window(
        &mut self,
        tab: NavTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prev = self.active_tab;
        if prev != NavTab::Settings {
            let cur = self.search_input.read(cx).value().to_string();
            self.search_terms.insert(prev, cur);
        }
        self.active_tab = tab;
        self.monitor_picker_item = None;
        self.archive_picker = None;
        self.filter_popover_open = false;
        self.search_suggest_open = false;
        self.pending_search_sync = None;
        self.close_preview(Some(window), cx);
        let next_term = self.search_terms.get(&tab).cloned().unwrap_or_default();
        self.search_input.update(cx, |input, cx| {
            input.set_placeholder(tab.search_placeholder(), window, cx);
            if input.value().as_ref() != next_term.as_str() {
                input.set_value(next_term, window, cx);
            }
        });
        if tab == NavTab::Settings {
            self.cache_stats = self.service.cache_stats();
        } else if tab.is_feed() && !self.pages.contains_key(&tab) {
            self.load_tab(tab, 1, false, cx);
            return;
        }
        cx.notify();
    }

    fn schedule_local_feed_filter(&mut self, cx: &mut Context<Self>) {
        self.local_filter_seq = self.local_filter_seq.wrapping_add(1);
        let seq = self.local_filter_seq;
        let tab = self.active_tab;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.local_filter_seq == seq && view.active_tab == tab {
                    view.load_tab(tab, 1, false, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn apply_search_suggestion(
        &mut self,
        term: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let trimmed = term.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        self.search_suggest_open = false;
        self.search_terms.insert(self.active_tab, trimmed.clone());
        self.search_input.update(cx, |input, cx| {
            input.set_value(trimmed.clone(), window, cx);
        });
        if self.active_tab.is_feed()
            && let Err(error) = self.service.push_recent_search(&trimmed)
        {
            tracing::warn!(%error, "failed to persist recent search");
        }
        self.reload_active_tab(cx);
    }

    pub(crate) fn remove_recent_search(&mut self, term: &str, cx: &mut Context<Self>) {
        if let Err(error) = self.service.remove_recent_search(term) {
            tracing::warn!(%error, "failed to remove recent search");
        }
        let is_online = self.active_tab.is_online_tag_feed();
        if !is_online && self.service.snapshot().state.recent_searches.is_empty() {
            self.search_suggest_open = false;
        }
        cx.notify();
    }

    pub(crate) fn clear_recent_searches(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = self.service.clear_recent_searches() {
            tracing::warn!(%error, "failed to clear recent searches");
        }
        if !self.active_tab.is_online_tag_feed() {
            self.search_suggest_open = false;
        }
        cx.notify();
    }

    pub(crate) fn clear_search_and_filters(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = self.active_tab;
        self.search_terms.remove(&tab);
        self.tab_filters.reset_tab(tab);
        self.filter_rev = self.filter_rev.wrapping_add(1);
        self.search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        self.reload_active_tab(cx);
    }

    pub(crate) fn set_resolution_filter(
        &mut self,
        tab: NavTab,
        tier: ResolutionTier,
        cx: &mut Context<Self>,
    ) {
        match tab {
            NavTab::Wallhaven => self.tab_filters.wh_resolution = tier,
            NavTab::Pexels => self.tab_filters.px_resolution = tier,
            NavTab::Unsplash => self.tab_filters.us_resolution = tier,
            NavTab::Konachan => self.tab_filters.kc_resolution = tier,
            NavTab::Local => self.tab_filters.local_resolution = tier,
            NavTab::Favorites => self.tab_filters.fav_resolution = tier,
            NavTab::History => self.tab_filters.hist_resolution = tier,
            _ => return,
        }
        self.filter_rev = self.filter_rev.wrapping_add(1);
        self.reload_active_tab(cx);
    }

    pub(crate) fn set_wh_aspect_filter(&mut self, aspect: AspectFilter, cx: &mut Context<Self>) {
        self.tab_filters.wh_aspect = aspect;
        self.reload_active_tab(cx);
    }

    pub(crate) fn toggle_wh_category_bit(&mut self, bit: usize, cx: &mut Context<Self>) {
        if bit >= 3 {
            return;
        }
        let mut bytes = self.tab_filters.wh_categories.clone().into_bytes();
        if bytes.len() != 3 {
            bytes = b"111".to_vec();
        }
        bytes[bit] = if bytes[bit] == b'1' { b'0' } else { b'1' };
        if bytes == b"000" {
            self.banner = Some(BannerMessage {
                kind: BannerKind::Warning,
                text: "Wallhaven 分类至少需要保留 1 项".to_string(),
                show_network_actions: false,
            });
            cx.notify();
            return;
        }
        self.tab_filters.wh_categories = String::from_utf8(bytes).unwrap_or_else(|_| "111".into());
        self.reload_active_tab(cx);
    }

    pub(crate) fn set_wh_top_range(&mut self, range: WallhavenTopRange, cx: &mut Context<Self>) {
        self.tab_filters.wh_top_range = range;
        self.reload_active_tab(cx);
    }

    pub(crate) fn toggle_color_filter(
        &mut self,
        tab: NavTab,
        swatch: ColorSwatch,
        cx: &mut Context<Self>,
    ) {
        let next = if self.tab_filters.active_color(tab) == Some(swatch) {
            None
        } else {
            Some(swatch)
        };
        self.tab_filters.set_color(tab, next);
        self.reload_active_tab(cx);
    }

    pub(crate) fn set_orientation_filter(
        &mut self,
        tab: NavTab,
        orientation: OrientationFilter,
        cx: &mut Context<Self>,
    ) {
        match tab {
            NavTab::Pexels => self.tab_filters.px_orientation = orientation,
            NavTab::Unsplash => self.tab_filters.us_orientation = orientation,
            NavTab::Konachan => self.tab_filters.kc_orientation = orientation,
            NavTab::Local => self.tab_filters.local_orientation = orientation,
            _ => return,
        }
        self.reload_active_tab(cx);
    }

    pub(crate) fn set_unsplash_order(&mut self, order: UnsplashOrder, cx: &mut Context<Self>) {
        self.tab_filters.us_order = order;
        self.reload_active_tab(cx);
    }

    pub(crate) fn set_local_folder_filter(
        &mut self,
        folder: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.tab_filters.local_folder = folder;
        self.reload_active_tab(cx);
    }

    pub(crate) fn set_local_sort_mode(&mut self, mode: LocalSortMode, cx: &mut Context<Self>) {
        self.tab_filters.local_sort = mode;
        self.reload_active_tab(cx);
    }

    pub(crate) fn set_collection_source_filter(
        &mut self,
        tab: NavTab,
        source: CollectionSourceFilter,
        cx: &mut Context<Self>,
    ) {
        match tab {
            NavTab::Favorites => self.tab_filters.fav_source = source,
            NavTab::History => self.tab_filters.hist_source = source,
            _ => return,
        }
        self.filter_rev = self.filter_rev.wrapping_add(1);
        cx.notify();
    }

    pub(crate) fn set_collection_sort_mode(
        &mut self,
        tab: NavTab,
        sort: CollectionSortMode,
        cx: &mut Context<Self>,
    ) {
        match tab {
            NavTab::Favorites => self.tab_filters.fav_sort = sort,
            NavTab::History => self.tab_filters.hist_sort = sort,
            _ => return,
        }
        self.filter_rev = self.filter_rev.wrapping_add(1);
        cx.notify();
    }

    pub(crate) fn remove_filter_chip(
        &mut self,
        tab: NavTab,
        kind: FilterChipKind,
        cx: &mut Context<Self>,
    ) {
        self.tab_filters.remove_chip(tab, kind);
        self.filter_rev = self.filter_rev.wrapping_add(1);
        self.reload_active_tab(cx);
    }

    pub(crate) fn reset_tab_filters(&mut self, tab: NavTab, cx: &mut Context<Self>) {
        self.tab_filters.reset_tab(tab);
        self.filter_rev = self.filter_rev.wrapping_add(1);
        self.reload_active_tab(cx);
    }

    pub(crate) fn open_settings_category(
        &mut self,
        category: SettingsCategory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab != NavTab::Settings {
            let cur = self.search_input.read(cx).value().to_string();
            self.search_terms.insert(self.active_tab, cur);
        }
        self.active_tab = NavTab::Settings;
        self.settings_category = category;
        self.monitor_picker_item = None;
        self.archive_picker = None;
        self.filter_popover_open = false;
        self.search_suggest_open = false;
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
        self.load_next_page_for(self.active_tab, cx);
    }

    pub(crate) fn load_next_page_for(&mut self, tab: NavTab, cx: &mut Context<Self>) {
        let state = self.pagination.entry(tab).or_default();
        if state.loading_initial || state.loading_more {
            return;
        }
        if tab == NavTab::Bing {
            let Some(prev_ym) = self.bing_next_archive_ym() else {
                if let Some((_, _, has_more)) = self.pages.get_mut(&NavTab::Bing) {
                    *has_more = false;
                }
                return;
            };
            self.load_tab_with_ym(NavTab::Bing, 1, true, Some(prev_ym), cx);
            return;
        }
        if let Some((_, page, true)) = self.pages.get(&tab) {
            self.load_tab_with_ym(tab, *page + 1, true, None, cx);
        }
    }

    pub(crate) fn retry_load_more(&mut self, tab: NavTab, cx: &mut Context<Self>) {
        let state = self.pagination.entry(tab).or_default();
        state.load_more_error = None;
        state.auto_load_halted = false;
        state.last_trigger_offset_y = None;
        self.load_next_page_for(tab, cx);
    }

    pub(crate) fn queue_auto_load_more(
        &mut self,
        tab: NavTab,
        offset_y: f32,
        is_scrollable: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !tab.is_feed() || tab == NavTab::Local || !self.has_more_for(tab) {
            return;
        }
        let state = self.pagination.entry(tab).or_default();
        if state.loading_initial
            || state.loading_more
            || state.load_more_error.is_some()
            || state.auto_load_halted
            || state.auto_load_queued
        {
            return;
        }
        if is_scrollable {
            if offset_y >= -1.0 {
                return;
            }
            if state
                .last_trigger_offset_y
                .is_some_and(|prev| (offset_y - prev).abs() < 4.0)
            {
                return;
            }
            state.last_trigger_offset_y = Some(offset_y);
        } else if state.auto_fill_budget > 0 {
            state.auto_fill_budget -= 1;
        } else {
            return;
        }
        state.auto_load_queued = true;
        let queued_seq = self.tab_load_seq.get(&tab).copied().unwrap_or(0);
        let entity = cx.entity().clone();
        window.defer(cx, move |_, cx| {
            entity.update(cx, |view, cx| {
                let p = view.pagination.entry(tab).or_default();
                p.auto_load_queued = false;
                if view.active_tab == tab
                    && view.tab_load_seq.get(&tab).copied().unwrap_or(0) == queued_seq
                {
                    view.load_next_page_for(tab, cx);
                }
            });
        });
    }

    pub(crate) fn step_archive_month(&mut self, delta: i32, cx: &mut Context<Self>) {
        let max_ym = current_year_month();
        let (year, month) = shift_year_month(self.archive_year, self.archive_month, delta, max_ym);
        if (year, month) == (self.archive_year, self.archive_month) {
            return;
        }
        self.set_archive_year_month(year, month, cx);
    }

    pub(crate) fn set_archive_year_month(
        &mut self,
        year: i32,
        month: u32,
        cx: &mut Context<Self>,
    ) {
        let max_ym = current_year_month();
        let (clamped_y, clamped_m) = clamp_year_month(year, month, max_ym);
        self.archive_picker = None;
        if (clamped_y, clamped_m) == (self.archive_year, self.archive_month)
            && self.pages.contains_key(&NavTab::Bing)
        {
            cx.notify();
            return;
        }
        self.archive_year = clamped_y;
        self.archive_month = clamped_m;
        self.invalidate_tab_pages(NavTab::Bing);
        self.scroll_handle(NavTab::Bing)
            .scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
        self.load_tab(NavTab::Bing, 1, false, cx);
    }

    fn build_query(&self, tab: NavTab, page: u32, ym_override: Option<(i32, u32)>, _cx: &App) -> FeedQuery {
        let cfg = self.config_snapshot();
        let monitors = self.monitors_snapshot();
        let primary = monitors.iter().find(|m| m.is_primary).or(monitors.first());
        let f = &self.tab_filters;
        let mut query = FeedQuery {
            keyword: self.search_terms.get(&tab).cloned().unwrap_or_default(),
            page: page.max(1),
            sorting: self.wallhaven_sorting,
            konachan_sorting: self.konachan_sorting,
            purity: cfg.wallhaven_purity,
            ..FeedQuery::default()
        };
        match tab {
            NavTab::Bing => {
                let (y, m) = ym_override.unwrap_or((self.archive_year, self.archive_month));
                query.archive_year = Some(y);
                query.archive_month = Some(m);
            }
            NavTab::Wallhaven => {
                let (min_w, min_h) = f.wh_resolution.min_dims(primary);
                let ratio = f.wh_aspect.wallhaven_ratio(primary);
                let (req_w, req_h) = match ratio {
                    Some("9x16") => (min_w.min(min_h), min_w.max(min_h)),
                    Some(_) => (min_w.max(min_h), min_w.min(min_h)),
                    None => (min_w, min_h),
                };
                query.min_width = req_w;
                query.min_height = req_h;
                query.ratio = ratio.map(str::to_string);
                query.categories = f.wh_categories.clone();
                query.top_range = f.wh_top_range;
                query.color = f.wh_color;
            }
            NavTab::Pexels => {
                let (min_w, min_h) = f.px_resolution.min_dims(primary);
                query.min_width = min_w;
                query.min_height = min_h;
                query.orientation = f.px_orientation;
                query.color = f.px_color;
            }
            NavTab::Unsplash => {
                let (min_w, min_h) = f.us_resolution.min_dims(primary);
                query.min_width = min_w;
                query.min_height = min_h;
                query.orientation = f.us_orientation;
                query.color = f.us_color;
                query.unsplash_order = f.us_order;
            }
            NavTab::Konachan => {
                let (min_w, min_h) = f.kc_resolution.min_dims(primary);
                query.min_width = min_w;
                query.min_height = min_h;
                query.orientation = f.kc_orientation;
            }
            NavTab::Local => {
                let (min_w, min_h) = f.local_resolution.min_dims(primary);
                query.min_width = min_w;
                query.min_height = min_h;
                query.orientation = f.local_orientation;
                query.local_sort = f.local_sort;
                query.local_folder = f.local_folder.clone();
            }
            _ => {}
        }
        query.api_key = match tab {
            NavTab::Pexels => (!cfg.pexels_api_key.is_empty()).then_some(cfg.pexels_api_key),
            NavTab::Unsplash => {
                (!cfg.unsplash_access_key.is_empty()).then_some(cfg.unsplash_access_key)
            }
            NavTab::Wallhaven => {
                (!cfg.wallhaven_api_key.is_empty()).then_some(cfg.wallhaven_api_key)
            }
            _ => None,
        };
        query
    }

    pub fn load_tab(&mut self, tab: NavTab, page: u32, append: bool, cx: &mut Context<Self>) {
        self.load_tab_with_ym(tab, page, append, None, cx);
    }

    fn load_tab_with_ym(
        &mut self,
        tab: NavTab,
        page: u32,
        append: bool,
        ym_override: Option<(i32, u32)>,
        cx: &mut Context<Self>,
    ) {
        if !tab.is_feed() {
            return;
        }
        if tab == self.active_tab {
            self.local_filter_seq = self.local_filter_seq.wrapping_add(1);
        }
        let requested_ym = (tab == NavTab::Bing)
            .then(|| ym_override.unwrap_or((self.archive_year, self.archive_month)));
        let query = self.build_query(tab, page, ym_override, cx);
        let req_seq = self
            .tab_load_seq
            .entry(tab)
            .and_modify(|seq| *seq += 1)
            .or_insert(1);
        let req_seq = *req_seq;
        let service = self.service.clone();
        {
            let state = self.pagination.entry(tab).or_default();
            if append {
                state.loading_more = true;
                state.load_more_error = None;
                state.auto_load_queued = false;
            } else {
                state.loading_initial = true;
                state.loading_more = false;
                state.load_more_error = None;
                state.auto_load_halted = false;
                state.auto_fill_budget = 1;
                state.last_trigger_offset_y = None;
                state.auto_load_queued = false;
                if tab == NavTab::Bing {
                    state.bing_oldest_ym = requested_ym;
                }
            }
        }
        if !append {
            self.banner = None;
            self.scroll_handle(tab)
                .scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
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
                            NavTab::Konachan => FeedSource::Konachan,
                            NavTab::Local => FeedSource::Local,
                            _ => return Err(app_core::CoreError::EmptyFeed),
                        },
                        &query,
                    )
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                // Ignore stale responses after rapid search, sort, refresh, or month switching.
                if view.tab_load_seq.get(&tab).copied() != Some(req_seq) {
                    return;
                }
                let is_active = view.active_tab == tab;
                match result {
                    Ok(feed) => {
                        let mut added_count = feed.items.len();
                        if append
                            && let Some((existing, cur_page, has_more)) = view.pages.get_mut(&tab)
                        {
                            let mut seen: HashSet<String> = if tab == NavTab::Bing {
                                existing
                                    .iter()
                                    .map(|i| {
                                        extract_ohr_id(&i.full_url)
                                            .unwrap_or(&i.key)
                                            .to_string()
                                    })
                                    .collect()
                            } else {
                                existing.iter().map(|i| i.key.clone()).collect()
                            };
                            added_count = 0;
                            for item in feed.items {
                                let dedup = if tab == NavTab::Bing {
                                    extract_ohr_id(&item.full_url)
                                        .unwrap_or(&item.key)
                                        .to_string()
                                } else {
                                    item.key.clone()
                                };
                                if seen.insert(dedup) {
                                    existing.push(item);
                                    added_count += 1;
                                }
                            }
                            if tab != NavTab::Bing {
                                *cur_page = feed.page;
                            }
                            *has_more = feed.has_more;
                        } else {
                            view.pages
                                .insert(tab, (feed.items, feed.page, feed.has_more));
                        }
                        view.pages_rev = view.pages_rev.wrapping_add(1);
                        let state = view.pagination.entry(tab).or_default();
                        state.loading_initial = false;
                        state.loading_more = false;
                        state.load_more_error = None;
                        if tab == NavTab::Bing {
                            state.bing_oldest_ym = requested_ym;
                        }
                        if append {
                            if added_count == 0 {
                                state.auto_load_halted = true;
                            } else {
                                state.last_trigger_offset_y = None;
                            }
                        }
                    }
                    Err(err) => {
                        tracing::warn!(tab = ?tab, append, error = %err, "feed load failed");
                        let state = view.pagination.entry(tab).or_default();
                        state.loading_initial = false;
                        state.loading_more = false;
                        if append {
                            // Keep already loaded items intact and pause auto-retries until user retries.
                            state.load_more_error = Some(err.user_message());
                            state.auto_load_halted = true;
                        } else if is_active {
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

    pub fn apply_lock_screen_item(&mut self, item: WallpaperItem, cx: &mut Context<Self>) {
        if self.lock_screen_applying {
            return;
        }
        let snapshot = self.service.snapshot();
        let limit_bytes = snapshot.config.original_cache_limit_mb * 1024 * 1024;
        let protected = snapshot.state.protected_paths();
        let service = self.service.clone();
        self.lock_screen_applying = true;
        self.banner = Some(BannerMessage {
            kind: BannerKind::Info,
            text: format!("正在设置锁屏壁纸：{}...", item.title),
            show_network_actions: false,
        });
        cx.notify();

        cx.spawn(async move |this, cx| {
            let item_dl = item.clone();
            let res = cx
                .background_executor()
                .spawn(async move {
                    let path = service.ensure_original(&item_dl, limit_bytes, &protected)?;
                    let outcome = service.apply_lock_screen(&path)?;
                    // Persist before hopping back to the UI entity so closing the window
                    // to tray mid-flight never drops the applied lock screen record.
                    let mut entry = item_dl.to_entry();
                    entry.local_path = Some(path.clone());
                    if let Err(error) =
                        service.record_lock_screen_applied(entry, path, now_epoch_secs())
                    {
                        tracing::error!(%error, "failed to persist lock screen state");
                    }
                    service.on_wallpaper_applied(&item_dl);
                    Ok::<app_domain::LockScreenOutcome, app_core::CoreError>(outcome)
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                view.lock_screen_applying = false;
                match res {
                    Ok(outcome) => {
                        view.cache_stats = view.service.cache_stats();
                        let text = if outcome.disabled_spotlight {
                            format!("已设为锁屏壁纸：{}（已自动关闭 Windows 聚焦）", item.title)
                        } else {
                            format!("已设为锁屏壁纸：{}", item.title)
                        };
                        view.banner = Some(BannerMessage {
                            kind: BannerKind::Info,
                            text,
                            show_network_actions: false,
                        });
                    }
                    Err(err) => {
                        tracing::error!(error = %err, "failed to set lock screen wallpaper");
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

        self.archive_picker = None;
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
        self.archive_picker = None;
        self.preview_request_id = self.preview_request_id.wrapping_add(1);
        let had_preview = self.preview.take().is_some();
        if had_preview {
            self.preview_cache.update(cx, |cache, cx| {
                let _ = cache.clear_all(window, cx);
            });
            cx.notify();
        }
    }

    pub(crate) fn preview_position(&mut self) -> Option<(usize, usize)> {
        let key = self.preview.as_ref()?.item.key.clone();
        let items = self.visible_items_rc();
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
        let items = self.visible_items_rc();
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
            .visible_items_rc()
            .iter()
            .position(|item| item.key == key)
            .unwrap_or(0);
        self.blacklist_item(&key, cx);
        let remaining = self.visible_items_rc();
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
            "escape" if self.filter_popover_open => {
                self.filter_popover_open = false;
                cx.stop_propagation();
                cx.notify();
            }
            "escape" if self.search_suggest_open => {
                self.search_suggest_open = false;
                cx.stop_propagation();
                cx.notify();
            }
            "escape" if self.archive_picker.is_some() => {
                self.archive_picker = None;
                cx.stop_propagation();
                cx.notify();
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
            key if key.eq_ignore_ascii_case("k")
                && event.keystroke.modifiers.control
                && !event.keystroke.modifiers.alt
                && !event.keystroke.modifiers.platform
                && self.active_tab.supports_search()
                && self.preview.is_none()
                && self.monitor_picker_item.is_none() =>
            {
                self.archive_picker = None;
                self.filter_popover_open = false;
                self.search_suggest_open = self.active_tab.is_online_tag_feed()
                    || !self.service.snapshot().state.recent_searches.is_empty();
                let focus = self.search_input.read(cx).focus_handle(cx);
                focus.focus(window, cx);
                cx.stop_propagation();
                cx.notify();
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

    pub(crate) fn set_konachan_sorting(
        &mut self,
        sorting: KonachanSorting,
        cx: &mut Context<Self>,
    ) {
        self.konachan_sorting = sorting;
        self.update_config(|c| c.konachan_sorting = sorting, cx);
        if self.active_tab == NavTab::Konachan {
            self.load_tab(NavTab::Konachan, 1, false, cx);
        }
    }

    pub(crate) fn save_wallhaven_key(&mut self, cx: &mut Context<Self>) {
        let key = self.wallhaven_key_input.read(cx).value().trim().to_string();
        self.update_config(|c| c.wallhaven_api_key = key, cx);
        self.service.clear_feed_caches();
        self.invalidate_tab_pages(NavTab::Wallhaven);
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
        self.invalidate_tab_pages(NavTab::Pexels);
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
        self.invalidate_tab_pages(NavTab::Unsplash);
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
        apply_window_backdrop(mode, is_dark, window, cx);
        cx.notify();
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
        if cfg.wallhaven_api_key.is_empty() || index >= 3 {
            return;
        }
        let mut bytes = cfg.wallhaven_purity.into_bytes();
        if bytes.len() != 3 {
            bytes = b"100".to_vec();
        }
        bytes[index] = if bytes[index] == b'1' { b'0' } else { b'1' };
        if bytes == b"000" {
            self.banner = Some(BannerMessage {
                kind: BannerKind::Warning,
                text: "Wallhaven 分级至少需要保留 1 项".to_string(),
                show_network_actions: false,
            });
            cx.notify();
            return;
        }
        let next = String::from_utf8(bytes).unwrap_or_else(|_| "100".to_string());
        self.update_config(|c| c.wallhaven_purity = next, cx);
        self.service.clear_feed_caches();
        self.invalidate_tab_pages(NavTab::Wallhaven);
        if self.active_tab == NavTab::Wallhaven {
            self.load_tab(NavTab::Wallhaven, 1, false, cx);
        }
    }

    pub(crate) fn remove_blacklist_key(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Err(error) = self.service.remove_blacklist(key) {
            self.banner = Some(BannerMessage {
                kind: BannerKind::Error,
                text: error.user_message(),
                show_network_actions: false,
            });
        } else {
            self.banner = Some(BannerMessage {
                kind: BannerKind::Info,
                text: "已从黑名单恢复该壁纸".to_string(),
                show_network_actions: false,
            });
        }
        cx.notify();
    }

    pub(crate) fn clear_blacklist(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = self.service.clear_blacklist() {
            self.banner = Some(BannerMessage {
                kind: BannerKind::Error,
                text: error.user_message(),
                show_network_actions: false,
            });
        } else {
            self.banner = Some(BannerMessage {
                kind: BannerKind::Info,
                text: "已清空黑名单".to_string(),
                show_network_actions: false,
            });
        }
        cx.notify();
    }

    pub(crate) fn open_dir(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        if let Err(error) = self.service.open_dir(path) {
            self.banner = Some(BannerMessage {
                kind: BannerKind::Error,
                text: error.user_message(),
                show_network_actions: false,
            });
            cx.notify();
        }
    }

    pub(crate) fn reveal_file(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        if let Err(error) = self.service.reveal_file(path) {
            self.banner = Some(BannerMessage {
                kind: BannerKind::Error,
                text: error.user_message(),
                show_network_actions: false,
            });
            cx.notify();
        }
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
        self.invalidate_tab_pages(NavTab::Local);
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
        if self.tab_filters.local_folder.as_ref() == Some(path) {
            self.tab_filters.local_folder = None;
        }
        self.invalidate_tab_pages(NavTab::Local);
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

    pub(crate) fn set_theme_mode(
        &mut self,
        mode: ThemeMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.update_config(|c| c.theme_mode = mode, cx);
        apply_theme(mode, cx);
        let backdrop = self.config_snapshot().backdrop_mode;
        apply_window_backdrop(backdrop, resolve_is_dark(mode), window, cx);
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

    fn render_sidebar(
        &self,
        backdrop: WindowBackdropMode,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let sidebar_bg = sidebar_bg_with_backdrop(tokens.sidebar, backdrop);
        let snapshot = self.service.snapshot();
        let fav_count = snapshot.state.favorites.len();
        let hist_count = snapshot.state.history.len();

        let brand_header = div()
            .w_full()
            .h(px(48.0))
            .px_3()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        img("brand/walldeck-32.png")
                            .size(px(22.0))
                            .rounded(px(6.0))
                            .object_fit(ObjectFit::Cover),
                    )
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text)
                            .child("Walldeck"),
                    ),
            )
            .child(
                div()
                    .id("sidebar-collapse-btn")
                    .role(Role::Button)
                    .test_support()
                    .aria_label("收起侧栏")
                    .size(px(26.0))
                    .rounded(px(7.0))
                    .hover(|style| style.bg(tokens.hover))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .tooltip(ui_tooltip("收起侧栏"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_sidebar(cx);
                    }))
                    .child(
                        Icon::default()
                            .path("icons/panel-left.svg")
                            .small()
                            .text_color(tokens.muted),
                    ),
            );

        let mut online = div().flex().flex_col().gap(px(2.0)).child(
            div()
                .px(px(10.0))
                .pb(px(3.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tokens.muted)
                .child("在线图源"),
        );
        for tab in [
            NavTab::Bing,
            NavTab::Wallhaven,
            NavTab::Pexels,
            NavTab::Unsplash,
            NavTab::Konachan,
        ] {
            online = online.child(self.render_nav_item(tab, None, tokens, cx));
        }

        let mut personal = div().flex().flex_col().gap(px(2.0)).child(
            div()
                .px(px(10.0))
                .pb(px(3.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tokens.muted)
                .child("个人"),
        );
        personal = personal
            .child(self.render_nav_item(NavTab::Local, None, tokens, cx))
            .child(self.render_nav_item(
                NavTab::Favorites,
                (fav_count > 0).then_some(fav_count),
                tokens,
                cx,
            ))
            .child(self.render_nav_item(
                NavTab::History,
                (hist_count > 0).then_some(hist_count),
                tokens,
                cx,
            ));

        div()
            .id("app-sidebar")
            .w(px(184.0))
            .h_full()
            .flex_none()
            .bg(sidebar_bg)
            .flex()
            .flex_col()
            .child(brand_header)
            .child(
                div()
                    .flex_1()
                    .px(px(10.0))
                    .pt_1()
                    .pb_2()
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(online)
                    .child(personal)
                    .child(div().flex_1())
                    .child(self.render_current_card(tokens, cx))
                    .child(self.render_nav_item(NavTab::Settings, None, tokens, cx)),
            )
    }

    fn render_nav_item(
        &self,
        tab: NavTab,
        badge_count: Option<usize>,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.active_tab == tab;
        let icon_color = if active { tokens.text } else { tokens.muted };
        let tab_for_click = tab;

        let mut row = div()
            .id(tab.id_str())
            .role(Role::Button)
            .test_support()
            .aria_label(tab.label())
            .w_full()
            .h(px(34.0))
            .px(px(10.0))
            .rounded(px(9.0))
            .bg(if active {
                tokens.segment_active
            } else {
                rgba(0x00000000).into()
            })
            .border_1()
            .border_color(if active {
                tokens.border
            } else {
                rgba(0x00000000).into()
            })
            .hover(|style| {
                if active {
                    style
                } else {
                    style.bg(tokens.hover)
                }
            })
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(9.0))
                    .min_w_0()
                    .child(
                        Icon::default()
                            .path(tab.icon_path())
                            .small()
                            .text_color(icon_color),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(if active {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if active { tokens.text } else { tokens.muted })
                            .truncate()
                            .child(tab.label()),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.switch_tab_with_window(tab_for_click, window, cx);
            }));

        if let Some(count) = badge_count {
            row = row.child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.muted)
                    .child(count.to_string()),
            );
        }

        row
    }

    fn render_current_card(
        &self,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cfg = self.config_snapshot();
        let snapshot = self.service.snapshot();
        let (source_label, source_link, thumb_path) = if let Some(curr) = &snapshot.state.current {
            let label = match curr.entry.provider_id.as_str() {
                "bing" | "bing-archive" => "Bing",
                "wallhaven" => "Wallhaven",
                "pexels" => "Pexels",
                "unsplash" => "Unsplash",
                "konachan" => "Konachan",
                "local" => "本地图库",
                _ => "当前壁纸",
            };
            let link = (!curr.entry.page_url.is_empty())
                .then(|| curr.entry.page_url.clone())
                .or_else(|| curr.entry.author_url.clone());
            let thumb = self.thumb_paths.get(&curr.entry.key).cloned();
            (label.to_string(), link, thumb)
        } else {
            ("尚未应用壁纸".to_string(), None, None)
        };
        let paused = snapshot.scheduler.paused;
        let rotation_label = if !cfg.rotation_enabled {
            "关"
        } else if paused {
            "暂停"
        } else {
            match cfg.rotation_interval {
                RotationInterval::Min15 => "15m",
                RotationInterval::Min30 => "30m",
                RotationInterval::Hour1 => "1h",
                RotationInterval::Hour4 => "4h",
                RotationInterval::Daily => "24h",
            }
        };

        let thumb_el = if let Some(path) = thumb_path {
            div()
                .size(px(26.0))
                .rounded(px(6.0))
                .overflow_hidden()
                .flex_none()
                .child(
                    img(path)
                        .image_cache(&self.l1_cache)
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
        } else {
            div()
                .size(px(26.0))
                .rounded(px(6.0))
                .bg(tokens.segment_track)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::default()
                        .path("icons/image.svg")
                        .xsmall()
                        .text_color(tokens.muted),
                )
        };

        let mut header = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(7.0))
                    .flex_1()
                    .min_w_0()
                    .child(thumb_el)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child({
                                let mut row = div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(tokens.muted)
                                            .child("当前壁纸"),
                                    );
                                if let Some(lock) = snapshot.state.lock_screen.as_ref() {
                                    row = row.child(
                                        div()
                                            .id("sidebar-lockscreen-indicator")
                                            .tooltip(ui_tooltip_text(format!(
                                                "当前锁屏：{}",
                                                lock.entry.title
                                            )))
                                            .child(
                                                Icon::default()
                                                    .path("icons/lock.svg")
                                                    .xsmall()
                                                    .text_color(tokens.muted),
                                            ),
                                    );
                                }
                                row
                            })
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text)
                                    .truncate()
                                    .child(source_label),
                            ),
                    ),
            );
        if let Some(url) = source_link {
            header = header.child(
                div()
                    .id("status-attribution-link")
                    .role(Role::Button)
                    .test_support()
                    .aria_label("查看出处")
                    .size(px(22.0))
                    .rounded(px(6.0))
                    .hover(|style| style.bg(tokens.hover))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip(ui_tooltip("查看出处"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_attribution_url(&url, cx);
                    }))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(tokens.muted)
                            .child("↗"),
                    ),
            );
        }

        let controls = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(4.0))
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
                    .px(px(7.0))
                    .rounded(px(999.0))
                    .bg(tokens.segment_track)
                    .hover(|style| style.bg(tokens.hover))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.text)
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
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(2.0))
                    .child(
                        div()
                            .id("toolbar-prev")
                            .role(Role::Button)
                            .test_support()
                            .aria_label("上一张壁纸")
                            .size(px(24.0))
                            .rounded(px(999.0))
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
                            .rounded(px(999.0))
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
            );

        div()
            .id("sidebar-current-card")
            .w_full()
            .p(px(8.0))
            .rounded(px(10.0))
            .bg(tokens.surface)
            .border_1()
            .border_color(tokens.border)
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(header)
            .child(controls)
    }

    fn render_topbar(
        &self,
        is_dark: bool,
        is_maximized: bool,
        window: &Window,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_settings = self.active_tab == NavTab::Settings;
        let show_sorting = self.active_tab == NavTab::Wallhaven;
        let show_konachan_sorting = self.active_tab == NavTab::Konachan;
        let show_archive_pager = self.active_tab == NavTab::Bing;
        let show_search = self.active_tab.supports_search();
        let show_filter = self.active_tab.supports_filter();
        let show_kbd_hint = f32::from(window.viewport_size().width) >= 1060.0;

        let mut left = div()
            .h_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0));

        if self.sidebar_collapsed {
            left = left.child(
                div()
                    .id("sidebar-expand-btn")
                    .role(Role::Button)
                    .test_support()
                    .aria_label("展开侧栏")
                    .size(px(30.0))
                    .rounded(px(999.0))
                    .bg(tokens.segment_track)
                    .hover(|style| style.bg(tokens.hover))
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip(ui_tooltip("展开侧栏"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_sidebar(cx);
                    }))
                    .child(
                        Icon::default()
                            .path("icons/panel-left.svg")
                            .small()
                            .text_color(tokens.muted),
                    ),
            );
        }

        // Always keep exactly one `active-tab-title` heading node across all views.
        if is_settings {
            left = left.child(
                div()
                    .id("active-tab-title")
                    .role(Role::Heading)
                    .test_support()
                    .aria_label(self.active_tab.label())
                    .absolute()
                    .size(px(1.0))
                    .opacity(0.0),
            );
        } else {
            left = left.child(
                div()
                    .id("active-tab-title")
                    .role(Role::Heading)
                    .test_support()
                    .aria_label(self.active_tab.label())
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.text)
                    .child(self.active_tab.label()),
            );
        }

        if show_sorting {
            let mut segments = div()
                .h(px(28.0))
                .p(px(2.0))
                .rounded(px(999.0))
                .bg(tokens.segment_track)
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
                        .px(px(7.0))
                        .rounded(px(999.0))
                        .bg(if active {
                            tokens.segment_active
                        } else {
                            rgba(0x00000000).into()
                        })
                        .border_1()
                        .border_color(if active {
                            tokens.border
                        } else {
                            rgba(0x00000000).into()
                        })
                        .text_size(px(11.5))
                        .font_weight(if active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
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

        if show_konachan_sorting {
            let mut segments = div()
                .h(px(28.0))
                .p(px(2.0))
                .rounded(px(999.0))
                .bg(tokens.segment_track)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(1.0));
            for s in KonachanSorting::ALL {
                let sorting = *s;
                let active = self.konachan_sorting == sorting;
                let label = sorting.label();
                segments = segments.child(
                    div()
                        .id(SharedString::from(format!("toolbar-kc-sort-{sorting:?}")))
                        .role(Role::Button)
                        .test_support()
                        .aria_label(label)
                        .h(px(24.0))
                        .px(px(7.0))
                        .rounded(px(999.0))
                        .bg(if active {
                            tokens.segment_active
                        } else {
                            rgba(0x00000000).into()
                        })
                        .border_1()
                        .border_color(if active {
                            tokens.border
                        } else {
                            rgba(0x00000000).into()
                        })
                        .text_size(px(11.5))
                        .font_weight(if active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if active { tokens.text } else { tokens.muted })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_konachan_sorting(sorting, cx);
                        })),
                );
            }
            left = left.child(segments);
        }

        if show_archive_pager {
            let max_ym = current_year_month();
            let cur_ym = (self.archive_year, self.archive_month);
            let can_prev = cur_ym > BING_ARCHIVE_MIN_YM;
            let can_next = cur_ym < max_ym;
            let year_open = self.archive_picker == Some(ArchivePickerKind::Year);
            let month_open = self.archive_picker == Some(ArchivePickerKind::Month);

            let pager = div()
                .id("archive-ym-pager")
                .h(px(28.0))
                .p(px(2.0))
                .rounded(px(999.0))
                .bg(tokens.segment_track)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(1.0))
                .child(
                    div()
                        .id("archive-prev-month")
                        .role(Role::Button)
                        .test_support()
                        .aria_label("上一月")
                        .size(px(24.0))
                        .rounded(px(999.0))
                        .opacity(if can_prev { 1.0 } else { 0.35 })
                        .when(can_prev, |d| d.hover(|style| style.bg(tokens.hover)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .tooltip(ui_tooltip("上一月"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if can_prev {
                                this.step_archive_month(-1, cx);
                            }
                        }))
                        .child(
                            Icon::default()
                                .path("icons/chevron-left.svg")
                                .xsmall()
                                .text_color(tokens.text),
                        ),
                )
                .child(
                    div()
                        .id("archive-year-btn")
                        .role(Role::Button)
                        .test_support()
                        .aria_label(format!("{}年", self.archive_year))
                        .h(px(24.0))
                        .px(px(8.0))
                        .rounded(px(999.0))
                        .bg(if year_open {
                            tokens.segment_active
                        } else {
                            rgba(0x00000000).into()
                        })
                        .border_1()
                        .border_color(if year_open {
                            tokens.border
                        } else {
                            rgba(0x00000000).into()
                        })
                        .when(!year_open, |d| d.hover(|style| style.bg(tokens.hover)))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(2.0))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tokens.text)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.archive_picker =
                                if this.archive_picker == Some(ArchivePickerKind::Year) {
                                    None
                                } else {
                                    Some(ArchivePickerKind::Year)
                                };
                            cx.notify();
                        }))
                        .child(format!("{}年", self.archive_year))
                        .child(
                            Icon::default()
                                .path("icons/chevron-down.svg")
                                .xsmall()
                                .text_color(tokens.muted),
                        ),
                )
                .child(
                    div()
                        .id("archive-month-btn")
                        .role(Role::Button)
                        .test_support()
                        .aria_label(format!("{}月", self.archive_month))
                        .h(px(24.0))
                        .px(px(8.0))
                        .rounded(px(999.0))
                        .bg(if month_open {
                            tokens.segment_active
                        } else {
                            rgba(0x00000000).into()
                        })
                        .border_1()
                        .border_color(if month_open {
                            tokens.border
                        } else {
                            rgba(0x00000000).into()
                        })
                        .when(!month_open, |d| d.hover(|style| style.bg(tokens.hover)))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(2.0))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tokens.text)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.archive_picker =
                                if this.archive_picker == Some(ArchivePickerKind::Month) {
                                    None
                                } else {
                                    Some(ArchivePickerKind::Month)
                                };
                            cx.notify();
                        }))
                        .child(format!("{}月", self.archive_month))
                        .child(
                            Icon::default()
                                .path("icons/chevron-down.svg")
                                .xsmall()
                                .text_color(tokens.muted),
                        ),
                )
                .child(
                    div()
                        .id("archive-next-month")
                        .role(Role::Button)
                        .test_support()
                        .aria_label("下一月")
                        .size(px(24.0))
                        .rounded(px(999.0))
                        .opacity(if can_next { 1.0 } else { 0.35 })
                        .when(can_next, |d| d.hover(|style| style.bg(tokens.hover)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .tooltip(ui_tooltip("下一月"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if can_next {
                                this.step_archive_month(1, cx);
                            }
                        }))
                        .child(
                            Icon::default()
                                .path("icons/chevron-right.svg")
                                .xsmall()
                                .text_color(tokens.text),
                        ),
                );
            left = left.child(pager);
        }

        let drag_left = div()
            .flex_1()
            .min_w(px(6.0))
            .h_full()
            .window_control_area(WindowControlArea::Drag);

        let search_center = if show_search {
            let has_search = !self.search_input.read(cx).value().is_empty();
            let mut search = div()
                .h(px(32.0))
                .flex_1()
                .min_w(px(110.0))
                .max_w(px(280.0))
                .px(px(10.0))
                .rounded(px(999.0))
                .bg(tokens.segment_track)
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
                        .child(Input::new(&self.search_input).appearance(false).xsmall()),
                );
            if has_search {
                search = search.child(
                    div()
                        .id("toolbar-search-clear")
                        .role(Role::Button)
                        .test_support()
                        .aria_label("清空搜索")
                        .size(px(20.0))
                        .rounded(px(999.0))
                        .hover(|style| style.bg(tokens.hover))
                        .flex()
                        .items_center()
                        .justify_center()
                        .tooltip(ui_tooltip("清空搜索"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.search_terms.remove(&this.active_tab);
                            this.search_input.update(cx, |input, cx| {
                                input.set_value("", window, cx);
                            });
                            this.reload_active_tab(cx);
                        }))
                        .child(Icon::new(IconName::Close).xsmall().text_color(tokens.muted)),
                );
            } else if show_kbd_hint {
                search = search.child(
                    div()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .bg(tokens.surface)
                        .text_size(px(10.0))
                        .text_color(tokens.muted)
                        .child("Ctrl K"),
                );
            }
            Some(search)
        } else {
            None
        };

        let drag_right = div()
            .flex_1()
            .min_w(px(6.0))
            .h_full()
            .window_control_area(WindowControlArea::Drag);

        let mut quick_actions = div().flex().flex_row().items_center().gap(px(6.0));
        if show_filter {
            let wh_is_toplist = self.wallhaven_sorting == WallhavenSorting::Toplist;
            let active_count = self.tab_filters.active_count(self.active_tab, wh_is_toplist);
            let open = self.filter_popover_open;
            let highlighted = open || active_count > 0;
            let mut filter_btn = div()
                .id("toolbar-filter-btn")
                .role(Role::Button)
                .test_support()
                .aria_label(if active_count > 0 {
                    format!("筛选，已启用 {active_count} 项")
                } else {
                    "筛选".to_string()
                })
                .h(px(30.0))
                .px(px(10.0))
                .rounded(px(999.0))
                .bg(if highlighted {
                    tokens.primary_bg
                } else {
                    tokens.segment_track
                })
                .border_1()
                .border_color(if highlighted {
                    tokens.primary_bg
                } else {
                    tokens.border
                })
                .when(!highlighted, |d| d.hover(|style| style.bg(tokens.hover)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if highlighted {
                    tokens.primary_fg
                } else {
                    tokens.text
                })
                .tooltip(ui_tooltip("筛选与排序"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.search_suggest_open = false;
                    this.archive_picker = None;
                    this.filter_popover_open = !this.filter_popover_open;
                    if this.filter_popover_open {
                        this.filter_focus.focus(window, cx);
                    }
                    cx.notify();
                }))
                .child(
                    Icon::default()
                        .path("icons/sliders.svg")
                        .xsmall()
                        .text_color(if highlighted {
                            tokens.primary_fg
                        } else {
                            tokens.text
                        }),
                )
                .child("筛选");
            if active_count > 0 {
                filter_btn = filter_btn.child(
                    div()
                        .px(px(5.0))
                        .rounded(px(999.0))
                        .bg(rgba(0xffffff33))
                        .text_size(px(10.0))
                        .child(active_count.to_string()),
                );
            }
            quick_actions = quick_actions.child(filter_btn);
        }

        quick_actions = quick_actions.child(
            div()
                .id("topbar-theme-toggle")
                .role(Role::Button)
                .test_support()
                .aria_label(if is_dark {
                    "切换到浅色模式"
                } else {
                    "切换到深色模式"
                })
                .size(px(30.0))
                .rounded(px(999.0))
                .bg(tokens.segment_track)
                .hover(|style| style.bg(tokens.hover))
                .flex()
                .items_center()
                .justify_center()
                .tooltip(ui_tooltip(if is_dark {
                    "切换浅色模式"
                } else {
                    "切换深色模式"
                }))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_light_dark_theme(window, cx);
                }))
                .child(
                    Icon::default()
                        .path(if is_dark {
                            "icons/sun.svg"
                        } else {
                            "icons/moon.svg"
                        })
                        .small()
                        .text_color(tokens.text),
                ),
        );

        if self.active_tab.is_feed() {
            quick_actions = quick_actions.child(
                div()
                    .id("toolbar-refresh")
                    .role(Role::Button)
                    .test_support()
                    .aria_label("刷新")
                    .size(px(30.0))
                    .rounded(px(999.0))
                    .bg(tokens.segment_track)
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
                            .text_color(tokens.text),
                    ),
            );
        }

        let win_controls = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .pl(px(6.0))
            .child(
                div()
                    .id("win-minimize")
                    .role(Role::Button)
                    .aria_label("最小化")
                    .w(px(32.0))
                    .h(px(28.0))
                    .rounded(px(7.0))
                    .text_color(tokens.muted)
                    .hover(|style| style.bg(tokens.hover).text_color(tokens.text))
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Min)
                    .child(Icon::default().path("icons/window-minimize.svg").xsmall()),
            )
            .child(
                div()
                    .id("win-maximize")
                    .role(Role::Button)
                    .aria_label(if is_maximized { "还原" } else { "最大化" })
                    .w(px(32.0))
                    .h(px(28.0))
                    .rounded(px(7.0))
                    .text_color(tokens.muted)
                    .hover(|style| style.bg(tokens.hover).text_color(tokens.text))
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Max)
                    .child(
                        Icon::default()
                            .path(if is_maximized {
                                "icons/window-restore.svg"
                            } else {
                                "icons/window-maximize.svg"
                            })
                            .xsmall(),
                    ),
            )
            .child(
                div()
                    .id("win-close")
                    .role(Role::Button)
                    .aria_label("关闭")
                    .w(px(32.0))
                    .h(px(28.0))
                    .rounded(px(7.0))
                    .text_color(tokens.muted)
                    .hover(|style| style.bg(rgba(0xe81123ff)).text_color(rgba(0xffffffff)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Close)
                    .child(Icon::default().path("icons/window-close.svg").xsmall()),
            );

        let mut bar = div()
            .id("app-topbar")
            .w_full()
            .h(px(48.0))
            .pl_4()
            .pr_2()
            .flex()
            .flex_row()
            .items_center()
            .child(left)
            .child(drag_left);
        if let Some(search) = search_center {
            bar = bar.child(search);
        }
        bar.child(drag_right)
            .child(quick_actions)
            .child(win_controls)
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
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.switch_tab_with_window(NavTab::Local, window, cx);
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
    fn render_archive_picker(
        &self,
        kind: ArchivePickerKind,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let max_ym = current_year_month();
        let left_offset = if self.sidebar_collapsed {
            px(100.0)
        } else {
            px(60.0)
        };

        let mut grid = div().flex().flex_col().gap(px(4.0));
        match kind {
            ArchivePickerKind::Year => {
                let years: Vec<i32> = (BING_ARCHIVE_MIN_YM.0..=max_ym.0).rev().collect();
                for row in years.chunks(4) {
                    let mut row_div = div().flex().flex_row().gap(px(4.0));
                    for &year in row {
                        let active = year == self.archive_year;
                        row_div = row_div.child(
                            div()
                                .id(SharedString::from(format!("archive-pick-year-{year}")))
                                .role(Role::Button)
                                .test_support()
                                .aria_label(format!("{year}年"))
                                .w(px(58.0))
                                .h(px(30.0))
                                .rounded(px(8.0))
                                .bg(if active {
                                    tokens.primary_bg
                                } else {
                                    rgba(0x00000000).into()
                                })
                                .when(!active, |d| d.hover(|style| style.bg(tokens.hover)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.0))
                                .font_weight(if active {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if active {
                                    tokens.primary_fg
                                } else {
                                    tokens.text
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_archive_year_month(year, this.archive_month, cx);
                                }))
                                .child(format!("{year}")),
                        );
                    }
                    grid = grid.child(row_div);
                }
            }
            ArchivePickerKind::Month => {
                let months: [u32; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
                for row in months.chunks(4) {
                    let mut row_div = div().flex().flex_row().gap(px(4.0));
                    for &month in row {
                        let ym = (self.archive_year, month);
                        let enabled = ym >= BING_ARCHIVE_MIN_YM && ym <= max_ym;
                        let active = month == self.archive_month;
                        row_div = row_div.child(
                            div()
                                .id(SharedString::from(format!("archive-pick-month-{month}")))
                                .role(Role::Button)
                                .test_support()
                                .aria_label(format!("{month}月"))
                                .w(px(52.0))
                                .h(px(30.0))
                                .rounded(px(8.0))
                                .opacity(if enabled { 1.0 } else { 0.35 })
                                .bg(if active && enabled {
                                    tokens.primary_bg
                                } else {
                                    rgba(0x00000000).into()
                                })
                                .when(enabled && !active, |d| {
                                    d.hover(|style| style.bg(tokens.hover))
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.0))
                                .font_weight(if active {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if active && enabled {
                                    tokens.primary_fg
                                } else {
                                    tokens.text
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if enabled {
                                        this.set_archive_year_month(this.archive_year, month, cx);
                                    }
                                }))
                                .child(format!("{month}月")),
                        );
                    }
                    grid = grid.child(row_div);
                }
            }
        }

        div()
            .id("archive-picker-layer")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _, _, cx| {
                this.archive_picker = None;
                cx.notify();
            }))
            .child(
                div()
                    .id("archive-picker-popover")
                    .absolute()
                    .top(px(46.0))
                    .left(left_offset)
                    .p(px(8.0))
                    .rounded(px(12.0))
                    .bg(tokens.surface)
                    .border_1()
                    .border_color(tokens.border)
                    .shadow_md()
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                    }))
                    .child(grid),
            )
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(pending) = self.pending_search_sync.take() {
            let input = self.search_input.clone();
            let placeholder = self.active_tab.search_placeholder();
            window.defer(cx, move |window, cx| {
                input.update(cx, |s, cx| {
                    s.set_placeholder(placeholder, window, cx);
                    if s.value().as_ref() != pending.as_str() {
                        s.set_value(pending, window, cx);
                    }
                });
            });
        }
        self.refresh_gallery_flags();
        let config = self.config_snapshot();
        let backdrop = config.backdrop_mode;
        let is_dark = resolve_is_dark(config.theme_mode);
        let is_maximized = window.is_maximized();
        let tokens = fluent_tokens(config.theme_mode);
        let frame_bg = root_bg_with_backdrop(tokens.sidebar, backdrop);
        let panel_bg = panel_bg_with_backdrop(tokens.canvas, backdrop);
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

        let mut panel = div()
            .relative()
            .size_full()
            .bg(panel_bg)
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(!is_maximized, |d| {
                d.rounded(px(14.0))
                    .border_1()
                    .border_color(tokens.border)
            })
            .child(self.render_topbar(is_dark, is_maximized, window, tokens, cx));

        if let Some(chips) = render_active_filter_chips(self, tokens, cx) {
            panel = panel.child(chips);
        }

        if let Some(b) = banner {
            panel = panel.child(div().mx_4().mt_1().child(self.render_banner(&b, cx)));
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
        panel = panel.child(body);

        if self.active_tab == NavTab::Bing
            && let Some(kind) = self.archive_picker
        {
            panel = panel.child(self.render_archive_picker(kind, tokens, cx));
        }

        if self.search_suggest_open
            && let Some(suggest) = render_search_suggestions(self, tokens, cx)
        {
            panel = panel.child(suggest);
        }

        if self.filter_popover_open && self.active_tab.supports_filter() {
            panel = panel.child(render_filter_popover(self, window, tokens, cx));
        }

        let panel_wrap = div()
            .flex_1()
            .h_full()
            .min_w_0()
            .when(!is_maximized, |d| {
                d.py(px(8.0))
                    .pr(px(8.0))
                    .pl(if self.sidebar_collapsed {
                        px(8.0)
                    } else {
                        px(0.0)
                    })
            })
            .child(panel);

        let mut root = div()
            .relative()
            .size_full()
            .bg(frame_bg)
            .text_color(fg)
            .flex()
            .flex_row()
            .on_key_down(cx.listener(Self::handle_key_down));

        if !self.sidebar_collapsed {
            root = root.child(self.render_sidebar(backdrop, tokens, cx));
        }

        root = root.child(panel_wrap);

        if let Some(preview_state) = preview {
            root = root.child(render_preview_overlay(self, &preview_state, preview_pos, cx));
        }

        if let Some(item) = picker_item {
            root = root.child(render_monitor_picker(&item, &monitors, cx));
        }

        root
    }
}

trait MainWhenExt: Sized {
    fn when(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }
}

impl<T> MainWhenExt for T {}
