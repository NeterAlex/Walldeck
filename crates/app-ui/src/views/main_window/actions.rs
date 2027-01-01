use std::sync::atomic::Ordering;
use std::time::Duration;

use app_core::WallpaperItem;
use app_domain::WallpaperTarget;
use app_domain::now_epoch_secs;
use gpui_kit::Context;
use gpui_kit::Focusable as _;
use gpui_kit::Window;

use crate::app_shell::AppCommand;

use super::BannerKind;
use super::DismissOverlay;
use super::FocusSearch;
use super::FocusSettingsSearch;
use super::MainWindow;
use super::NavTab;
use super::NextPreview;
use super::PrevPreview;
use super::PreviewState;
use super::toast::ToastKind;

const PREVIEW_FETCH_DEBOUNCE: Duration = Duration::from_millis(150);

impl MainWindow {
    pub fn on_click_apply_item(&mut self, item: WallpaperItem, cx: &mut Context<Self>) {
        let monitors = self.monitors_snapshot();
        if monitors.len() > 1 {
            self.monitor_picker_item = Some(item);
            self.pending_picker_focus = true;
            self.pending_restore_picker_focus = false;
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
        self.pending_picker_focus = false;
        self.pending_restore_picker_focus = true;
        self.apply_item_to_target(item, target, cx);
    }

    pub fn cancel_monitor_picker(&mut self, cx: &mut Context<Self>) {
        self.monitor_picker_item = None;
        self.pending_picker_focus = false;
        self.pending_restore_picker_focus = true;
        cx.notify();
    }

    pub fn apply_lock_screen_item(&mut self, item: WallpaperItem, cx: &mut Context<Self>) {
        let Some(lock_guard) = self.service.try_acquire_lock_screen() else {
            return;
        };
        let snapshot = self.service.snapshot();
        let limit_bytes = snapshot.config.original_cache_limit_bytes();
        let protected = snapshot.state.protected_paths();
        let service = self.service.clone();
        self.push_toast(
            ToastKind::Progress,
            format!("正在设置锁屏壁纸：{}…", item.title),
            Some("lock-screen"),
            cx,
        );
        cx.notify();

        cx.spawn(async move |this, cx| {
            let item_dl = item.clone();
            let res = cx
                .background_executor()
                .spawn(async move {
                    let _lock_guard = lock_guard;
                    let path = service.ensure_original(&item_dl, limit_bytes, &protected)?;
                    let outcome = service.apply_lock_screen(&path)?;
                    // Persist before hopping back to the UI entity so closing the window
                    // to tray mid-flight never drops the applied lock screen record.
                    let mut entry = item_dl.to_entry();
                    entry.local_path = Some(path.clone());
                    let persist_err = service
                        .record_lock_screen_applied(entry, path, now_epoch_secs())
                        .err()
                        .map(|error| {
                            tracing::error!(%error, "failed to persist lock screen state");
                            error.user_message()
                        });
                    service.on_wallpaper_applied(&item_dl);
                    let stats = service.cache_stats();
                    Ok::<
                        (
                            app_domain::LockScreenOutcome,
                            Option<String>,
                            app_core::CacheStats,
                        ),
                        app_core::CoreError,
                    >((outcome, persist_err, stats))
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                match res {
                    Ok((outcome, persist_err, stats)) => {
                        view.cache_stats = stats;
                        let base_text = if outcome.disabled_spotlight {
                            format!("已设为锁屏壁纸：{}（已自动关闭 Windows 聚焦）", item.title)
                        } else {
                            format!("已设为锁屏壁纸：{}", item.title)
                        };
                        if let Some(err_msg) = persist_err {
                            view.dismiss_toast("lock-screen", cx);
                            view.set_banner(
                                BannerKind::Warning,
                                format!("{base_text}，但记录保存失败：{err_msg}"),
                                false,
                            );
                        } else {
                            view.push_toast(ToastKind::Success, base_text, Some("lock-screen"), cx);
                        }
                    }
                    Err(err) => {
                        tracing::error!(error = %err, "failed to set lock screen wallpaper");
                        view.dismiss_toast("lock-screen", cx);
                        view.set_banner(
                            BannerKind::Error,
                            err.user_message(),
                            err.is_network_or_proxy(),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn open_preview_at(
        &mut self,
        item: WallpaperItem,
        row_index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .preview
            .as_ref()
            .is_some_and(|preview| preview.item.key == item.key && preview.row_index == row_index)
        {
            self.preview_focus.focus(window, cx);
            return;
        }

        self.archive_picker = None;
        self.filter_popover_open = false;
        self.search_suggest_open = false;
        self.preview_request_id = self.preview_request_id.wrapping_add(1);
        let request_id = self.preview_request_id;
        self.preview_cache.update(cx, |cache, cx| {
            let _ = cache.clear_all(Some(window), cx);
        });

        let existing = self.service.existing_original_path(&item);
        let loading_original = existing.is_none();
        if self.preview.is_none() {
            self.preview_previous_focus = window.focused(cx);
            self.pending_restore_preview_focus = false;
        }
        self.preview = Some(PreviewState {
            item: item.clone(),
            row_index,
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
        let original_limit_bytes = snapshot.config.original_cache_limit_bytes();
        let protected_paths = snapshot.state.protected_paths();
        let service = self.service.clone();

        self.preview_task = Some(cx.spawn(async move |this, cx| {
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
        }));
    }

    pub(crate) fn close_preview(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.archive_picker = None;
        self.preview_request_id = self.preview_request_id.wrapping_add(1);
        self.preview_task = None;
        let had_preview = self.preview.take().is_some();
        if had_preview {
            let restore = self.preview_previous_focus.take();
            if let Some(window) = window {
                self.preview_cache.update(cx, |cache, cx| {
                    let _ = cache.clear_all(Some(window), cx);
                });
                if let Some(prev) = restore {
                    prev.focus(window, cx);
                }
            } else {
                self.preview_cache.update(cx, |cache, cx| {
                    let _ = cache.clear_all(None, cx);
                });
                self.preview_previous_focus = restore;
                self.pending_restore_preview_focus = true;
            }
            cx.notify();
        }
    }

    pub(crate) fn preview_position(&mut self) -> Option<(usize, usize)> {
        let (key, row_index) = {
            let preview = self.preview.as_ref()?;
            (preview.item.key.clone(), preview.row_index)
        };
        let items = self.visible_items_rc();
        let idx = row_index
            .filter(|&idx| items.get(idx).is_some_and(|item| item.item.key == key))
            .or_else(|| items.iter().position(|item| item.item.key == key))?;
        Some((idx, items.len()))
    }

    pub(crate) fn step_preview(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((current_key, row_index)) = self
            .preview
            .as_ref()
            .map(|p| (p.item.key.clone(), p.row_index))
        else {
            return;
        };
        let items = self.visible_items_rc();
        let Some(idx) = row_index
            .filter(|&idx| {
                items
                    .get(idx)
                    .is_some_and(|item| item.item.key == current_key)
            })
            .or_else(|| items.iter().position(|item| item.item.key == current_key))
        else {
            self.close_preview(Some(window), cx);
            return;
        };
        let next_idx = idx as isize + delta;
        if next_idx < 0 || next_idx as usize >= items.len() {
            return;
        }
        let next_idx = next_idx as usize;
        let target = items[next_idx].item.as_ref().clone();
        let next_row = (self.active_tab == NavTab::History).then_some(next_idx);
        self.open_preview_at(target, next_row, window, cx);
    }

    pub(crate) fn blacklist_preview_item(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, row_index)) = self
            .preview
            .as_ref()
            .map(|p| (p.item.key.clone(), p.row_index))
        else {
            return;
        };
        let prev_idx = {
            let items = self.visible_items_rc();
            row_index
                .filter(|&idx| items.get(idx).is_some_and(|item| item.item.key == key))
                .or_else(|| items.iter().position(|item| item.item.key == key))
                .unwrap_or(0)
        };
        self.blacklist_item(&key, cx);
        let remaining = self.visible_items_rc();
        if remaining.is_empty() {
            self.close_preview(Some(window), cx);
        } else {
            let next_idx = prev_idx.min(remaining.len() - 1);
            let next_item = remaining[next_idx].item.as_ref().clone();
            let next_row = (self.active_tab == NavTab::History).then_some(next_idx);
            self.open_preview_at(next_item, next_row, window, cx);
        }
    }

    pub(super) fn on_action_dismiss_overlay(
        &mut self,
        _: &DismissOverlay,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.monitor_picker_item.is_some() {
            self.cancel_monitor_picker(cx);
            cx.stop_propagation();
        } else if self.preview.is_some() {
            self.close_preview(Some(window), cx);
            cx.stop_propagation();
        } else if self.filter_popover_open {
            self.filter_popover_open = false;
            self.main_focus.focus(window, cx);
            cx.stop_propagation();
            cx.notify();
        } else if self.search_suggest_open {
            self.search_suggest_open = false;
            cx.stop_propagation();
            cx.notify();
        } else if self.archive_picker.is_some() {
            self.archive_picker = None;
            cx.stop_propagation();
            cx.notify();
        } else {
            cx.propagate();
        }
    }

    pub(super) fn on_action_prev_preview(
        &mut self,
        _: &PrevPreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview.is_some() && self.monitor_picker_item.is_none() {
            self.step_preview(-1, window, cx);
            cx.stop_propagation();
        } else {
            cx.propagate();
        }
    }

    pub(super) fn on_action_next_preview(
        &mut self,
        _: &NextPreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview.is_some() && self.monitor_picker_item.is_none() {
            self.step_preview(1, window, cx);
            cx.stop_propagation();
        } else {
            cx.propagate();
        }
    }

    pub(super) fn on_action_focus_search(
        &mut self,
        _: &FocusSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab.supports_search()
            && self.preview.is_none()
            && self.monitor_picker_item.is_none()
        {
            self.archive_picker = None;
            self.filter_popover_open = false;
            self.search_suggest_open =
                self.active_tab.is_online_tag_feed() || self.service.has_recent_searches();
            let focus = self.search_input.read(cx).focus_handle(cx);
            focus.focus(window, cx);
            cx.stop_propagation();
            cx.notify();
        } else {
            cx.propagate();
        }
    }

    pub(super) fn on_action_focus_settings_search(
        &mut self,
        _: &FocusSettingsSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab == NavTab::Settings
            && self.preview.is_none()
            && self.monitor_picker_item.is_none()
        {
            let focus = self.settings_search_input.read(cx).focus_handle(cx);
            focus.focus(window, cx);
            cx.stop_propagation();
        } else {
            cx.propagate();
        }
    }

    pub(super) fn apply_item_to_target(
        &mut self,
        item: WallpaperItem,
        target: WallpaperTarget,
        cx: &mut Context<Self>,
    ) {
        let seq = self
            .apply_seq
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        let latest_seq = self.apply_seq.clone();
        let snapshot = self.service.snapshot();
        let limit_bytes = snapshot.config.original_cache_limit_bytes();
        let fit = snapshot.config.default_fit;
        let protected = snapshot.state.protected_paths();
        let service = self.service.clone();
        let command_tx = self.command_tx.clone();
        let target_desc = match &target {
            WallpaperTarget::All => "全部屏幕".to_string(),
            WallpaperTarget::Span => "跨屏拼接".to_string(),
            WallpaperTarget::Monitor(id) => format!("显示器 {id}"),
        };
        self.push_toast(
            ToastKind::Progress,
            format!("正在下载并应用：{}…", item.title),
            Some("apply-wallpaper"),
            cx,
        );
        cx.notify();

        cx.spawn(async move |this, cx| {
            let item_dl = item.clone();
            let res = cx
                .background_executor()
                .spawn(async move {
                    let path = service.ensure_original(&item_dl, limit_bytes, &protected)?;
                    if latest_seq.load(Ordering::Acquire) != seq {
                        return Ok::<
                            Option<(Option<String>, app_core::CacheStats)>,
                            app_core::CoreError,
                        >(None);
                    }
                    service.apply_wallpaper(target, &path, fit)?;
                    service.on_wallpaper_applied(&item_dl);
                    let mut entry = item_dl.to_entry();
                    entry.local_path = Some(path.clone());
                    let persist_err = service
                        .record_applied(entry, path, target_desc, now_epoch_secs(), false)
                        .err()
                        .map(|error| {
                            tracing::error!(%error, "failed to persist applied wallpaper state");
                            error.user_message()
                        });
                    if let Some(tx) = command_tx {
                        let _ = tx.send(AppCommand::SyncTray);
                    }
                    let stats = service.cache_stats();
                    Ok::<Option<(Option<String>, app_core::CacheStats)>, app_core::CoreError>(Some(
                        (persist_err, stats),
                    ))
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                match res {
                    Ok(None) => return,
                    Ok(Some((persist_err, stats))) => {
                        view.cache_stats = stats;
                        if view.apply_seq.load(Ordering::Acquire) == seq {
                            if let Some(err_msg) = persist_err {
                                view.dismiss_toast("apply-wallpaper", cx);
                                view.set_banner(
                                    BannerKind::Warning,
                                    format!(
                                        "已应用壁纸：{}，但记录保存失败：{err_msg}",
                                        item.title
                                    ),
                                    false,
                                );
                            } else {
                                view.push_toast(
                                    ToastKind::Success,
                                    format!("已应用壁纸：{}", item.title),
                                    Some("apply-wallpaper"),
                                    cx,
                                );
                            }
                        }
                    }
                    Err(err) => {
                        tracing::error!(error = %err, "failed to apply wallpaper");
                        if view.apply_seq.load(Ordering::Acquire) == seq {
                            view.dismiss_toast("apply-wallpaper", cx);
                            view.set_banner(
                                BannerKind::Error,
                                err.user_message(),
                                err.is_network_or_proxy(),
                            );
                        }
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
            && let Some(current) = self.service.current_record()
            && current.entry.key == entry.key
        {
            entry.local_path = Some(current.local_path);
        }
        let now_fav = match self.service.toggle_favorite(entry) {
            Ok(favorite) => favorite,
            Err(error) => {
                self.set_banner(BannerKind::Error, error.user_message(), false);
                cx.notify();
                return;
            }
        };
        self.push_toast(
            ToastKind::Success,
            if now_fav {
                format!("已收藏：{}", item.title)
            } else {
                format!("已取消收藏：{}", item.title)
            },
            Some("favorite"),
            cx,
        );
        self.notify_controller(AppCommand::SyncTray);
        cx.notify();
    }

    pub fn blacklist_item(&mut self, key: &str, cx: &mut Context<Self>) {
        let was_current = self
            .service
            .current_record()
            .is_some_and(|current| current.entry.key == key);
        if let Err(error) = self.service.blacklist_key(key.to_string()) {
            self.set_banner(BannerKind::Error, error.user_message(), false);
            cx.notify();
            return;
        }
        if was_current {
            self.notify_controller(AppCommand::NextWallpaper);
        } else {
            self.notify_controller(AppCommand::SyncTray);
        }
        self.push_toast_with_action(
            ToastKind::Info,
            "已拉黑该壁纸，后续将自动跳过",
            Some("blacklist"),
            Some(super::toast::ToastAction::UndoBlacklist {
                key: key.to_string(),
            }),
            cx,
        );
        cx.notify();
    }
}
