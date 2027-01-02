mod actions;
mod archive_picker;
mod banner;
mod config_actions;
mod feeds;
mod sidebar;
mod state;
mod toast;
mod topbar;

use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use app_core::ApplicationService;
use app_core::CacheStats;
use app_core::GalleryStateFlags;
use app_core::SidebarSummary;
use app_core::WallpaperItem;
use app_domain::AppConfig;
use app_domain::MAX_ORIGINAL_CACHE_MB;
use app_domain::MAX_THUMB_CACHE_MB;
use app_domain::MIN_ORIGINAL_CACHE_MB;
use app_domain::MIN_THUMB_CACHE_MB;
use app_domain::ProxyMode;
use app_domain::RotationInterval;
use app_domain::RotationSource;
use app_domain::current_year_month;
use gpui_kit::AnyView;
use gpui_kit::App;
use gpui_kit::AppContext as _;
use gpui_kit::Context;
use gpui_kit::Entity;
use gpui_kit::FocusHandle;
use gpui_kit::Global;
use gpui_kit::InteractiveElement as _;
use gpui_kit::IntoElement;
use gpui_kit::KeyBinding;
use gpui_kit::ParentElement as _;
use gpui_kit::Pixels;
use gpui_kit::Render;
use gpui_kit::SharedString;
use gpui_kit::Size;
use gpui_kit::Styled as _;
use gpui_kit::Subscription;
use gpui_kit::Task;
use gpui_kit::Window;
use gpui_kit::base::VirtualListScrollHandle;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::IndexPath;
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::input::InputState;
use gpui_kit::component::select::SelectEvent;
use gpui_kit::component::select::SelectItem;
use gpui_kit::component::select::SelectState;
use gpui_kit::component::slider::SliderEvent;
use gpui_kit::component::slider::SliderState;
use gpui_kit::div;
use gpui_kit::prelude::FluentBuilder as _;

use crate::app_shell::AppCommand;
use crate::event_queue::WakeSender;
use crate::image_cache::DEFAULT_L1_LIMIT_BYTES;
use crate::image_cache::L1ImageCache;
use crate::theme::fluent_tokens_from_theme;
use crate::theme::panel_bg_with_backdrop;
use crate::theme::resolve_is_dark;
use crate::theme::root_bg_with_backdrop;
use crate::views::filters::TabFilterState;
use crate::views::filters::render_active_filter_chips;
use crate::views::filters::render_filter_popover;
use crate::views::filters::render_search_suggestions;
use crate::views::gallery::render_gallery;
use crate::views::monitor_picker::render_monitor_picker;
use crate::views::preview::render_preview_overlay;
use crate::views::primitives::{FONT_CAPTION_PX, RADIUS_LG_PX, RADIUS_SM_PX, rem_px};
use crate::views::settings::SettingsCategory;
use crate::views::settings::render_settings;

pub(crate) const MAIN_WINDOW_CONTEXT: &str = "MainWindow";

gpui_kit::actions!(
    walldeck,
    [
        DismissOverlay,
        PrevPreview,
        NextPreview,
        FocusSearch,
        FocusSettingsSearch
    ]
);

struct KeybindingsInitialized;

impl Global for KeybindingsInitialized {}

/// Registers `MainWindow` keybindings once per GPUI `App` instance.
pub fn ensure_keybindings(cx: &mut App) {
    if cx.has_global::<KeybindingsInitialized>() {
        return;
    }
    cx.set_global(KeybindingsInitialized);
    cx.bind_keys([
        KeyBinding::new("escape", DismissOverlay, Some(MAIN_WINDOW_CONTEXT)),
        KeyBinding::new("left", PrevPreview, Some(MAIN_WINDOW_CONTEXT)),
        KeyBinding::new("right", NextPreview, Some(MAIN_WINDOW_CONTEXT)),
        KeyBinding::new("ctrl-k", FocusSearch, Some(MAIN_WINDOW_CONTEXT)),
        KeyBinding::new("ctrl-f", FocusSettingsSearch, Some(MAIN_WINDOW_CONTEXT)),
    ]);
}

#[derive(Debug, Clone)]
pub(crate) struct PreviewState {
    pub(crate) item: Rc<WallpaperItem>,
    pub(crate) row_index: Option<usize>,
    pub(crate) resolved_original: Option<PathBuf>,
    pub(crate) loading_original: bool,
    pub(crate) original_error: Option<SharedString>,
    pub(crate) request_id: u64,
    pub(crate) title: SharedString,
    pub(crate) meta: SharedString,
    pub(crate) fade_thumb_id: SharedString,
    pub(crate) fade_orig_id: SharedString,
    pub(crate) source_url: Option<SharedString>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArchivePickerKind {
    Year,
    Month,
}

pub(crate) struct FeedTabPage {
    pub(crate) items: Vec<WallpaperItem>,
    pub(crate) page: u32,
    pub(crate) has_more: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct RotationIntervalOption(pub(crate) RotationInterval);

impl SelectItem for RotationIntervalOption {
    type Value = RotationInterval;

    fn title(&self) -> SharedString {
        self.0.label().into()
    }

    fn value(&self) -> &Self::Value {
        &self.0
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct RotationSourceOption(pub(crate) RotationSource);

impl SelectItem for RotationSourceOption {
    type Value = RotationSource;

    fn title(&self) -> SharedString {
        self.0.label().into()
    }

    fn value(&self) -> &Self::Value {
        &self.0
    }
}

#[derive(Clone)]
pub(crate) struct DisplayWallpaper {
    pub(crate) item: Rc<WallpaperItem>,
    pub(crate) key: SharedString,
    pub(crate) id_key: SharedString,
    pub(crate) card_id: SharedString,
    pub(crate) focus_id: SharedString,
    pub(crate) apply_id: SharedString,
    pub(crate) menu_id: SharedString,
    pub(crate) menu_popover_id: SharedString,
    pub(crate) menu_wrap_id: SharedString,
    pub(crate) thumb_fade_id: SharedString,
    pub(crate) thumb_failed_id: SharedString,
    pub(crate) attr_id: SharedString,
    pub(crate) title: SharedString,
    pub(crate) dims: SharedString,
    pub(crate) badge: &'static str,
    pub(crate) attribution: Option<SharedString>,
    pub(crate) source_url: Option<SharedString>,
}

pub(crate) struct RowSizesCache {
    pub(crate) row_count: usize,
    pub(crate) show_footer: bool,
    pub(crate) available_w_bits: u32,
    pub(crate) row_h_bits: u32,
    pub(crate) rem_size_bits: u32,
    pub(crate) sizes: Rc<Vec<Size<Pixels>>>,
}

pub(super) struct VisibleItemsCache {
    pub(super) tab: NavTab,
    pub(super) pages_rev: u64,
    pub(super) flags_rev: u64,
    pub(super) filter_rev: u64,
    pub(super) query: String,
    pub(super) items: Rc<Vec<DisplayWallpaper>>,
}

#[derive(Debug, Default)]
pub(crate) struct TabPaginationState {
    pub(crate) loading_initial: bool,
    pub(crate) loading_more: bool,
    pub(crate) load_more_error: Option<SharedString>,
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

    pub(super) fn icon_path(self) -> &'static str {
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

    pub(super) fn feed_source(self) -> Option<app_domain::FeedSource> {
        match self {
            Self::Bing => Some(app_domain::FeedSource::Bing),
            Self::Wallhaven => Some(app_domain::FeedSource::Wallhaven),
            Self::Pexels => Some(app_domain::FeedSource::Pexels),
            Self::Unsplash => Some(app_domain::FeedSource::Unsplash),
            Self::Konachan => Some(app_domain::FeedSource::Konachan),
            Self::Local => Some(app_domain::FeedSource::Local),
            Self::Favorites | Self::History | Self::Settings => None,
        }
    }

    pub fn is_feed(self) -> bool {
        self.feed_source().is_some()
    }

    pub(crate) fn is_online_tag_feed(self) -> bool {
        matches!(
            self,
            Self::Wallhaven | Self::Pexels | Self::Unsplash | Self::Konachan
        )
    }

    pub(super) fn supports_search(self) -> bool {
        self != Self::Settings
    }

    pub(super) fn supports_filter(self) -> bool {
        self != Self::Settings
    }

    pub(super) fn search_placeholder(self) -> &'static str {
        match self {
            Self::Bing => "搜索 Bing 当月（支持空格多词）…",
            Self::Wallhaven => "搜索 Wallhaven（回车搜索）…",
            Self::Pexels => "搜索 Pexels（回车搜索）…",
            Self::Unsplash => "搜索 Unsplash（回车搜索）…",
            Self::Konachan => "输入英文标签（如 scenery、sky）…",
            Self::Local => "筛选本地图库文件名…",
            Self::Favorites => "筛选收藏标题、作者或图源…",
            Self::History => "筛选历史标题、作者或图源…",
            Self::Settings => "搜索壁纸…",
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
    pub text: SharedString,
    pub show_network_actions: bool,
}

impl BannerMessage {
    pub(crate) fn info(text: impl Into<SharedString>) -> Self {
        Self {
            kind: BannerKind::Info,
            text: text.into(),
            show_network_actions: false,
        }
    }

    pub(crate) fn warning(text: impl Into<SharedString>) -> Self {
        Self {
            kind: BannerKind::Warning,
            text: text.into(),
            show_network_actions: false,
        }
    }

    pub(crate) fn error(text: impl Into<SharedString>, show_network_actions: bool) -> Self {
        Self {
            kind: BannerKind::Error,
            text: text.into(),
            show_network_actions,
        }
    }
}

struct TooltipLabel {
    text: SharedString,
}

impl Render for TooltipLabel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded(rem_px(RADIUS_SM_PX))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .text_size(rem_px(FONT_CAPTION_PX))
            .text_color(cx.theme().popover_foreground)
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

struct ToastControllerState {
    focus: FocusHandle,
    items: gpui_kit::base::ToastManager<SharedString, toast::ToastItem>,
    stack_state: gpui_kit::base::ToastStackState,
    seq: u64,
    clock_interval: Option<std::time::Duration>,
    clock_task: Option<Task<()>>,
}

pub(crate) struct WindowFocusState {
    pub(crate) main: FocusHandle,
    pub(crate) preview: FocusHandle,
    pub(crate) monitor_picker: FocusHandle,
    pub(crate) filter: FocusHandle,
    preview_previous: Option<FocusHandle>,
    picker_previous: Option<FocusHandle>,
    pub(super) pending_picker: bool,
    pub(super) pending_restore_picker: bool,
    pub(super) pending_restore_preview: bool,
}

pub(crate) struct WindowControls {
    pub(crate) search_input: Entity<InputState>,
    pub(crate) settings_search_input: Entity<InputState>,
    pub(crate) wallhaven_key_input: Entity<InputState>,
    pub(crate) pexels_key_input: Entity<InputState>,
    pub(crate) unsplash_key_input: Entity<InputState>,
    pub(crate) light_kw_input: Entity<InputState>,
    pub(crate) dark_kw_input: Entity<InputState>,
    pub(crate) local_folder_input: Entity<InputState>,
    pub(crate) proxy_url_input: Entity<InputState>,
    pub(crate) rotation_interval_select: Entity<SelectState<Vec<RotationIntervalOption>>>,
    pub(crate) rotation_source_select: Entity<SelectState<Vec<RotationSourceOption>>>,
    pub(crate) thumb_limit_slider: Entity<SliderState>,
    pub(crate) original_limit_slider: Entity<SliderState>,
}

pub struct MainWindow {
    pub(crate) service: Arc<ApplicationService>,
    pub(crate) command_tx: Option<WakeSender<AppCommand>>,
    pub(crate) l1_cache: Entity<L1ImageCache>,
    pub(crate) preview_cache: Entity<L1ImageCache>,
    pub(crate) focus: WindowFocusState,
    scroll_handles: HashMap<NavTab, VirtualListScrollHandle>,

    pub(crate) active_tab: NavTab,
    pub(crate) settings_category: SettingsCategory,
    pub(crate) sidebar_collapsed: bool,
    pub(crate) proxy_mode_selection: ProxyMode,
    pub(crate) proxy_url_error: Option<SharedString>,
    pub(crate) folder_picker_open: bool,
    pub(crate) tab_filters: TabFilterState,
    pub(crate) filter_popover_open: bool,
    pub(crate) search_suggest_open: bool,
    search_terms: HashMap<NavTab, String>,
    pending_search_sync: Option<String>,
    local_filter_seq: u64,
    pub(crate) archive_year: i32,
    pub(crate) archive_month: u32,
    pub(crate) archive_picker: Option<ArchivePickerKind>,
    pub(crate) pages: HashMap<NavTab, FeedTabPage>,
    pub(crate) pagination: HashMap<NavTab, TabPaginationState>,
    tab_load_seq: HashMap<NavTab, u64>,
    pages_rev: u64,
    filter_rev: u64,
    cached_flags: GalleryStateFlags,
    pub(crate) cached_config_rev: u64,
    pub(crate) cached_config: Rc<AppConfig>,
    cached_paths: app_domain::AppPaths,
    pub(crate) cached_sidebar_rev: (u64, u64, u64),
    pub(crate) cached_sidebar_summary: SidebarSummary,
    pub(crate) cached_blacklist_rev: u64,
    pub(crate) cached_blacklist: Vec<String>,
    cached_visible: Option<VisibleItemsCache>,
    pub(crate) row_sizes_cache: Option<RowSizesCache>,
    pub(crate) thumb_paths: HashMap<String, PathBuf>,
    pub(super) thumb_paths_order: VecDeque<String>,
    pub(crate) thumb_in_flight: HashSet<String>,
    pub(crate) thumb_failed: HashSet<String>,
    pub(super) thumb_failed_order: VecDeque<String>,
    pub(crate) downloads_in_flight: HashSet<String>,
    pub(crate) cache_clearing: bool,
    pub(super) pending_gpu_cache_clear: bool,
    pub(crate) pending_thumb_limit_mb: Option<u64>,
    pub(crate) pending_original_limit_mb: Option<u64>,
    cache_limit_save_task: Option<Task<()>>,
    local_filter_task: Option<Task<()>>,
    preview_task: Option<Task<()>>,
    cache_stats_seq: u64,
    pub(crate) banner: Option<BannerMessage>,
    pub(super) banner_seq: u64,
    banner_enter_id: SharedString,
    toast: ToastControllerState,
    pub(crate) hovered_card_id: Option<SharedString>,
    pub(crate) open_card_menu: Option<(SharedString, Entity<gpui_kit::component::menu::PopupMenu>)>,
    card_menu_sub: Option<Subscription>,
    pub(crate) preview: Option<PreviewState>,
    preview_request_id: u64,
    apply_seq: Arc<AtomicU64>,
    pub(crate) monitor_picker_item: Option<Rc<WallpaperItem>>,
    pub(crate) cache_stats: CacheStats,

    pub(crate) controls: WindowControls,
    _subscriptions: Vec<Subscription>,
}

fn make_select<T, V>(
    values: &[V],
    active: V,
    wrap: fn(V) -> T,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> Entity<SelectState<Vec<T>>>
where
    V: Copy + PartialEq,
    T: SelectItem<Value = V> + 'static,
{
    let items: Vec<T> = values.iter().copied().map(wrap).collect();
    let idx = items
        .iter()
        .position(|opt| *opt.value() == active)
        .map(IndexPath::new);
    cx.new(|cx| SelectState::new(items, idx, window, cx))
}

impl MainWindow {
    pub fn new(
        service: Arc<ApplicationService>,
        l1_cache: Entity<L1ImageCache>,
        command_tx: Option<WakeSender<AppCommand>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (cached_config_rev, cfg) = service
            .config_if_changed(0)
            .unwrap_or_else(|| (1, service.config()));
        let (cached_sidebar_rev, cached_sidebar_summary) = service
            .sidebar_summary_if_changed((0, 0, 0))
            .unwrap_or_else(|| ((1, 1, 1), service.sidebar_summary()));
        let (cached_blacklist_rev, cached_blacklist) = service
            .sorted_blacklist_if_changed(0)
            .unwrap_or_else(|| (1, service.sorted_blacklist()));
        let cache_stats = CacheStats::default();

        let make_input = |placeholder: &'static str,
                          initial: Option<&str>,
                          masked: bool,
                          window: &mut Window,
                          cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut s = InputState::new(window, cx);
                if masked {
                    s = s.masked(true);
                }
                s.set_placeholder(placeholder, window, cx);
                if let Some(value) = initial {
                    s.set_value(value.to_string(), window, cx);
                }
                s
            })
        };
        let search_input = make_input(NavTab::Bing.search_placeholder(), None, false, window, cx);
        let settings_search_input = make_input("搜索设置", None, false, window, cx);
        let wallhaven_key_input = make_input(
            "留空仅浏览常规内容",
            Some(cfg.wallhaven_api_key.as_str()),
            true,
            window,
            cx,
        );
        let pexels_key_input = make_input(
            "填入 Pexels API Key",
            Some(cfg.pexels_api_key.as_str()),
            true,
            window,
            cx,
        );
        let unsplash_key_input = make_input(
            "填入 Unsplash Access Key",
            Some(cfg.unsplash_access_key.as_str()),
            true,
            window,
            cx,
        );
        let light_kw_input = make_input(
            "例如：sky, minimal",
            Some(cfg.light_wallpaper_keyword.as_str()),
            false,
            window,
            cx,
        );
        let dark_kw_input = make_input(
            "例如：night, dark",
            Some(cfg.dark_wallpaper_keyword.as_str()),
            false,
            window,
            cx,
        );
        let local_folder_input = make_input(r"例如：D:\Wallpapers", None, false, window, cx);
        let proxy_url_input = make_input(
            "http://127.0.0.1:7890",
            Some(cfg.custom_proxy_url.as_str()),
            false,
            window,
            cx,
        );

        let rotation_interval_select = make_select(
            RotationInterval::ALL,
            cfg.rotation_interval,
            RotationIntervalOption,
            window,
            cx,
        );
        let rotation_source_select = make_select(
            RotationSource::ALL,
            cfg.rotation_source,
            RotationSourceOption,
            window,
            cx,
        );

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

        let subscribe_input_submit = |input: &Entity<InputState>,
                                      on_enter: fn(&mut Self, &mut Context<Self>),
                                      cx: &mut Context<Self>| {
            cx.subscribe(input, move |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => on_enter(this, cx),
                _ => {}
            })
        };
        let subscribe_cache_slider = |slider: &Entity<SliderState>,
                                      min_mb: u64,
                                      max_mb: u64,
                                      assign: fn(&mut Self, u64),
                                      cx: &mut Context<Self>| {
            cx.subscribe(slider, move |this, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(val) = event {
                    // Slider range is non-negative and clamped to min_mb..=max_mb immediately afterward.
                    #[allow(clippy::cast_possible_truncation)]
                    let mb = (val.start().round() as u64).clamp(min_mb, max_mb);
                    assign(this, mb);
                    this.schedule_cache_limit_save(cx);
                    cx.notify();
                }
            })
        };

        let mut subs = Vec::new();
        subs.push(cx.subscribe(
            &search_input,
            |this, _, event: &InputEvent, cx| match event {
                InputEvent::Focus => {
                    if this.active_tab.supports_search() {
                        let has_recent = this.service.has_recent_searches();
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
                    let kw = this
                        .controls
                        .search_input
                        .read(cx)
                        .value()
                        .trim()
                        .to_string();
                    this.submit_search_term(kw, cx);
                }
                InputEvent::Change => {
                    let val = this.controls.search_input.read(cx).value().to_string();
                    let prev = this
                        .search_terms
                        .get(&this.active_tab)
                        .map(String::as_str)
                        .unwrap_or("");
                    if val == prev {
                        return;
                    }
                    let term_changed = val.trim() != prev.trim();
                    let empty_changed = val.is_empty() != prev.is_empty()
                        || val.trim().is_empty() != prev.trim().is_empty();
                    this.search_terms.insert(this.active_tab, val);
                    if matches!(this.active_tab, NavTab::Bing | NavTab::Local) {
                        if term_changed {
                            this.schedule_local_feed_filter(cx);
                        }
                    } else if !this.active_tab.is_online_tag_feed() || empty_changed {
                        cx.notify();
                    }
                }
                _ => {}
            },
        ));
        subs.push(
            cx.subscribe(&settings_search_input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        );
        subs.push(subscribe_input_submit(
            &wallhaven_key_input,
            Self::save_wallhaven_key,
            cx,
        ));
        subs.push(subscribe_input_submit(
            &pexels_key_input,
            Self::save_pexels_key,
            cx,
        ));
        subs.push(subscribe_input_submit(
            &unsplash_key_input,
            Self::save_unsplash_key,
            cx,
        ));
        subs.push(subscribe_input_submit(
            &light_kw_input,
            Self::save_theme_keywords,
            cx,
        ));
        subs.push(subscribe_input_submit(
            &dark_kw_input,
            Self::save_theme_keywords,
            cx,
        ));
        subs.push(subscribe_input_submit(
            &local_folder_input,
            Self::add_local_folder_from_input,
            cx,
        ));
        subs.push(cx.subscribe(
            &proxy_url_input,
            |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.proxy_url_error = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.save_proxy_settings(cx),
                _ => {}
            },
        ));
        subs.push(cx.subscribe(
            &rotation_interval_select,
            |this, _, event: &SelectEvent<Vec<RotationIntervalOption>>, cx| {
                if let SelectEvent::Confirm(Some(interval)) = event {
                    this.set_rotation_interval(*interval, cx);
                }
            },
        ));
        subs.push(cx.subscribe(
            &rotation_source_select,
            |this, _, event: &SelectEvent<Vec<RotationSourceOption>>, cx| {
                if let SelectEvent::Confirm(Some(source)) = event {
                    this.set_rotation_source(*source, cx);
                }
            },
        ));
        subs.push(subscribe_cache_slider(
            &thumb_limit_slider,
            MIN_THUMB_CACHE_MB,
            MAX_THUMB_CACHE_MB,
            |this, mb| this.pending_thumb_limit_mb = Some(mb),
            cx,
        ));
        subs.push(subscribe_cache_slider(
            &original_limit_slider,
            MIN_ORIGINAL_CACHE_MB,
            MAX_ORIGINAL_CACHE_MB,
            |this, mb| this.pending_original_limit_mb = Some(mb),
            cx,
        ));

        ensure_keybindings(cx);
        let preview_cache = L1ImageCache::with_limits(DEFAULT_L1_LIMIT_BYTES, 1, cx);
        let main_focus = cx.focus_handle();
        main_focus.focus(window, cx);
        let preview_focus = cx.focus_handle().tab_stop(true);
        let monitor_picker_focus = cx.focus_handle().tab_stop(true);
        let filter_focus = cx.focus_handle();
        let toast_focus = cx.focus_handle().tab_stop(false);

        let cached_flags = service
            .gallery_state_flags_if_changed(0)
            .unwrap_or_default();
        let (archive_year, archive_month) = current_year_month();
        let cached_paths = service.paths();
        let mut view = Self {
            service,
            command_tx,
            l1_cache,
            preview_cache,
            focus: WindowFocusState {
                main: main_focus,
                preview: preview_focus,
                monitor_picker: monitor_picker_focus,
                filter: filter_focus,
                preview_previous: None,
                picker_previous: None,
                pending_picker: false,
                pending_restore_picker: false,
                pending_restore_preview: false,
            },
            scroll_handles: HashMap::new(),
            active_tab: NavTab::Bing,
            settings_category: SettingsCategory::Appearance,
            sidebar_collapsed: false,
            proxy_mode_selection: cfg.proxy_mode,
            proxy_url_error: None,
            folder_picker_open: false,
            tab_filters: TabFilterState::default(),
            filter_popover_open: false,
            search_suggest_open: false,
            search_terms: HashMap::new(),
            pending_search_sync: None,
            local_filter_seq: 0,
            archive_year,
            archive_month,
            archive_picker: None,
            pages: HashMap::new(),
            pagination: HashMap::new(),
            tab_load_seq: HashMap::new(),
            pages_rev: 1,
            filter_rev: 1,
            cached_flags,
            cached_config_rev,
            cached_config: Rc::new(cfg),
            cached_paths,
            cached_sidebar_rev,
            cached_sidebar_summary,
            cached_blacklist_rev,
            cached_blacklist,
            cached_visible: None,
            row_sizes_cache: None,
            thumb_paths: HashMap::new(),
            thumb_paths_order: VecDeque::new(),
            thumb_in_flight: HashSet::new(),
            thumb_failed: HashSet::new(),
            thumb_failed_order: VecDeque::new(),
            downloads_in_flight: HashSet::new(),
            cache_clearing: false,
            pending_gpu_cache_clear: false,
            pending_thumb_limit_mb: None,
            pending_original_limit_mb: None,
            cache_limit_save_task: None,
            local_filter_task: None,
            preview_task: None,
            cache_stats_seq: 0,
            banner: None,
            banner_seq: 0,
            banner_enter_id: SharedString::from("banner-enter-0"),
            toast: ToastControllerState {
                focus: toast_focus,
                items: toast::new_toast_manager(),
                stack_state: gpui_kit::base::ToastStackState::default(),
                seq: 0,
                clock_interval: None,
                clock_task: None,
            },
            hovered_card_id: None,
            open_card_menu: None,
            card_menu_sub: None,
            preview: None,
            preview_request_id: 0,
            apply_seq: Arc::new(AtomicU64::new(0)),
            monitor_picker_item: None,
            cache_stats,
            controls: WindowControls {
                search_input,
                settings_search_input,
                wallhaven_key_input,
                pexels_key_input,
                unsplash_key_input,
                light_kw_input,
                dark_kw_input,
                local_folder_input,
                proxy_url_input,
                rotation_interval_select,
                rotation_source_select,
                thumb_limit_slider,
                original_limit_slider,
            },
            _subscriptions: subs,
        };

        view.load_tab(NavTab::Bing, 1, false, cx);
        view.refresh_cache_stats(cx);
        if view.service.is_storage_read_only_degraded() {
            view.set_banner(
                BannerKind::Warning,
                "配置或状态文件此前读取失败，已进入只读保护模式以避免覆盖原文件；请检查文件权限后重启",
                false,
            );
        }
        view
    }

    pub(super) fn set_banner(
        &mut self,
        kind: BannerKind,
        text: impl Into<SharedString>,
        show_network_actions: bool,
    ) {
        self.banner_seq = self.banner_seq.wrapping_add(1);
        self.banner_enter_id = SharedString::from(format!("banner-enter-{}", self.banner_seq));
        self.banner = Some(BannerMessage {
            kind,
            text: text.into(),
            show_network_actions,
        });
    }

    pub(super) fn clear_banner(&mut self) {
        self.banner = None;
    }

    pub fn sync_from_shared(&mut self, banner: Option<BannerMessage>, cx: &mut Context<Self>) {
        if let Some(b) = banner {
            if b.kind == BannerKind::Info && !b.show_network_actions {
                self.push_toast(toast::ToastKind::Info, b.text, Some("tray"), cx);
            } else {
                self.set_banner(b.kind, b.text, b.show_network_actions);
            }
        }
        self.refresh_cache_stats(cx);
        cx.notify();
    }

    pub fn hovered_card_id(&self) -> Option<&str> {
        self.hovered_card_id.as_deref()
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_gpu_cache_clear {
            self.pending_gpu_cache_clear = false;
            self.l1_cache.update(cx, |c, cx| {
                let _ = c.clear_all(Some(window), cx);
            });
            self.preview_cache.update(cx, |c, cx| {
                let _ = c.clear_all(Some(window), cx);
            });
        }
        if let Some(pending) = self.pending_search_sync.take() {
            let input = self.controls.search_input.clone();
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
        if self.focus.pending_picker && self.monitor_picker_item.is_some() {
            self.focus.pending_picker = false;
            if self.focus.picker_previous.is_none() {
                self.focus.picker_previous = window.focused(cx);
            }
            self.focus.monitor_picker.focus(window, cx);
        }
        if self.focus.pending_restore_picker {
            self.focus.pending_restore_picker = false;
            if let Some(prev) = self.focus.picker_previous.take() {
                prev.focus(window, cx);
            }
        }
        if self.focus.pending_restore_preview {
            self.focus.pending_restore_preview = false;
            if let Some(prev) = self.focus.preview_previous.take() {
                prev.focus(window, cx);
            }
        }
        self.refresh_gallery_flags();
        self.refresh_cached_config();
        self.refresh_sidebar_summary();
        self.refresh_blacklist_cache();
        let config = self.config_snapshot();
        let backdrop = config.backdrop_mode;
        let is_dark = resolve_is_dark(config.theme_mode);
        let is_maximized = window.is_maximized();
        let tokens = fluent_tokens_from_theme(cx.theme());
        let frame_bg = root_bg_with_backdrop(tokens.sidebar, backdrop);
        let panel_bg = panel_bg_with_backdrop(tokens.canvas, backdrop);
        let fg = tokens.text;
        let monitors = (self.active_tab != NavTab::Settings || self.monitor_picker_item.is_some())
            .then(|| self.monitors_snapshot());

        let body = if self.active_tab == NavTab::Settings {
            render_settings(self, &config, window, tokens, cx)
        } else {
            render_gallery(
                self,
                &config,
                monitors.as_deref().unwrap_or(&[]),
                is_maximized,
                window,
                tokens,
                cx,
            )
        };
        let preview_pos = if self.preview.is_some() {
            self.preview_position()
        } else {
            None
        };
        let banner = self.banner.as_ref();
        let preview = self.preview.as_ref();
        let picker_item = self.monitor_picker_item.as_ref();

        let mut panel = div()
            .relative()
            .size_full()
            .bg(panel_bg)
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(!is_maximized, |d| {
                d.rounded(rem_px(RADIUS_LG_PX))
                    .border_1()
                    .border_color(tokens.border)
            })
            .child(self.render_topbar(is_dark, is_maximized, window, tokens, cx));

        if let Some(chips) = render_active_filter_chips(self, tokens, cx) {
            panel = panel.child(chips);
        }

        if let Some(b) = banner {
            panel = panel.child(
                gpui_kit::base::animation::EffectTransition::new(
                    crate::views::primitives::MOTION_BANNER_ENTER,
                )
                .fade(0.15, 1.0)
                .slide_y(
                    gpui_kit::px(-6.0 * crate::views::primitives::rem_scale(window)),
                    gpui_kit::px(0.0),
                )
                .apply(
                    div()
                        .mx_4()
                        .mt_1()
                        .relative()
                        .child(self.render_banner(b, cx)),
                    self.banner_enter_id.clone(),
                ),
            );
        }

        panel = panel.child(body);

        if self.active_tab == NavTab::Bing
            && let Some(kind) = self.archive_picker
        {
            panel = panel.child(self.render_archive_picker(kind, window, tokens, cx));
        }

        if self.search_suggest_open
            && let Some(suggest) = render_search_suggestions(self, window, tokens, cx)
        {
            panel = panel.child(suggest);
        }

        if self.filter_popover_open && self.active_tab.supports_filter() {
            panel = panel.child(render_filter_popover(self, &config, window, tokens, cx));
        }

        let panel_wrap = div()
            .flex_1()
            .h_full()
            .min_w_0()
            .when(!is_maximized, |d| {
                d.py(crate::views::primitives::rem_px(8.0))
                    .pr(crate::views::primitives::rem_px(8.0))
                    .pl(if self.sidebar_collapsed {
                        crate::views::primitives::rem_px(8.0)
                    } else {
                        crate::views::primitives::rem_px(0.0)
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
            .track_focus(&self.focus.main)
            .key_context(MAIN_WINDOW_CONTEXT)
            .on_action(cx.listener(Self::on_action_dismiss_overlay))
            .on_action(cx.listener(Self::on_action_prev_preview))
            .on_action(cx.listener(Self::on_action_next_preview))
            .on_action(cx.listener(Self::on_action_focus_search))
            .on_action(cx.listener(Self::on_action_focus_settings_search));

        if !self.sidebar_collapsed {
            root = root.child(self.render_sidebar(backdrop, tokens, cx));
        }

        root = root.child(panel_wrap);

        if let Some(preview_state) = preview {
            root = root.child(render_preview_overlay(
                self,
                preview_state,
                preview_pos,
                window,
                cx,
            ));
        }

        if let Some(item) = picker_item {
            root = root.child(render_monitor_picker(
                item,
                monitors.as_deref().unwrap_or(&[]),
                &self.focus.monitor_picker,
                window,
                cx,
            ));
        }

        if let Some(toast_stack) = self.render_toasts(window, tokens, cx) {
            root = root.child(toast_stack);
        }

        root
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    use app_core::{DiskCache, FeedGateway, FeedPage, FeedQuery, NetRuntime, ProxyConfig};
    use app_domain::{
        AppConfig, AppError, AppPaths, AppState, ConfigRepository, FeedSource, LockScreenOutcome,
        MonitorInfo, StateRepository, SystemActions, WallpaperFit, WallpaperPlatform,
        WallpaperTarget,
    };
    use gpui_kit::{Bounds, TestAppContext, WindowBounds, WindowOptions, px, size};

    use super::*;

    struct MemConfigRepo(AppConfig);
    impl ConfigRepository for MemConfigRepo {
        fn load(&self) -> AppConfig {
            self.0.clone()
        }
        fn save(&self, _config: &AppConfig) -> Result<(), AppError> {
            Ok(())
        }
    }

    struct MemStateRepo(AppState);
    impl StateRepository for MemStateRepo {
        fn load(&self) -> AppState {
            self.0.clone()
        }
        fn save(&self, _state: &AppState) -> Result<(), AppError> {
            Ok(())
        }
    }

    struct StubBackend;
    impl FeedGateway for StubBackend {
        fn fetch(&self, _source: FeedSource, _query: &FeedQuery) -> Result<FeedPage, AppError> {
            Ok(FeedPage {
                items: Vec::new(),
                page: 1,
                has_more: false,
                from_cache: false,
            })
        }
        fn set_local_folders(&self, _folders: Vec<PathBuf>) {}
        fn clear_caches(&self) {}
        fn reload_proxy(&self, _proxy: &ProxyConfig) -> Result<(), AppError> {
            Ok(())
        }
        fn on_wallpaper_applied(&self, _item: &WallpaperItem, _config: &AppConfig) {}
    }

    impl WallpaperPlatform for StubBackend {
        fn list_monitors(&self) -> Result<Vec<MonitorInfo>, AppError> {
            Ok(vec![MonitorInfo {
                id: "mon-1".into(),
                index: 1,
                width: 1920,
                height: 1080,
                left: 0,
                top: 0,
                is_primary: true,
            }])
        }
        fn is_user_busy_fullscreen(&self) -> Result<bool, AppError> {
            Ok(false)
        }
        fn apply_wallpaper(
            &self,
            _target: WallpaperTarget,
            _path: &Path,
            _fit: WallpaperFit,
        ) -> Result<(), AppError> {
            Ok(())
        }
        fn apply_lock_screen(&self, _path: &Path) -> Result<LockScreenOutcome, AppError> {
            Ok(LockScreenOutcome::default())
        }
    }

    impl SystemActions for StubBackend {
        fn apply_autostart(&self, _enabled: bool) -> Result<(), AppError> {
            Ok(())
        }
        fn open_logs_dir(&self, _logs_dir: &Path) -> Result<(), AppError> {
            Ok(())
        }
        fn open_dir(&self, _dir: &Path) -> Result<(), AppError> {
            Ok(())
        }
        fn reveal_file(&self, _path: &Path) -> Result<(), AppError> {
            Ok(())
        }
        fn open_external_url(&self, _url: &str) -> Result<(), AppError> {
            Ok(())
        }
        fn pick_folder(&self, _owner_hwnd: Option<isize>) -> Result<Option<PathBuf>, AppError> {
            Ok(None)
        }
    }

    #[gpui_kit::test]
    async fn api_key_inputs_default_to_masked(cx: &mut TestAppContext) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("walldeck_mw_masked_{nanos}"));
        let paths = AppPaths::from_roots(root.join("roaming"), root.join("local"));
        paths.ensure_dirs().unwrap();
        let cfg = AppConfig {
            wallhaven_api_key: "wh-secret".into(),
            pexels_api_key: "px-secret".into(),
            unsplash_access_key: "us-secret".into(),
            ..AppConfig::default()
        };
        let net = NetRuntime::spawn(&ProxyConfig::default()).unwrap();
        let disk_cache = DiskCache::new(paths.thumbs_dir.clone(), paths.wallpapers_dir.clone());
        let stub = Arc::new(StubBackend);
        let service = Arc::new(
            ApplicationService::new_with_feed_gateway(
                paths,
                Arc::new(MemConfigRepo(cfg)),
                Arc::new(MemStateRepo(AppState::default())),
                stub.clone(),
                stub.clone(),
                stub,
                net,
                disk_cache,
            )
            .unwrap(),
        );

        cx.update(gpui_kit::init);
        let (_handle, view) = cx
            .update(|cx| {
                let cache = L1ImageCache::new(DEFAULT_L1_LIMIT_BYTES, cx);
                gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            Default::default(),
                            size(px(1200.), px(760.)),
                        ))),
                        ..Default::default()
                    },
                    cx,
                    move |window, cx| {
                        cx.new(|cx| MainWindow::new(service, cache, None, window, cx))
                    },
                )
            })
            .await
            .expect("open test window");

        cx.update(|cx| {
            let v = view.read(cx);
            assert!(
                v.controls
                    .wallhaven_key_input
                    .read(cx)
                    .presentation()
                    .is_masked()
            );
            assert!(
                v.controls
                    .pexels_key_input
                    .read(cx)
                    .presentation()
                    .is_masked()
            );
            assert!(
                v.controls
                    .unsplash_key_input
                    .read(cx)
                    .presentation()
                    .is_masked()
            );
        });

        let _ = std::fs::remove_dir_all(&root);
    }
}
