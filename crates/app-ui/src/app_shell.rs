use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_core::{
    DiskCache, FeedQuery, NetRuntime, ProxyConfig, RotationScheduler, ThemeTone, WallpaperItem,
    pick_candidate_for_tone, pick_next_candidate,
};
use app_platform::{
    DesktopWallpaperHost, MonitorInfo, TrayEvent, TrayHandle, TrayMenuState, WallpaperTarget,
    spawn_theme_watcher,
};
use app_store::{
    AppConfig, AppPaths, AppState, RotationSource, ThemeMode, now_epoch_secs,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, GraphicalEnvironment, QuitMode, Size,
    TitlebarOptions, WindowBounds, WindowOptions, WindowingRequest, px,
};

use crate::assets::WalldeckAssets;
use crate::backend::{ProductionBackend, SharedBackend};
use crate::event_queue::{WakeSender, wake_channel};
use crate::image_cache::{DEFAULT_L1_LIMIT_BYTES, L1ImageCache};
use crate::theme::{apply_theme, apply_window_backdrop, backdrop_to_window_bg, resolve_is_dark};
use crate::views::{BannerKind, BannerMessage, MainWindow};

const TRAY_ICON_PNG: &[u8] = include_bytes!("../../../assets/walldeck-32.png");
const SCHEDULER_TICK_INTERVAL: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppCommand {
    ShowWindow,
    NextWallpaper,
    PrevWallpaper,
    ToggleFavoriteCurrent,
    BlacklistCurrentAndNext,
    TogglePause,
    ConfigChanged,
    SystemThemeChanged,
    SyncTray,
    SchedulerTick,
    Quit,
}

pub struct SharedAppData {
    pub paths: AppPaths,
    pub config: AppConfig,
    pub state: AppState,
    pub monitors: Vec<MonitorInfo>,
    pub scheduler: RotationScheduler,
    pub rotation_cursor: usize,
}

impl SharedAppData {
    pub fn tray_menu_state(&self) -> TrayMenuState {
        let current_title = self
            .state
            .current
            .as_ref()
            .map(|c| c.entry.title.clone())
            .unwrap_or_else(|| "尚未应用壁纸".to_string());
        let current_favorited = self
            .state
            .current
            .as_ref()
            .is_some_and(|c| self.state.is_favorite(&c.entry.key));
        TrayMenuState {
            paused: self.scheduler.paused,
            current_favorited,
            has_prev: self.state.can_step_prev(),
            has_current: self.state.current.is_some(),
            tooltip: format!("Walldeck — {current_title}"),
        }
    }
}

struct WindowSlot {
    handle: AnyWindowHandle,
    view: Entity<MainWindow>,
    l1_cache: Entity<L1ImageCache>,
}

pub fn run(paths: AppPaths) -> anyhow::Result<()> {
    let config = AppConfig::load(&paths.config_file);
    let state = AppState::load(&paths.state_file);

    let wallpaper_host = DesktopWallpaperHost::spawn()?;
    let wallpaper_client = wallpaper_host.client();
    let proxy = ProxyConfig::from_store(config.proxy_mode, &config.custom_proxy_url);
    let net = NetRuntime::spawn(&proxy)?;
    let disk_cache = DiskCache::new(paths.thumbs_dir.clone(), paths.wallpapers_dir.clone());

    let backend: SharedBackend = Arc::new(ProductionBackend::new(
        wallpaper_client,
        net.clone(),
        disk_cache,
        &config,
    ));
    let monitors = backend.list_monitors();
    let scheduler = RotationScheduler::new(
        config.rotation_enabled,
        config.rotation_interval.as_duration(),
        Instant::now(),
    );

    let shared = Arc::new(Mutex::new(SharedAppData {
        paths: paths.clone(),
        config,
        state,
        monitors,
        scheduler,
        rotation_cursor: 0,
    }));

    let (cmd_tx, cmd_rx) = wake_channel::<AppCommand>();

    let tray_tx = cmd_tx.clone();
    let tray = Arc::new(TrayHandle::spawn(
        Some(TRAY_ICON_PNG.to_vec()),
        move |event| {
            let cmd = match event {
                TrayEvent::ShowWindow => AppCommand::ShowWindow,
                TrayEvent::NextWallpaper => AppCommand::NextWallpaper,
                TrayEvent::PrevWallpaper => AppCommand::PrevWallpaper,
                TrayEvent::ToggleFavorite => AppCommand::ToggleFavoriteCurrent,
                TrayEvent::BlacklistAndNext => AppCommand::BlacklistCurrentAndNext,
                TrayEvent::TogglePause => AppCommand::TogglePause,
                TrayEvent::Quit => AppCommand::Quit,
            };
            tray_tx.send(cmd);
        },
    )?);

    {
        let guard = shared.lock().unwrap_or_else(|e| e.into_inner());
        tray.update_state(guard.tray_menu_state());
    }

    let theme_tx = cmd_tx.clone();
    let _theme_watcher = spawn_theme_watcher(move |_is_light| {
        theme_tx.send(AppCommand::SystemThemeChanged);
    })
    .ok();

    let shared_for_app = shared.clone();
    let backend_for_app = backend.clone();
    let tray_for_app = tray.clone();
    let cmd_tx_for_app = cmd_tx.clone();
    let net_for_app = net.clone();

    gpui_kit::application()
        .with_quit_mode(QuitMode::Explicit)
        .with_assets(WalldeckAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let initial_theme = shared_for_app
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .config
                .theme_mode;
            apply_theme(initial_theme, cx);

            let slot: Arc<Mutex<Option<WindowSlot>>> = Arc::new(Mutex::new(None));
            let opening: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));

            // Observe window close: release L1 GPU textures, detach D3D11 GPU session,
            // and keep the app alive in tray.
            {
                let slot_on_close = slot.clone();
                let tray_on_close = tray_for_app.clone();
                let shared_on_close = shared_for_app.clone();
                cx.on_window_closed(move |cx, closed_id| {
                    let removed = {
                        let mut guard = slot_on_close.lock().unwrap_or_else(|e| e.into_inner());
                        if guard
                            .as_ref()
                            .is_some_and(|w| w.handle.window_id() == closed_id)
                        {
                            guard.take()
                        } else {
                            None
                        }
                    };
                    if let Some(window_slot) = removed {
                        let (dropped, freed) = window_slot
                            .l1_cache
                            .update(cx, |cache, cx| cache.clear_all(None, cx));
                        drop(window_slot.view);
                        drop(window_slot.l1_cache);
                        tracing::info!(
                            dropped_entries = dropped,
                            freed_mb = format!("{:.2}", freed as f64 / (1024.0 * 1024.0)),
                            "Main window closed to tray; L1 cache cleared"
                        );
                        let menu_state = shared_on_close
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .tray_menu_state();
                        tray_on_close.update_state(menu_state);
                        cx.spawn(async move |cx| {
                            cx.update(|cx| {
                                if cx.windows().is_empty() && cx.graphical_environment().is_some() {
                                    let task = cx.request_windowing(WindowingRequest::Headless);
                                    task.detach();
                                    tracing::info!("GPU session detached while idle in tray");
                                }
                            });
                        })
                        .detach();
                    }
                })
                .detach();
            }

            // Open the main window on startup.
            open_or_focus_window(
                &slot,
                &opening,
                &shared_for_app,
                &backend_for_app,
                &cmd_tx_for_app,
                cx,
            );

            // Background scheduler ticker (15s low-overhead wake).
            let tick_tx = cmd_tx_for_app.clone();
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor()
                        .timer(SCHEDULER_TICK_INTERVAL)
                        .await;
                    tick_tx.send(AppCommand::SchedulerTick);
                }
            })
            .detach();

            // Zero-polling foreground command loop (works even with ZERO open windows!).
            let slot_loop = slot.clone();
            let opening_loop = opening.clone();
            let shared_loop = shared_for_app.clone();
            let backend_loop = backend_for_app.clone();
            let tray_loop = tray_for_app.clone();
            let tx_loop = cmd_tx_for_app.clone();
            let net_for_quit = net_for_app.clone();

            cx.spawn(async move |cx| {
                while let Some(cmd) = cmd_rx.next().await {
                    match cmd {
                        AppCommand::ShowWindow => {
                            cx.update(|cx| {
                                open_or_focus_window(
                                    &slot_loop,
                                    &opening_loop,
                                    &shared_loop,
                                    &backend_loop,
                                    &tx_loop,
                                    cx,
                                );
                            });
                        }
                        AppCommand::ConfigChanged => {
                            cx.update(|_cx| {
                                let mut guard =
                                    shared_loop.lock().unwrap_or_else(|e| e.into_inner());
                                let enabled = guard.config.rotation_enabled;
                                let interval = guard.config.rotation_interval.as_duration();
                                guard
                                    .scheduler
                                    .update_schedule(enabled, interval, Instant::now());
                                let menu = guard.tray_menu_state();
                                tray_loop.update_state(menu);
                            });
                        }
                        AppCommand::SystemThemeChanged => {
                            let (sync_wp, is_light) = cx.update(|cx| {
                                let (mode, backdrop, sync_wp) = {
                                    let g = shared_loop.lock().unwrap_or_else(|e| e.into_inner());
                                    (
                                        g.config.theme_mode,
                                        g.config.backdrop_mode,
                                        g.config.sync_wallpaper_with_theme,
                                    )
                                };
                                let is_light = !resolve_is_dark(mode);
                                if mode == ThemeMode::System {
                                    apply_theme(mode, cx);
                                    if let Some(ws) =
                                        slot_loop.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
                                    {
                                        let _ = ws.handle.update(cx, |_, window, _| {
                                            apply_window_backdrop(backdrop, !is_light, window);
                                        });
                                    }
                                }
                                (sync_wp, is_light)
                            });
                            if sync_wp {
                                let tone = ThemeTone::from_is_light(is_light);
                                tracing::info!(tone = ?tone, "System theme changed; rotating to matching wallpaper tone");
                                rotate_once(
                                    &shared_loop,
                                    &backend_loop,
                                    &tray_loop,
                                    &slot_loop,
                                    false,
                                    Some(tone),
                                    cx,
                                )
                                .await;
                            }
                        }
                        AppCommand::SyncTray => {
                            let menu = shared_loop
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .tray_menu_state();
                            tray_loop.update_state(menu);
                        }
                        AppCommand::TogglePause => {
                            let paused = {
                                let mut guard =
                                    shared_loop.lock().unwrap_or_else(|e| e.into_inner());
                                let p = guard.scheduler.toggle_pause();
                                tray_loop.update_state(guard.tray_menu_state());
                                p
                            };
                            notify_open_window(
                                &slot_loop,
                                Some(BannerMessage {
                                    kind: BannerKind::Info,
                                    text: if paused {
                                        "已暂停自动轮换"
                                    } else {
                                        "已恢复自动轮换"
                                    }
                                    .to_string(),
                                    show_network_actions: false,
                                }),
                                cx,
                            );
                        }
                        AppCommand::ToggleFavoriteCurrent => {
                            let banner = {
                                let mut guard =
                                    shared_loop.lock().unwrap_or_else(|e| e.into_inner());
                                let res = guard.state.current.clone().map(|curr| {
                                    let mut entry = curr.entry;
                                    entry.local_path = Some(curr.local_path);
                                    let title = entry.title.clone();
                                    let fav = guard.state.toggle_favorite(entry);
                                    let _ = guard.state.save(&guard.paths.state_file);
                                    (fav, title)
                                });
                                tray_loop.update_state(guard.tray_menu_state());
                                res.map(|(fav, title)| BannerMessage {
                                    kind: BannerKind::Info,
                                    text: if fav {
                                        format!("已收藏：{title}")
                                    } else {
                                        format!("已取消收藏：{title}")
                                    },
                                    show_network_actions: false,
                                })
                            };
                            notify_open_window(&slot_loop, banner, cx);
                        }
                        AppCommand::PrevWallpaper => {
                            let prev = {
                                let mut guard =
                                    shared_loop.lock().unwrap_or_else(|e| e.into_inner());
                                let rec = guard.state.step_prev();
                                if rec.is_some() {
                                    let _ = guard.state.save(&guard.paths.state_file);
                                }
                                let fit = guard.config.default_fit;
                                (rec, fit)
                            };
                            if let (Some(rec), fit) = prev {
                                let backend = backend_loop.clone();
                                let path = rec.local_path.clone();
                                let res = cx
                                    .background_executor()
                                    .spawn(async move {
                                        backend.apply_wallpaper(WallpaperTarget::All, &path, fit)
                                    })
                                    .await;
                                let menu = shared_loop
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .tray_menu_state();
                                tray_loop.update_state(menu);
                                let banner = match res {
                                    Ok(()) => BannerMessage {
                                        kind: BannerKind::Info,
                                        text: format!("已切回上一张：{}", rec.entry.title),
                                        show_network_actions: false,
                                    },
                                    Err(err) => BannerMessage {
                                        kind: BannerKind::Error,
                                        text: err.user_message(),
                                        show_network_actions: false,
                                    },
                                };
                                notify_open_window(&slot_loop, Some(banner), cx);
                            }
                        }
                        AppCommand::BlacklistCurrentAndNext => {
                            {
                                let mut guard =
                                    shared_loop.lock().unwrap_or_else(|e| e.into_inner());
                                if let Some(curr) = guard.state.current.clone() {
                                    guard.state.blacklist_key(curr.entry.key);
                                    let _ = guard.state.save(&guard.paths.state_file);
                                }
                            }
                            rotate_once(
                                &shared_loop,
                                &backend_loop,
                                &tray_loop,
                                &slot_loop,
                                false,
                                None,
                                cx,
                            )
                            .await;
                        }
                        AppCommand::NextWallpaper => {
                            rotate_once(
                                &shared_loop,
                                &backend_loop,
                                &tray_loop,
                                &slot_loop,
                                false,
                                None,
                                cx,
                            )
                            .await;
                        }
                        AppCommand::SchedulerTick => {
                            let is_due = shared_loop
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .scheduler
                                .is_due(Instant::now());
                            if is_due {
                                rotate_once(
                                    &shared_loop,
                                    &backend_loop,
                                    &tray_loop,
                                    &slot_loop,
                                    true,
                                    None,
                                    cx,
                                )
                                .await;
                            }
                        }
                        AppCommand::Quit => {
                            tracing::info!("Walldeck shutting down cleanly");
                            {
                                let guard = shared_loop.lock().unwrap_or_else(|e| e.into_inner());
                                let _ = guard.config.save(&guard.paths.config_file);
                                let _ = guard.state.save(&guard.paths.state_file);
                            }
                            net_for_quit.shutdown();
                            cx.update(|cx| cx.quit());
                            break;
                        }
                    }
                }
            })
            .detach();
        });

    drop(_theme_watcher);
    drop(tray);
    net.shutdown();
    drop(wallpaper_host);
    Ok(())
}

fn open_or_focus_window(
    slot: &Arc<Mutex<Option<WindowSlot>>>,
    opening: &Arc<AtomicBool>,
    shared: &Arc<Mutex<SharedAppData>>,
    backend: &SharedBackend,
    command_tx: &WakeSender<AppCommand>,
    cx: &mut App,
) {
    if let Some(existing) = slot.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = existing.handle.update(cx, |_, window, _| {
            window.activate_window();
        });
        return;
    }
    if opening.swap(true, Ordering::AcqRel) {
        return;
    }

    let shared_clone = shared.clone();
    let backend_clone = backend.clone();
    let tx_clone = command_tx.clone();
    let slot_store = slot.clone();
    let opening_done = opening.clone();

    let needs_gpu = cx.graphical_environment().is_none();
    let attach_task = needs_gpu
        .then(|| cx.request_windowing(WindowingRequest::Windowed(GraphicalEnvironment::detect())));

    cx.spawn(async move |cx| {
        if let Some(task) = attach_task
            && let Err(err) = task.await
        {
            tracing::error!(error = %err, "failed to reattach GPU session");
            opening_done.store(false, Ordering::Release);
            return;
        }

        let (backdrop_mode, theme_mode) = {
            let g = shared_clone.lock().unwrap_or_else(|e| e.into_inner());
            (g.config.backdrop_mode, g.config.theme_mode)
        };
        let is_dark = resolve_is_dark(theme_mode);

        let open_res = cx.update(|cx| {
            let l1_cache = L1ImageCache::new(DEFAULT_L1_LIMIT_BYTES, cx);
            let cache_clone = l1_cache.clone();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    Size::new(px(1160.0), px(760.0)),
                    cx,
                ))),
                window_min_size: Some(Size::new(px(860.0), px(560.0))),
                window_background: backdrop_to_window_bg(backdrop_mode),
                titlebar: Some(TitlebarOptions {
                    title: Some("Walldeck".into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                ..Default::default()
            };
            let task = gpui_kit::open_window(options, cx, move |window, cx| {
                apply_window_backdrop(backdrop_mode, is_dark, window);
                cx.new(|cx| {
                    MainWindow::new(
                        shared_clone,
                        backend_clone,
                        cache_clone,
                        Some(tx_clone),
                        window,
                        cx,
                    )
                })
            });
            (l1_cache, task)
        });

        let (l1_cache, task) = open_res;
        if let Ok((handle, view)) = task.await {
            *slot_store.lock().unwrap_or_else(|e| e.into_inner()) = Some(WindowSlot {
                handle,
                view,
                l1_cache,
            });
            cx.update(|cx| {
                let _ = handle.update(cx, |_, window, _| {
                    window.activate_window();
                });
            });
            tracing::info!("Main window opened");
        } else {
            tracing::error!("failed to open main window");
        }
        opening_done.store(false, Ordering::Release);
    })
    .detach();
}

fn notify_open_window(
    slot: &Arc<Mutex<Option<WindowSlot>>>,
    banner: Option<BannerMessage>,
    cx: &mut gpui_kit::AsyncApp,
) {
    let view = slot
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|s| s.view.clone());
    if let Some(view) = view {
        cx.update(|cx| {
            view.update(cx, |v, cx| {
                v.sync_from_shared(banner, cx);
            });
        });
    }
}

async fn rotate_once(
    shared: &Arc<Mutex<SharedAppData>>,
    backend: &SharedBackend,
    tray: &Arc<TrayHandle>,
    slot: &Arc<Mutex<Option<WindowSlot>>>,
    is_scheduled: bool,
    desired_tone: Option<ThemeTone>,
    cx: &mut gpui_kit::AsyncApp,
) {
    let (
        cfg_snapshot,
        source,
        skip_fullscreen,
        fit,
        limit_bytes,
        thumb_limit_bytes,
        blacklist,
        current_key,
        protected,
        seed,
        query,
        favorites,
    ) = {
        let guard = shared.lock().unwrap_or_else(|e| e.into_inner());
        let primary = guard
            .monitors
            .iter()
            .find(|m| m.is_primary)
            .or(guard.monitors.first());
        let mut q = primary.map(FeedQuery::for_monitor).unwrap_or_default();
        q.sorting = guard.config.wallhaven_sorting;
        q.purity = guard.config.wallhaven_purity.clone();
        q.theme_tone = desired_tone;
        if let Some(tone) = desired_tone
            && !matches!(
                guard.config.rotation_source,
                RotationSource::Local | RotationSource::Favorites | RotationSource::Bing
            )
        {
            q.keyword = tone
                .effective_keyword(
                    &guard.config.light_wallpaper_keyword,
                    &guard.config.dark_wallpaper_keyword,
                )
                .to_string();
        }
        q.api_key = match guard.config.rotation_source {
            RotationSource::Pexels => (!guard.config.pexels_api_key.is_empty())
                .then(|| guard.config.pexels_api_key.clone()),
            RotationSource::Unsplash => (!guard.config.unsplash_access_key.is_empty())
                .then(|| guard.config.unsplash_access_key.clone()),
            _ => (!guard.config.wallhaven_api_key.is_empty())
                .then(|| guard.config.wallhaven_api_key.clone()),
        };
        (
            guard.config.clone(),
            guard.config.rotation_source,
            guard.config.skip_fullscreen,
            guard.config.default_fit,
            guard.config.original_cache_limit_mb * 1024 * 1024,
            guard.config.thumb_cache_limit_mb * 1024 * 1024,
            guard.state.blacklist.clone(),
            guard.state.current.as_ref().map(|c| c.entry.key.clone()),
            guard.state.protected_paths(),
            guard.rotation_cursor,
            q,
            guard
                .state
                .favorites
                .iter()
                .map(WallpaperItem::from_entry)
                .collect::<Vec<_>>(),
        )
    };

    if is_scheduled && skip_fullscreen {
        let bg_backend = backend.clone();
        let busy = cx
            .background_executor()
            .spawn(async move { bg_backend.is_user_busy_fullscreen() })
            .await;
        if busy {
            tracing::info!("Skipping scheduled rotation: user is in fullscreen/busy mode");
            shared
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .scheduler
                .defer_for_fullscreen(Instant::now());
            return;
        }
    }

    let bg_backend = backend.clone();
    let result = cx
        .background_executor()
        .spawn(async move {
            let candidates = match source {
                RotationSource::Bing => bg_backend.fetch_bing(&query)?.items,
                RotationSource::Wallhaven => bg_backend.fetch_wallhaven(&query)?.items,
                RotationSource::Pexels => bg_backend.fetch_pexels(&query)?.items,
                RotationSource::Unsplash => bg_backend.fetch_unsplash(&query)?.items,
                RotationSource::Local => bg_backend.fetch_local(&query)?.items,
                RotationSource::Favorites => favorites,
            };
            let picked = if let Some(tone) = desired_tone
                && matches!(
                    source,
                    RotationSource::Bing | RotationSource::Local | RotationSource::Favorites
                )
            {
                pick_candidate_for_tone(
                    &candidates,
                    &blacklist,
                    current_key.as_deref(),
                    tone,
                    seed,
                    |item| bg_backend.probe_luminance(item, thumb_limit_bytes),
                )
            } else {
                pick_next_candidate(&candidates, &blacklist, current_key.as_deref(), seed)
            }
            .cloned()
            .ok_or(app_core::CoreError::EmptyFeed)?;
            let path = bg_backend.ensure_original(&picked, limit_bytes, &protected)?;
            bg_backend.apply_wallpaper(WallpaperTarget::All, &path, fit)?;
            bg_backend.on_wallpaper_applied(&picked, &cfg_snapshot);
            Ok::<(WallpaperItem, std::path::PathBuf), app_core::CoreError>((picked, path))
        })
        .await;

    let banner = match result {
        Ok((item, path)) => {
            let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
            guard.rotation_cursor = guard.rotation_cursor.wrapping_add(1);
            let mut entry = item.to_entry();
            entry.local_path = Some(path.clone());
            guard
                .state
                .record_applied(entry, path, "全部屏幕", now_epoch_secs());
            let _ = guard.state.save(&guard.paths.state_file);
            guard.scheduler.mark_applied(Instant::now());
            tray.update_state(guard.tray_menu_state());
            Some(BannerMessage {
                kind: BannerKind::Info,
                text: format!("已切换壁纸：{}", item.title),
                show_network_actions: false,
            })
        }
        Err(err) => {
            tracing::warn!(error = %err, "rotation failed");
            shared
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .scheduler
                .mark_no_candidate(Instant::now());
            Some(BannerMessage {
                kind: BannerKind::Error,
                text: err.user_message(),
                show_network_actions: err.is_network_or_proxy(),
            })
        }
    };

    notify_open_window(slot, banner, cx);
}
