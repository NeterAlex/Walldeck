use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use app_core::BING_ARCHIVE_MIN_YM;
use app_core::WallpaperItem;
use app_core::clamp_year_month;
use app_core::shift_year_month;
use app_domain::AppConfig;
use app_domain::AppPaths;
use app_domain::AspectFilter;
use app_domain::CollectionSortMode;
use app_domain::ColorSwatch;
use app_domain::LocalSortMode;
use app_domain::MonitorInfo;
use app_domain::OrientationFilter;
use app_domain::ResolutionTier;
use app_domain::UnsplashOrder;
use app_domain::WallhavenTopRange;
use app_domain::current_year_month;
use gpui_kit::App;
use gpui_kit::Context;
use gpui_kit::DismissEvent;
use gpui_kit::Entity;
use gpui_kit::Focusable as _;
use gpui_kit::SharedString;
use gpui_kit::Window;
use gpui_kit::base::VirtualListScrollHandle;
use gpui_kit::component::menu::PopupMenu;

use crate::views::filters::CollectionSourceFilter;
use crate::views::filters::FilterChipKind;
use crate::views::primitives::provider_label;
use crate::views::settings::SettingsCategory;

use super::BannerKind;
use super::DisplayWallpaper;
use super::MainWindow;
use super::NavTab;
use super::VisibleItemsCache;

const MAX_THUMB_PATHS: usize = 512;
const MAX_THUMB_FAILED: usize = 256;

impl MainWindow {
    pub(crate) fn config_snapshot(&self) -> Rc<AppConfig> {
        Rc::clone(&self.cached_config)
    }

    pub(crate) fn refresh_cached_config(&mut self) {
        if let Some((rev, cfg)) = self.service.config_if_changed(self.cached_config_rev) {
            self.cached_config_rev = rev;
            self.cached_config = Rc::new(cfg);
        }
    }

    pub(crate) fn refresh_sidebar_summary(&mut self) {
        if let Some((rev, summary)) = self
            .service
            .sidebar_summary_if_changed(self.cached_sidebar_rev)
        {
            self.cached_sidebar_rev = rev;
            self.cached_sidebar_summary = summary;
        }
    }

    pub(crate) fn refresh_blacklist_cache(&mut self) {
        if let Some((rev, keys)) = self
            .service
            .sorted_blacklist_if_changed(self.cached_blacklist_rev)
        {
            self.cached_blacklist_rev = rev;
            self.cached_blacklist = keys;
        }
    }

    pub(crate) fn paths_snapshot(&self) -> &AppPaths {
        &self.cached_paths
    }

    pub(crate) fn logs_dir(&self) -> &std::path::Path {
        &self.cached_paths.logs_dir
    }

    pub(crate) fn monitors_snapshot(&self) -> Vec<MonitorInfo> {
        self.service.monitors()
    }

    pub(crate) fn target_card_aspect(&self, monitors: &[MonitorInfo]) -> f32 {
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

    pub(crate) fn record_thumb_path(&mut self, key: String, path: PathBuf) {
        match self.thumb_paths.entry(key) {
            std::collections::hash_map::Entry::Occupied(mut occupied) => {
                occupied.insert(path);
            }
            std::collections::hash_map::Entry::Vacant(vacant) => {
                self.thumb_paths_order.push_back(vacant.key().clone());
                vacant.insert(path);
            }
        }
        let max_attempts = self.thumb_paths_order.len();
        let mut attempts = 0;
        while self.thumb_paths.len() > MAX_THUMB_PATHS && attempts < max_attempts {
            attempts += 1;
            let Some(oldest) = self.thumb_paths_order.pop_front() else {
                break;
            };
            if self.is_current(&oldest) || self.is_lock_screen(&oldest) {
                self.thumb_paths_order.push_back(oldest);
                continue;
            }
            self.thumb_paths.remove(&oldest);
        }
    }

    pub(crate) fn record_thumb_failed(&mut self, key: String) {
        if self.thumb_failed.insert(key.clone()) {
            self.thumb_failed_order.push_back(key);
        }
        while self.thumb_failed.len() > MAX_THUMB_FAILED {
            let Some(oldest) = self.thumb_failed_order.pop_front() else {
                break;
            };
            self.thumb_failed.remove(&oldest);
        }
    }

    pub(crate) fn clear_thumb_failed(&mut self) {
        self.thumb_failed.clear();
        self.thumb_failed_order.clear();
    }

    pub(crate) fn clear_thumb_caches(&mut self) {
        self.thumb_paths.clear();
        self.thumb_paths_order.clear();
        self.clear_thumb_failed();
    }

    pub(crate) fn is_downloading(&self, key: &str) -> bool {
        self.downloads_in_flight.contains(key)
    }

    pub(crate) fn is_loading_initial(&self, tab: NavTab) -> bool {
        self.pagination.get(&tab).is_some_and(|p| p.loading_initial)
    }

    pub(crate) fn is_loading_more(&self, tab: NavTab) -> bool {
        self.pagination.get(&tab).is_some_and(|p| p.loading_more)
    }

    pub(crate) fn load_more_error(&self, tab: NavTab) -> Option<SharedString> {
        self.pagination
            .get(&tab)
            .and_then(|p| p.load_more_error.clone())
    }

    pub(crate) fn bing_next_archive_ym(&self) -> Option<(i32, u32)> {
        if !self
            .search_terms
            .get(&NavTab::Bing)
            .is_none_or(|s| s.trim().is_empty())
        {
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
        self.pages.get(&tab).is_some_and(|page| page.has_more)
    }

    pub(crate) fn active_search_term(&self) -> &str {
        self.search_terms
            .get(&self.active_tab)
            .map(String::as_str)
            .unwrap_or("")
    }

    pub(crate) fn visible_items_rc(&mut self) -> Rc<Vec<DisplayWallpaper>> {
        self.refresh_gallery_flags();
        self.visible_items_cached()
    }

    pub(crate) fn visible_items_cached(&mut self) -> Rc<Vec<DisplayWallpaper>> {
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

    pub(super) fn compute_visible_items(&self, tab: NavTab, query: &str) -> Vec<DisplayWallpaper> {
        let items: Vec<WallpaperItem> = match tab {
            NavTab::Favorites | NavTab::History => {
                let Some(col) = self.tab_filters.collection(tab) else {
                    return Vec::new();
                };
                let (min_w, min_h) = col.resolution.min_dims(None);
                let query_lower = query.trim().to_lowercase();
                let terms: Vec<&str> = query_lower.split_whitespace().collect();
                let mut entries = self.service.collection_entries(tab == NavTab::Favorites);
                entries.retain(|entry| {
                    if !col.source.matches(&entry.provider_id) {
                        return false;
                    }
                    if !OrientationFilter::Any.matches_min_dims(
                        entry.width,
                        entry.height,
                        min_w,
                        min_h,
                    ) {
                        return false;
                    }
                    if !terms.is_empty() {
                        let title_lower = entry.title.to_lowercase();
                        let author_lower = entry.author_name.as_deref().map(str::to_lowercase);
                        let provider = entry.provider_id.as_str();
                        let matched = terms.iter().all(|term| {
                            title_lower.contains(term)
                                || author_lower
                                    .as_deref()
                                    .is_some_and(|author| author.contains(term))
                                || provider.contains(term)
                        });
                        if !matched {
                            return false;
                        }
                    }
                    true
                });
                if col.sort == CollectionSortMode::Resolution {
                    entries.sort_by(|a, b| {
                        let area_a = u64::from(a.width) * u64::from(a.height);
                        let area_b = u64::from(b.width) * u64::from(b.height);
                        area_b.cmp(&area_a)
                    });
                }
                entries.iter().map(WallpaperItem::from_entry).collect()
            }
            NavTab::Settings => Vec::new(),
            feed_tab => self
                .pages
                .get(&feed_tab)
                .map(|page| {
                    page.items
                        .iter()
                        .filter(|i| !self.cached_flags.blacklist_keys.contains(&i.key))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default(),
        };
        items
            .into_iter()
            .enumerate()
            .map(|(idx, item)| {
                let key: SharedString = item.key.clone().into();
                let id_key: SharedString = if tab == NavTab::History {
                    format!("hist-{idx}-{key}").into()
                } else {
                    key.clone()
                };
                let card_id = SharedString::from(format!("card-{id_key}"));
                let focus_id = SharedString::from(format!("card-focus-{id_key}"));
                let apply_id = SharedString::from(format!("apply-{id_key}"));
                let menu_id = SharedString::from(format!("menu-{id_key}"));
                let menu_popover_id = SharedString::from(format!("menu-popover-{id_key}"));
                let menu_wrap_id = SharedString::from(format!("menu-wrap-{id_key}"));
                let thumb_fade_id = SharedString::from(format!("thumb-fade-{id_key}"));
                let thumb_failed_id = SharedString::from(format!("thumb-failed-{id_key}"));
                let attr_id = SharedString::from(format!("attr-{id_key}"));
                let title = item.title.clone().into();
                let dims = item.dimensions_label().into();
                let badge = match item.resolution_badge() {
                    "UWQHD" => "超宽",
                    "HD" => "",
                    resolution => resolution,
                };
                let attribution = item.author_name.as_deref().map(|author| {
                    let provider = provider_label(&item.provider_id);
                    format!("{author} · {provider}").into()
                });
                let source_url = crate::views::primitives::wallpaper_source_url(
                    &item.page_url,
                    item.author_url.as_deref(),
                )
                .map(|url| SharedString::from(url.to_string()));
                DisplayWallpaper {
                    item: Rc::new(item),
                    key,
                    id_key,
                    card_id,
                    focus_id,
                    apply_id,
                    menu_id,
                    menu_popover_id,
                    menu_wrap_id,
                    thumb_fade_id,
                    thumb_failed_id,
                    attr_id,
                    title,
                    dims,
                    badge,
                    attribution,
                    source_url,
                }
            })
            .collect()
    }

    pub(super) fn invalidate_tab_pages(&mut self, tab: NavTab) {
        self.pages.remove(&tab);
        self.pagination.remove(&tab);
        self.pages_rev = self.pages_rev.wrapping_add(1);
    }

    pub(crate) fn open_card_menu(
        &mut self,
        id_key: SharedString,
        menu: Entity<PopupMenu>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sub = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.close_card_menu(cx);
        });
        menu.focus_handle(cx).focus(window, cx);
        self.open_card_menu = Some((id_key, menu));
        self.card_menu_sub = Some(sub);
        cx.notify();
    }

    pub(crate) fn close_card_menu(&mut self, cx: &mut Context<Self>) {
        if self.open_card_menu.take().is_some() {
            self.card_menu_sub = None;
            cx.notify();
        }
    }

    pub(super) fn set_input_value(
        &self,
        input: &Entity<gpui_kit::component::input::InputState>,
        value: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = value.into();
        input.update(cx, |state, cx| {
            state.set_value(value, window, cx);
        });
    }

    pub(super) fn prepare_tab_activation(
        &mut self,
        tab: NavTab,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> String {
        let prev = self.active_tab;
        if prev != NavTab::Settings && self.pending_search_sync.is_none() {
            let cur = self.controls.search_input.read(cx).value().to_string();
            self.search_terms.insert(prev, cur);
        }
        self.active_tab = tab;
        self.hovered_card_id = None;
        self.open_card_menu = None;
        self.card_menu_sub = None;
        self.monitor_picker_item = None;
        self.focus.picker_previous = None;
        self.focus.pending_picker = false;
        self.focus.pending_restore_picker = false;
        self.archive_picker = None;
        self.filter_popover_open = false;
        self.search_suggest_open = false;
        self.focus.preview_previous = None;
        self.close_preview(window, cx);
        self.focus.pending_restore_preview = false;
        self.search_terms.get(&tab).cloned().unwrap_or_default()
    }

    fn activate_tab(&mut self, tab: NavTab, window: Option<&mut Window>, cx: &mut Context<Self>) {
        match window {
            Some(win) => {
                let term = self.prepare_tab_activation(tab, Some(win), cx);
                self.pending_search_sync = None;
                self.controls.search_input.update(cx, |input, cx| {
                    input.set_placeholder(tab.search_placeholder(), win, cx);
                    if input.value().as_ref() != term.as_str() {
                        input.set_value(term, win, cx);
                    }
                });
            }
            None => {
                let term = self.prepare_tab_activation(tab, None, cx);
                self.pending_search_sync = Some(term);
            }
        }
        if tab == NavTab::Settings {
            self.refresh_cache_stats(cx);
        } else if tab.is_feed() && !self.pages.contains_key(&tab) {
            self.load_tab(tab, 1, false, cx);
            return;
        }
        cx.notify();
    }

    pub fn switch_tab(&mut self, tab: NavTab, cx: &mut Context<Self>) {
        self.activate_tab(tab, None, cx);
    }

    pub(crate) fn switch_tab_with_window(
        &mut self,
        tab: NavTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.activate_tab(tab, Some(window), cx);
    }

    pub(crate) fn refresh_cache_stats(&mut self, cx: &mut Context<Self>) {
        self.cache_stats_seq = self.cache_stats_seq.wrapping_add(1);
        let seq = self.cache_stats_seq;
        let service = self.service.clone();
        cx.spawn(async move |this, cx| {
            let stats = cx
                .background_executor()
                .spawn(async move { service.cache_stats() })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.cache_stats_seq == seq {
                    view.cache_stats = stats;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn schedule_local_feed_filter(&mut self, cx: &mut Context<Self>) {
        self.local_filter_seq = self.local_filter_seq.wrapping_add(1);
        let seq = self.local_filter_seq;
        let tab = self.active_tab;
        self.local_filter_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.local_filter_seq == seq && view.active_tab == tab {
                    view.load_tab(tab, 1, false, cx);
                }
            });
        }));
    }

    pub(super) fn submit_search_term(&mut self, trimmed: String, cx: &mut Context<Self>) {
        self.search_suggest_open = false;
        self.search_terms.insert(self.active_tab, trimmed.clone());
        if self.active_tab.is_feed()
            && !trimmed.is_empty()
            && let Err(error) = self.service.push_recent_search(&trimmed)
        {
            tracing::warn!(%error, "failed to persist recent search");
        }
        self.reload_active_tab(cx);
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
        self.set_input_value(&self.controls.search_input, trimmed.clone(), window, cx);
        self.submit_search_term(trimmed, cx);
    }

    pub(crate) fn remove_recent_search(&mut self, term: &str, cx: &mut Context<Self>) {
        if let Err(error) = self.service.remove_recent_search(term) {
            tracing::warn!(%error, "failed to remove recent search");
        }
        let is_online = self.active_tab.is_online_tag_feed();
        if !is_online && !self.service.has_recent_searches() {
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

    pub(crate) fn clear_search_and_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.active_tab;
        self.search_terms.remove(&tab);
        self.tab_filters.reset_tab(tab);
        self.filter_rev = self.filter_rev.wrapping_add(1);
        self.set_input_value(&self.controls.search_input, "", window, cx);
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
            NavTab::Favorites | NavTab::History => {
                if let Some(col) = self.tab_filters.collection_mut(tab) {
                    col.resolution = tier;
                }
            }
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
        let next = self.tab_filters.wh_categories ^ (1u8 << bit);
        if next == 0 {
            self.set_banner(
                BannerKind::Warning,
                "Wallhaven 分类至少需要保留 1 项",
                false,
            );
            cx.notify();
            return;
        }
        self.tab_filters.wh_categories = next;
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
        let Some(col) = self.tab_filters.collection_mut(tab) else {
            return;
        };
        col.source = source;
        self.filter_rev = self.filter_rev.wrapping_add(1);
        cx.notify();
    }

    pub(crate) fn set_collection_sort_mode(
        &mut self,
        tab: NavTab,
        sort: CollectionSortMode,
        cx: &mut Context<Self>,
    ) {
        let Some(col) = self.tab_filters.collection_mut(tab) else {
            return;
        };
        col.sort = sort;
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
        let _ = self.prepare_tab_activation(NavTab::Settings, Some(window), cx);
        self.settings_category = category;
        self.set_input_value(&self.controls.settings_search_input, "", window, cx);
        if category == SettingsCategory::Storage {
            self.refresh_cache_stats(cx);
        }
        cx.notify();
    }

    pub fn set_settings_search_query(
        &mut self,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_input_value(
            &self.controls.settings_search_input,
            query.to_string(),
            window,
            cx,
        );
        cx.notify();
    }

    pub fn set_wallhaven_key_input(
        &mut self,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_input_value(
            &self.controls.wallhaven_key_input,
            value.to_string(),
            window,
            cx,
        );
        cx.notify();
    }

    pub fn set_proxy_url_input(
        &mut self,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_input_value(
            &self.controls.proxy_url_input,
            value.to_string(),
            window,
            cx,
        );
        // InputState::set_value suppresses InputEvent::Change, so clear stale validation here.
        self.proxy_url_error = None;
        cx.notify();
    }

    pub fn reload_active_tab(&mut self, cx: &mut Context<Self>) {
        self.clear_thumb_failed();
        if self.active_tab.is_feed() {
            self.load_tab(self.active_tab, 1, false, cx);
        } else {
            cx.notify();
        }
    }

    pub(crate) fn load_next_page_for(&mut self, tab: NavTab, cx: &mut Context<Self>) {
        let state = self.pagination.entry(tab).or_default();
        if state.loading_initial || state.loading_more {
            return;
        }
        if tab == NavTab::Bing {
            let Some(prev_ym) = self.bing_next_archive_ym() else {
                if let Some(page_state) = self.pages.get_mut(&NavTab::Bing) {
                    page_state.has_more = false;
                }
                return;
            };
            self.load_tab_with_ym(NavTab::Bing, 1, true, Some(prev_ym), cx);
            return;
        }
        if let Some(page_state) = self.pages.get(&tab)
            && page_state.has_more
        {
            self.load_tab_with_ym(tab, page_state.page + 1, true, None, cx);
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
        let entity = cx.entity();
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

    pub(crate) fn set_archive_year_month(&mut self, year: i32, month: u32, cx: &mut Context<Self>) {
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
}
