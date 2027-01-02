use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use app_core::{ApplicationService, DiskCache, NetRuntime, ProxyConfig};
use app_domain::{AppError, AppPaths, ConfigRepository as _, ThemeTone};
use app_platform::{
    DesktopWallpaperHost, TrayEvent, TrayHandle, TrayMenuState, hotkey_conflict_labels,
    spawn_theme_watcher,
};
use app_store::{FileConfigRepository, FileStateRepository};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, GraphicalEnvironment, QuitMode, Size,
    Styled as _, TitlebarOptions, WindowBounds, WindowOptions, WindowingRequest, px,
    transparent_black,
};

use crate::assets::WalldeckAssets;
use crate::backend::{WindowsSystemActions, WindowsWallpaperPlatform};
use crate::event_queue::{WakeSender, wake_channel};
use crate::image_cache::{DEFAULT_L1_LIMIT_BYTES, L1ImageCache};
use crate::theme::{
    apply_motion_preference, apply_theme, apply_window_backdrop, backdrop_to_window_bg,
    resolve_is_dark, set_cached_system_is_light,
};
use crate::views::{BannerKind, BannerMessage, MainWindow};

const TRAY_ICON_PNG: &[u8] = include_bytes!("../../../assets/walldeck-32.png");
const SCHEDULER_TICK_INTERVAL: Duration = Duration::from_secs(15);

#[must_use = "dropping ResetFlagOnDrop immediately clears the busy flag"]
struct ResetFlagOnDrop(Arc<AtomicBool>);

impl Drop for ResetFlagOnDrop {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn try_acquire_busy_guard(action_busy: &Arc<AtomicBool>) -> Option<ResetFlagOnDrop> {
    (!action_busy.swap(true, Ordering::AcqRel)).then(|| ResetFlagOnDrop(action_busy.clone()))
}

fn spawn_guarded_rotate(
    action_busy: &Arc<AtomicBool>,
    service: &Arc<ApplicationService>,
    tray: &Arc<TrayHandle>,
    slot: &Rc<RefCell<Option<WindowSlot>>>,
    tone: Option<ThemeTone>,
    scheduled: bool,
    cx: &mut gpui_kit::AsyncApp,
) {
    let Some(guard) = try_acquire_busy_guard(action_busy) else {
        return;
    };
    let service = service.clone();
    let tray = tray.clone();
    let slot = slot.clone();
    cx.spawn(async move |cx| {
        let _guard = guard;
        let banner = rotate(service, tray, tone, scheduled, cx).await;
        notify_open_window(&slot, Some(banner), cx);
    })
    .detach();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppCommand {
    ShowWindow,
    NextWallpaper,
    PrevWallpaper,
    ToggleFavoriteCurrent,
    SetCurrentAsLockScreen,
    BlacklistCurrentAndNext,
    TogglePause,
    HotkeyConflicts(u8),
    ConfigChanged,
    SystemThemeChanged(bool),
    SyncTray,
    SchedulerTick,
    Quit,
}

struct WindowSlot {
    handle: AnyWindowHandle,
    view: Entity<MainWindow>,
    l1_cache: Entity<L1ImageCache>,
}

pub(crate) fn apply_and_record_lock_screen(
    service: &ApplicationService,
    mut entry: app_domain::WallpaperEntry,
    path: std::path::PathBuf,
) -> Result<(app_domain::LockScreenOutcome, Option<String>), app_core::CoreError> {
    let outcome = service.apply_lock_screen(&path)?;
    // Persist before hopping back to the UI entity so closing the window
    // to tray mid-flight never drops the applied lock screen record.
    entry.local_path = Some(path.clone());
    let persist_err = service
        .record_lock_screen_applied(entry, path, app_domain::now_epoch_secs())
        .err()
        .map(|error| {
            tracing::error!(%error, "failed to persist lock screen state");
            error.user_message()
        });
    Ok((outcome, persist_err))
}

pub(crate) fn format_lock_screen_message(
    title: &str,
    outcome: app_domain::LockScreenOutcome,
    persist_err: Option<&str>,
) -> (BannerKind, String) {
    let base_text = if outcome.disabled_spotlight {
        format!("已设为锁屏壁纸：{title}（已自动关闭 Windows 聚焦）")
    } else {
        format!("已设为锁屏壁纸：{title}")
    };
    if let Some(err_msg) = persist_err {
        (
            BannerKind::Warning,
            format!("{base_text}，但记录保存失败：{err_msg}"),
        )
    } else {
        (BannerKind::Info, base_text)
    }
}

pub fn tray_menu_state(service: &ApplicationService) -> TrayMenuState {
    let summary = service.tray_summary();
    let current_title = summary.current_title.as_deref().unwrap_or("尚未应用壁纸");
    TrayMenuState {
        paused: summary.paused,
        current_favorited: summary.current_favorited,
        has_prev: summary.has_prev,
        has_current: summary.has_current,
        hotkeys_enabled: summary.hotkeys_enabled,
        tooltip: format!("Walldeck — {current_title}"),
    }
}

pub fn run(paths: AppPaths) -> anyhow::Result<()> {
    let config_repository = Arc::new(FileConfigRepository::new(paths.config_file.clone()));
    let state_repository = Arc::new(FileStateRepository::new(paths.state_file.clone()));
    let initial_config = config_repository.load();
    let proxy =
        ProxyConfig::from_store(initial_config.proxy_mode, &initial_config.custom_proxy_url);
    let net = NetRuntime::spawn(&proxy)?;
    let wallpaper_host = DesktopWallpaperHost::spawn()?;
    let disk_cache = DiskCache::new(paths.thumbs_dir.clone(), paths.wallpapers_dir.clone());
    let platform = Arc::new(WindowsWallpaperPlatform::new(wallpaper_host.client()));
    let system_actions = Arc::new(WindowsSystemActions::new());
    let service = Arc::new(ApplicationService::new(
        paths,
        config_repository,
        state_repository,
        platform,
        system_actions,
        net.clone(),
        disk_cache,
    )?);

    let (cmd_tx, mut cmd_rx) = wake_channel::<AppCommand>();
    let tray_tx = cmd_tx.clone();
    let tray = match TrayHandle::spawn(Some(TRAY_ICON_PNG.to_vec()), move |event| {
        let command = match event {
            TrayEvent::ShowWindow => AppCommand::ShowWindow,
            TrayEvent::NextWallpaper => AppCommand::NextWallpaper,
            TrayEvent::PrevWallpaper => AppCommand::PrevWallpaper,
            TrayEvent::ToggleFavorite => AppCommand::ToggleFavoriteCurrent,
            TrayEvent::SetCurrentAsLockScreen => AppCommand::SetCurrentAsLockScreen,
            TrayEvent::BlacklistAndNext => AppCommand::BlacklistCurrentAndNext,
            TrayEvent::TogglePause => AppCommand::TogglePause,
            TrayEvent::HotkeyConflicts(mask) => AppCommand::HotkeyConflicts(mask),
            TrayEvent::Quit => AppCommand::Quit,
        };
        let _ = tray_tx.send(command);
    }) {
        Ok(tray) => Arc::new(tray),
        Err(error) => {
            net.shutdown();
            return Err(error.into());
        }
    };
    tray.update_state(tray_menu_state(&service));

    let theme_tx = cmd_tx.clone();
    let _theme_watcher = match spawn_theme_watcher(move |is_light| {
        let _ = theme_tx.send(AppCommand::SystemThemeChanged(is_light));
    }) {
        Ok(watcher) => Some(watcher),
        Err(error) => {
            tracing::warn!(%error, "failed to spawn system theme watcher");
            None
        }
    };

    let service_for_app = service.clone();
    let tray_for_app = tray.clone();
    let command_tx_for_app = cmd_tx.clone();
    let net_for_quit = net.clone();

    gpui_kit::application()
        .with_quit_mode(QuitMode::Explicit)
        .with_assets(WalldeckAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            crate::views::main_window::ensure_keybindings(cx);
            let startup_cfg = service_for_app.config();
            apply_theme(startup_cfg.theme_mode, cx);
            apply_motion_preference(startup_cfg.motion_mode, cx);

            let slot: Rc<RefCell<Option<WindowSlot>>> = Rc::new(RefCell::new(None));
            let opening: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));
            let action_busy: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));
            {
                let slot_on_close = slot.clone();
                let opening_on_close = opening.clone();
                let tray_on_close = tray_for_app.clone();
                let service_on_close = service_for_app.clone();
                cx.on_window_closed(move |cx, closed_id| {
                    let removed = {
                        let mut guard = slot_on_close.borrow_mut();
                        if guard.as_ref().is_some_and(|window| window.handle.window_id() == closed_id) {
                            guard.take()
                        } else {
                            None
                        }
                    };
                    if let Some(window_slot) = removed {
                        let (dropped, freed) = window_slot.l1_cache.update(cx, |cache, cx| cache.clear_all(None, cx));
                        drop(window_slot.view);
                        drop(window_slot.l1_cache);
                        tracing::info!(dropped_entries = dropped, freed_mb = format!("{:.2}", freed as f64 / (1024.0 * 1024.0)), "Main window closed to tray; L1 cache cleared");
                        tray_on_close.update_state(tray_menu_state(&service_on_close));
                        let opening_for_headless = opening_on_close.clone();
                        cx.spawn(async move |cx| {
                            cx.update(|cx| {
                                if !opening_for_headless.load(Ordering::Acquire)
                                    && cx.windows().is_empty()
                                    && cx.graphical_environment().is_some()
                                {
                                    let task = cx.request_windowing(WindowingRequest::Headless);
                                    task.detach();
                                }
                            });
                        }).detach();
                    }
                }).detach();
            }

            open_or_focus_window(&slot, &opening, &service_for_app, &command_tx_for_app, cx);

            let tick_sender = command_tx_for_app.clone();
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(SCHEDULER_TICK_INTERVAL).await;
                    if !tick_sender.send(AppCommand::SchedulerTick) {
                        break;
                    }
                }
            }).detach();

            let slot_loop = slot.clone();
            let opening_loop = opening.clone();
            let action_busy_loop = action_busy.clone();
            let service_loop = service_for_app.clone();
            let tray_loop = tray_for_app.clone();
            let command_tx_loop = command_tx_for_app.clone();
            let net_loop = net_for_quit.clone();
            cx.spawn(async move |cx| {
                while let Some(command) = cmd_rx.recv().await {
                    match command {
                        AppCommand::ShowWindow => cx.update(|cx| {
                            open_or_focus_window(&slot_loop, &opening_loop, &service_loop, &command_tx_loop, cx);
                        }),
                        AppCommand::ConfigChanged | AppCommand::SyncTray => {
                            tray_loop.update_state(tray_menu_state(&service_loop));
                        }
                        AppCommand::SystemThemeChanged(is_light) => {
                            set_cached_system_is_light(is_light);
                            let config = service_loop.config();
                            if config.theme_mode == app_domain::ThemeMode::System {
                                cx.update(|cx| {
                                    apply_theme(config.theme_mode, cx);
                                    let handle = slot_loop.borrow().as_ref().map(|window| window.handle);
                                    if let Some(handle) = handle {
                                        let _ = handle.update(cx, |_, window, cx| apply_window_backdrop(config.backdrop_mode, !is_light, window, cx));
                                    }
                                });
                            }
                            if config.sync_wallpaper_with_theme {
                                spawn_guarded_rotate(
                                    &action_busy_loop,
                                    &service_loop,
                                    &tray_loop,
                                    &slot_loop,
                                    Some(ThemeTone::from_is_light(is_light)),
                                    false,
                                    cx,
                                );
                            }
                        }
                        AppCommand::TogglePause => {
                            let paused = service_loop.toggle_pause();
                            tray_loop.update_state(tray_menu_state(&service_loop));
                            notify_open_window(
                                &slot_loop,
                                Some(BannerMessage::info(if paused {
                                    "已暂停自动轮换"
                                } else {
                                    "已恢复自动轮换"
                                })),
                                cx,
                            );
                        }
                        AppCommand::ToggleFavoriteCurrent => {
                            let service = service_loop.clone();
                            let tray = tray_loop.clone();
                            let slot = slot_loop.clone();
                            cx.spawn(async move |cx| {
                                let service_for_task = service.clone();
                                let banner = cx
                                    .background_executor()
                                    .spawn(async move {
                                        if let Some(current) = service_for_task.current_record() {
                                            let mut entry = current.entry;
                                            entry.local_path = Some(current.local_path);
                                            let title = entry.title.clone();
                                            match service_for_task.toggle_favorite(entry) {
                                                Ok(favorite) => BannerMessage::info(if favorite {
                                                    format!("已收藏：{title}")
                                                } else {
                                                    format!("已取消收藏：{title}")
                                                }),
                                                Err(error) => {
                                                    BannerMessage::error(error.user_message(), false)
                                                }
                                            }
                                        } else {
                                            BannerMessage::warning("尚未应用壁纸")
                                        }
                                    })
                                    .await;
                                tray.update_state(tray_menu_state(&service));
                                notify_open_window(&slot, Some(banner), cx);
                            })
                            .detach();
                        }
                        AppCommand::HotkeyConflicts(mask) => {
                            let labels = hotkey_conflict_labels(mask);
                            if !labels.is_empty() {
                                notify_open_window(
                                    &slot_loop,
                                    Some(BannerMessage::warning(format!(
                                        "部分全局快捷键已被占用，未能注册：{}",
                                        labels.join("、")
                                    ))),
                                    cx,
                                );
                            }
                        }
                        AppCommand::SetCurrentAsLockScreen => {
                            let Some(lock_guard) = service_loop.try_acquire_lock_screen() else {
                                notify_open_window(
                                    &slot_loop,
                                    Some(BannerMessage::info("正在设置锁屏壁纸，请稍候")),
                                    cx,
                                );
                                continue;
                            };
                            let service = service_loop.clone();
                            let slot_for_lock = slot_loop.clone();
                            notify_open_window(&slot_for_lock, None, cx);
                            cx.spawn(async move |cx| {
                                let banner = cx
                                    .background_executor()
                                    .spawn(async move {
                                        let _lock_guard = lock_guard;
                                        let Some(current) = service.current_record() else {
                                            return BannerMessage::warning("尚未应用壁纸");
                                        };
                                        if !current.local_path.is_file() {
                                            return BannerMessage::warning(
                                                "当前壁纸原图已不存在，请重新应用",
                                            );
                                        }
                                        let title = current.entry.title.clone();
                                        match apply_and_record_lock_screen(
                                            &service,
                                            current.entry,
                                            current.local_path,
                                        ) {
                                            Ok((outcome, persist_err)) => {
                                                let (kind, text) = format_lock_screen_message(
                                                    &title,
                                                    outcome,
                                                    persist_err.as_deref(),
                                                );
                                                BannerMessage {
                                                    kind,
                                                    text: text.into(),
                                                    show_network_actions: false,
                                                }
                                            }
                                            Err(error) => {
                                                tracing::error!(%error, "failed to set current wallpaper as lock screen");
                                                BannerMessage::error(error.user_message(), false)
                                            }
                                        }
                                    })
                                    .await;
                                notify_open_window(&slot_for_lock, Some(banner), cx);
                            })
                            .detach();
                        }
                        AppCommand::PrevWallpaper => {
                            let Some(guard) = try_acquire_busy_guard(&action_busy_loop) else {
                                continue;
                            };
                            let service = service_loop.clone();
                            let tray = tray_loop.clone();
                            let slot = slot_loop.clone();
                            cx.spawn(async move |cx| {
                                let _guard = guard;
                                let service_for_task = service.clone();
                                let result = cx
                                    .background_executor()
                                    .spawn(async move { service_for_task.apply_prev_history() })
                                    .await;
                                let banner = match result {
                                    Ok(Some(record)) => BannerMessage::info(format!(
                                        "已切回上一张：{}",
                                        record.entry.title
                                    )),
                                    Ok(None) => BannerMessage::warning("没有更早的壁纸记录"),
                                    Err(error) => BannerMessage::error(error.user_message(), false),
                                };
                                tray.update_state(tray_menu_state(&service));
                                notify_open_window(&slot, Some(banner), cx);
                            })
                            .detach();
                        }
                        AppCommand::BlacklistCurrentAndNext => {
                            let service = service_loop.clone();
                            let action_busy = action_busy_loop.clone();
                            let tray = tray_loop.clone();
                            let slot = slot_loop.clone();
                            cx.spawn(async move |cx| {
                                let service_for_task = service.clone();
                                let blacklist_err = cx
                                    .background_executor()
                                    .spawn(async move {
                                        if let Some(current) = service_for_task.current_record() {
                                            service_for_task.blacklist_key(current.entry.key).err()
                                        } else {
                                            None
                                        }
                                    })
                                    .await;
                                if let Some(error) = blacklist_err {
                                    notify_open_window(
                                        &slot,
                                        Some(BannerMessage::error(error.user_message(), false)),
                                        cx,
                                    );
                                    return;
                                }
                                spawn_guarded_rotate(
                                    &action_busy,
                                    &service,
                                    &tray,
                                    &slot,
                                    None,
                                    false,
                                    cx,
                                );
                            })
                            .detach();
                        }
                        AppCommand::NextWallpaper => {
                            spawn_guarded_rotate(
                                &action_busy_loop,
                                &service_loop,
                                &tray_loop,
                                &slot_loop,
                                None,
                                false,
                                cx,
                            );
                        }
                        AppCommand::SchedulerTick => {
                            if service_loop.rotation_is_due(std::time::Instant::now()) {
                                spawn_guarded_rotate(
                                    &action_busy_loop,
                                    &service_loop,
                                    &tray_loop,
                                    &slot_loop,
                                    None,
                                    true,
                                    cx,
                                );
                            }
                        }
                        AppCommand::Quit => {
                            if let Err(error) = service_loop.save_all() {
                                tracing::error!(%error, "failed to save application state during shutdown");
                            }
                            net_loop.shutdown();
                            cx.update(|cx| cx.quit());
                            break;
                        }
                    }
                }
            }).detach();
        });

    drop(_theme_watcher);
    drop(tray);
    net.shutdown();
    drop(wallpaper_host);
    Ok(())
}

async fn rotate(
    service: Arc<ApplicationService>,
    tray: Arc<TrayHandle>,
    tone: Option<ThemeTone>,
    scheduled: bool,
    cx: &mut gpui_kit::AsyncApp,
) -> BannerMessage {
    let service_for_task = service.clone();
    let result = cx
        .background_executor()
        .spawn(async move { service_for_task.rotate_once(tone, scheduled) })
        .await;
    tray.update_state(tray_menu_state(&service));
    match result {
        Ok(entry) => BannerMessage::info(format!("已切换壁纸：{}", entry.title)),
        Err(AppError::FullscreenBusy) => BannerMessage::info("全屏应用运行中，已暂缓自动轮换"),
        Err(error) => {
            if scheduled {
                service.record_skipped_rotation();
            }
            BannerMessage::error(error.user_message(), error.is_network_or_proxy())
        }
    }
}

fn open_or_focus_window(
    slot: &Rc<RefCell<Option<WindowSlot>>>,
    opening: &Arc<AtomicBool>,
    service: &Arc<ApplicationService>,
    command_tx: &WakeSender<AppCommand>,
    cx: &mut App,
) {
    let existing_handle = slot.borrow().as_ref().map(|window| window.handle);
    if let Some(handle) = existing_handle {
        if handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
        {
            return;
        }
        // Handle went stale before on_window_closed cleared it; clear L1 cache and reopen.
        if let Some(stale) = slot.borrow_mut().take() {
            stale
                .l1_cache
                .update(cx, |cache, cx| cache.clear_all(None, cx));
        }
    }
    if opening.swap(true, Ordering::AcqRel) {
        return;
    }

    let service = service.clone();
    let command_tx = command_tx.clone();
    let slot_store = slot.clone();
    let opening_done = opening.clone();
    let needs_gpu = cx.graphical_environment().is_none();
    let attach_task = needs_gpu
        .then(|| cx.request_windowing(WindowingRequest::Windowed(GraphicalEnvironment::detect())));
    cx.spawn(async move |cx| {
        if let Some(task) = attach_task
            && let Err(error) = task.await
        {
            tracing::error!(%error, "failed to reattach GPU session");
            opening_done.store(false, Ordering::Release);
            return;
        }
        let cfg = service.config();
        let is_dark = resolve_is_dark(cfg.theme_mode);
        let backdrop_mode = cfg.backdrop_mode;
        let open_result = cx.update(|cx| {
            let l1_cache = L1ImageCache::new(DEFAULT_L1_LIMIT_BYTES, cx);
            let cache_for_view = l1_cache.clone();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    Size::new(px(1200.0), px(760.0)),
                    cx,
                ))),
                window_min_size: Some(Size::new(px(920.0), px(560.0))),
                window_background: backdrop_to_window_bg(backdrop_mode),
                titlebar: Some(TitlebarOptions {
                    title: None,
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                ..Default::default()
            };
            let built = Rc::new(RefCell::new(None));
            let built_for_closure = built.clone();
            let window_task = cx.open_window(options, move |window, cx| {
                let view = cx.new(|cx| {
                    MainWindow::new(service, cache_for_view, Some(command_tx), window, cx)
                });
                *built_for_closure.borrow_mut() = Some(view.clone());
                let root = cx.new(|cx| {
                    let mut root = gpui_kit::base::Root::new(view, window, cx);
                    if backdrop_mode != app_domain::WindowBackdropMode::None {
                        // Override `gpui-component`'s opaque Root plugin fill from frame 1.
                        root.style().background = Some(transparent_black().into());
                    }
                    root
                });
                apply_window_backdrop(backdrop_mode, is_dark, window, cx);
                root
            });
            (l1_cache, window_task, built)
        });
        let (l1_cache, window_task, built) = open_result;
        let open_outcome = match window_task.await {
            Ok(handle) => built
                .borrow_mut()
                .take()
                .map(|view| (AnyWindowHandle::from(handle), view))
                .ok_or_else(|| {
                    anyhow::anyhow!("open_window completed without building MainWindow")
                }),
            Err(err) => Err(err),
        };
        match open_outcome {
            Ok((handle, view)) => {
                let alive = cx.update(|cx| {
                    handle
                        .update(cx, |_, window, _| window.activate_window())
                        .is_ok()
                });
                if alive {
                    *slot_store.borrow_mut() = Some(WindowSlot {
                        handle,
                        view,
                        l1_cache,
                    });
                } else {
                    cx.update(|cx| {
                        let _ = l1_cache.update(cx, |cache, cx| cache.clear_all(None, cx));
                        drop(view);
                        drop(l1_cache);
                        if cx.windows().is_empty() && cx.graphical_environment().is_some() {
                            let task = cx.request_windowing(WindowingRequest::Headless);
                            task.detach();
                        }
                    });
                }
            }
            Err(error) => {
                tracing::error!(%error, "failed to open main window");
            }
        }
        opening_done.store(false, Ordering::Release);
    })
    .detach();
}

fn notify_open_window(
    slot: &Rc<RefCell<Option<WindowSlot>>>,
    banner: Option<BannerMessage>,
    cx: &mut gpui_kit::AsyncApp,
) {
    let view = slot.borrow().as_ref().map(|window| window.view.clone());
    if let Some(view) = view {
        cx.update(|cx| view.update(cx, |view, cx| view.sync_from_shared(banner, cx)));
    }
}
