use std::collections::HashSet;

use app_core::FeedQuery;
use app_core::WallpaperItem;
use app_core::extract_ohr_id;
use app_domain::FeedSource;
use gpui_kit::App;
use gpui_kit::Context;

use crate::download::save_download_copy;

use super::BannerKind;
use super::MainWindow;
use super::NavTab;
use super::toast::ToastKind;

const MAX_CONCURRENT_THUMBS: usize = 6;

impl MainWindow {
    pub(super) fn build_query(
        &self,
        tab: NavTab,
        page: u32,
        ym_override: Option<(i32, u32)>,
        _cx: &App,
    ) -> FeedQuery {
        let cfg = self.config_snapshot();
        let monitors = self.monitors_snapshot();
        let primary = monitors.iter().find(|m| m.is_primary).or(monitors.first());
        let f = &self.tab_filters;
        let mut query = FeedQuery {
            keyword: self.search_terms.get(&tab).cloned().unwrap_or_default(),
            page: page.max(1),
            sorting: self.wallhaven_sorting,
            konachan_sorting: self.konachan_sorting,
            purity: if cfg.wallhaven_api_key.trim().is_empty() {
                "100".to_string()
            } else {
                cfg.wallhaven_purity
            },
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

    pub(super) fn load_tab_with_ym(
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
            self.clear_banner();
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
                        if append && let Some(page_state) = view.pages.get_mut(&tab) {
                            let existing = &mut page_state.items;
                            let mut seen: HashSet<String> = if tab == NavTab::Bing {
                                existing
                                    .iter()
                                    .map(|i| {
                                        extract_ohr_id(&i.full_url).unwrap_or(&i.key).to_string()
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
                                page_state.page = feed.page;
                            }
                            page_state.has_more = feed.has_more;
                        } else {
                            view.pages.insert(
                                tab,
                                super::FeedTabPage {
                                    items: feed.items,
                                    page: feed.page,
                                    has_more: feed.has_more,
                                },
                            );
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
                            view.set_banner(
                                BannerKind::Error,
                                err.user_message(),
                                err.is_network_or_proxy()
                                    || err.is_rate_limited()
                                    || (tab != NavTab::Local
                                        && !matches!(err, app_core::CoreError::ApiKeyRequired(_))),
                            );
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
        let limit_bytes = self.config_snapshot().thumb_cache_limit_bytes();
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
                        view.record_thumb_path(key, path);
                    }
                    Err(err) => {
                        tracing::debug!(key = %key, error = %err, "thumbnail load failed");
                        view.record_thumb_failed(key);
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
        let original_limit_bytes = snapshot.config.original_cache_limit_bytes();
        let protected_paths = snapshot.state.protected_paths();
        let service = self.service.clone();
        let toast_key = format!("download-{key}");
        self.push_toast(
            ToastKind::Progress,
            format!("正在下载图片：{}…", item.title),
            Some(&toast_key),
            cx,
        );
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
                match result {
                    Ok(path) => view.push_toast(
                        ToastKind::Success,
                        format!("图片已下载到：{}", path.display()),
                        Some(&toast_key),
                        cx,
                    ),
                    Err(error) => {
                        view.dismiss_toast(&toast_key, cx);
                        view.set_banner(
                            BannerKind::Error,
                            format!("图片下载失败：{}", error.user_message()),
                            error.is_network_or_proxy(),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
