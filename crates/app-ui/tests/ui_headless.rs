use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use app_core::{
    ApplicationService, CoreError, DiskCache, FeedGateway, FeedPage, FeedQuery, NetRuntime,
    ProxyConfig, WallpaperItem,
};
use app_domain::{
    AppConfig, AppError, AppPaths, ConfigRepository, FeedSource, KonachanSorting,
    LockScreenOutcome, MonitorInfo, SystemActions, ThemeMode, WallhavenSorting, WallpaperFit,
    WallpaperPlatform, WallpaperTarget,
};
use app_store::{FileConfigRepository, FileStateRepository};
use app_ui::{DEFAULT_L1_LIMIT_BYTES, L1ImageCache, MainWindow, NavTab};
use gpui_kit::test::{TestAppContextExt, TestEventExt, TestQueryExt, TestWindowExt};
use gpui_kit::{
    App, AppContext, Bounds, MouseButton, Role, SharedString, TestAppContext, Window, WindowBounds,
    WindowOptions, px, size,
};

fn click_card_menu_item(
    window: &mut Window,
    menu_id: &'static str,
    item_label: &str,
    cx: &mut App,
) {
    let open_before = window.try_find("popup-menu").is_some();
    let btn_before = window.try_find(menu_id).map(|s| (s.visible(), s.bounds()));
    window.click(menu_id, cx);
    window.render_frame(cx);
    let open_after_click = window.try_find("popup-menu").is_some();
    if !open_after_click {
        eprintln!(
            "DIAG click_card_menu_item({menu_id}, {item_label}): open_before={open_before} btn_before={btn_before:?} open_after_click={open_after_click}"
        );
    }
    let snap = window.find_by_label(item_label);
    let center = snap.bounds().center();
    window.pointer_move(center, None, cx);
    window.pointer_down(center, MouseButton::Left, cx);
    window.pointer_up(center, MouseButton::Left, cx);
    window.render_frame(cx);
    let open_after_item = window.try_find("popup-menu").is_some();
    if open_after_item {
        eprintln!(
            "DIAG click_card_menu_item({menu_id}, {item_label}): menu still open after item click!"
        );
    }
}

type WallhavenHandler = Box<dyn Fn(&FeedQuery) -> Result<FeedPage, AppError> + Send>;

struct FakeBackend {
    monitors: Vec<MonitorInfo>,
    bing_items: Mutex<Vec<WallpaperItem>>,
    bing_attach_dummy: Mutex<bool>,
    fail_bing: Mutex<Option<CoreError>>,
    wallhaven_handler: Mutex<Option<WallhavenHandler>>,
    applied: Mutex<Vec<(WallpaperTarget, PathBuf)>>,
    applied_lock_screens: Mutex<Vec<PathBuf>>,
    applied_hooks: Mutex<Vec<String>>,
    dummy_file: PathBuf,
}

impl FakeBackend {
    fn new(
        monitors: Vec<MonitorInfo>,
        bing_items: Vec<WallpaperItem>,
        dummy_file: PathBuf,
    ) -> Self {
        Self {
            monitors,
            bing_items: Mutex::new(bing_items),
            bing_attach_dummy: Mutex::new(true),
            fail_bing: Mutex::new(None),
            wallhaven_handler: Mutex::new(None),
            applied: Mutex::new(Vec::new()),
            applied_lock_screens: Mutex::new(Vec::new()),
            applied_hooks: Mutex::new(Vec::new()),
            dummy_file,
        }
    }

    fn set_bing_raw_items(&self, items: Vec<WallpaperItem>, attach_dummy: bool) {
        *self.bing_items.lock().unwrap() = items;
        *self.bing_attach_dummy.lock().unwrap() = attach_dummy;
    }

    fn set_wallhaven_handler(
        &self,
        handler: impl Fn(&FeedQuery) -> Result<FeedPage, AppError> + Send + 'static,
    ) {
        *self.wallhaven_handler.lock().unwrap() = Some(Box::new(handler));
    }

    fn set_bing_error(&self, err: CoreError) {
        *self.fail_bing.lock().unwrap() = Some(err);
    }

    fn applied_calls(&self) -> Vec<(WallpaperTarget, PathBuf)> {
        self.applied.lock().unwrap().clone()
    }

    fn applied_lock_screen_calls(&self) -> Vec<PathBuf> {
        self.applied_lock_screens.lock().unwrap().clone()
    }

    fn applied_hook_keys(&self) -> Vec<String> {
        self.applied_hooks.lock().unwrap().clone()
    }
}

impl FeedGateway for FakeBackend {
    fn fetch(&self, source: FeedSource, query: &FeedQuery) -> Result<FeedPage, AppError> {
        let mut attach_dummy = true;
        let mut items = match source {
            FeedSource::Bing => {
                if let Some(error) = self.fail_bing.lock().unwrap().take() {
                    return Err(error);
                }
                attach_dummy = *self.bing_attach_dummy.lock().unwrap();
                self.bing_items.lock().unwrap().clone()
            }
            FeedSource::Wallhaven => {
                if let Some(handler) = self.wallhaven_handler.lock().unwrap().as_ref() {
                    let mut page = handler(query)?;
                    for item in &mut page.items {
                        item.local_path = Some(self.dummy_file.clone());
                    }
                    return Ok(page);
                }
                vec![sample_item("wallhaven", "wh1", "Cyber Dawn", 3840, 2160)]
            }
            FeedSource::Pexels if query.api_key.is_none() => {
                return Err(CoreError::ApiKeyRequired("请先在设置中填写 Pexels API Key"));
            }
            FeedSource::Pexels | FeedSource::Local => Vec::new(),
            FeedSource::Unsplash => {
                let mut item = sample_item("unsplash", "u1", "Alpine Lake", 4000, 2250);
                item.author_name = Some("Alex Chen".into());
                item.author_url = Some("https://unsplash.com/@alex?utm_source=walldeck".into());
                item.download_location = Some("https://api.unsplash.com/photos/u1/download".into());
                vec![item]
            }
            FeedSource::Konachan => {
                vec![sample_item("konachan", "101", "scenery · sky", 3840, 2160)]
            }
        };
        if attach_dummy {
            for item in &mut items {
                item.local_path = Some(self.dummy_file.clone());
            }
        }
        Ok(FeedPage {
            items,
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
    fn on_wallpaper_applied(&self, item: &WallpaperItem, _config: &AppConfig) {
        self.applied_hooks.lock().unwrap().push(item.key.clone());
    }
}

impl WallpaperPlatform for FakeBackend {
    fn list_monitors(&self) -> Result<Vec<MonitorInfo>, AppError> {
        Ok(self.monitors.clone())
    }
    fn is_user_busy_fullscreen(&self) -> Result<bool, AppError> {
        Ok(false)
    }
    fn apply_wallpaper(
        &self,
        target: WallpaperTarget,
        path: &Path,
        _fit: WallpaperFit,
    ) -> Result<(), AppError> {
        self.applied
            .lock()
            .unwrap()
            .push((target, path.to_path_buf()));
        Ok(())
    }

    fn apply_lock_screen(&self, path: &Path) -> Result<LockScreenOutcome, AppError> {
        self.applied_lock_screens
            .lock()
            .unwrap()
            .push(path.to_path_buf());
        Ok(LockScreenOutcome::default())
    }
}

struct FakeSystemActions;

impl SystemActions for FakeSystemActions {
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

fn sample_item(provider: &str, id: &str, title: &str, width: u32, height: u32) -> WallpaperItem {
    WallpaperItem {
        key: format!("{provider}:{id}"),
        provider_id: provider.to_string(),
        id: id.to_string(),
        title: title.to_string(),
        width,
        height,
        thumb_url: String::new(),
        full_url: String::new(),
        fallback_full_url: None,
        page_url: String::new(),
        local_path: None,
        category: None,
        file_ext: "jpg".to_string(),
        author_name: None,
        author_url: None,
        download_location: None,
    }
}

const TEST_IMAGE_BYTES: &[u8] = include_bytes!("../../../assets/walldeck-32.png");

fn make_temp_paths(label: &str) -> (PathBuf, AppPaths) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("walldeck_ui_test_{label}_{nanos}"));
    let paths = AppPaths::from_roots(root.join("roaming"), root.join("local"));
    paths.ensure_dirs().unwrap();
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    std::fs::write(&dummy, TEST_IMAGE_BYTES).unwrap();
    (root, paths)
}

fn make_service(paths: AppPaths, feeds: Arc<FakeBackend>) -> Arc<ApplicationService> {
    let net = NetRuntime::spawn(&ProxyConfig::default()).unwrap();
    let disk_cache = DiskCache::new(paths.thumbs_dir.clone(), paths.wallpapers_dir.clone());
    Arc::new(
        ApplicationService::new_with_feed_gateway(
            paths.clone(),
            Arc::new(FileConfigRepository::new(paths.config_file.clone())),
            Arc::new(FileStateRepository::new(paths.state_file.clone())),
            feeds.clone(),
            Arc::new(FakeSystemActions),
            feeds,
            net,
            disk_cache,
        )
        .unwrap(),
    )
}

#[gpui_kit::test]
async fn renders_gallery_and_switches_all_tabs(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("tabs");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let monitors = vec![MonitorInfo {
        id: "mon-1".into(),
        index: 1,
        width: 1920,
        height: 1080,
        left: 0,
        top: 0,
        is_primary: true,
    }];
    let backend = Arc::new(FakeBackend::new(
        monitors.clone(),
        vec![sample_item("bing", "b1", "Alpine Sunrise", 3840, 2160)],
        dummy,
    ));
    let service = make_service(paths, backend.clone());

    cx.update(gpui_kit::init);
    let (handle, view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("card-bing:b1").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        assert_eq!(
            window.find("active-tab-title").label(),
            Some(NavTab::Bing.label())
        );
        assert!(window.try_find("card-bing:b1").is_some());

        // Collapsing and expanding the sidebar works cleanly.
        window.click("sidebar-collapse-btn", cx);
        assert!(window.try_find("sidebar-expand-btn").is_some());
        window.click("sidebar-expand-btn", cx);
        assert!(window.try_find("sidebar-collapse-btn").is_some());
        assert!(window.try_find("topbar-theme-toggle").is_some());

        window.click("tab-wallhaven", cx);
        assert_eq!(
            window.find("active-tab-title").label(),
            Some(NavTab::Wallhaven.label())
        );
        // Context-aware filter popover + active chips + Escape priority.
        window.click("toolbar-filter-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("filter-popover-panel").is_some());
        assert!(window.try_find("filter-cat-0").is_some());
        assert!(window.try_find("filter-color-Red").is_some());
        window.click("filter-color-Red", cx);
        window.render_frame(cx);
        assert!(window.try_find("active-filter-chips").is_some());
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("filter-popover-panel").is_none());
        window.click("active-chips-reset-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("active-filter-chips").is_none());

        window.click("tab-konachan", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("active-tab-title").label(),
            Some(NavTab::Konachan.label())
        );
        window.click("toolbar-filter-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("filter-ori-Landscape").is_some());
        window.press("escape", cx);

        window.click("tab-local", cx);
        assert_eq!(
            window.find("active-tab-title").label(),
            Some(NavTab::Local.label())
        );
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("gallery-empty-state").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        assert!(window.try_find("gallery-empty-state").is_some());

        window.click("tab-favorites", cx);
        assert_eq!(
            window.find("active-tab-title").label(),
            Some(NavTab::Favorites.label())
        );
        window.click("toolbar-filter-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("filter-col-src-All").is_some());
        assert!(window.try_find("filter-color-Red").is_none());
        window.press("escape", cx);

        window.click("tab-history", cx);
        assert_eq!(
            window.find("active-tab-title").label(),
            Some(NavTab::History.label())
        );

        window.click("tab-settings", cx);
        assert_eq!(
            window.find("active-tab-title").label(),
            Some(NavTab::Settings.label())
        );
        assert!(window.try_find("settings-nav-appearance").is_some());
        assert!(window.try_find("settings-nav-about").is_some());
        window.click("settings-nav-storage", cx);
        assert!(window.try_find("clear-cache-btn").is_some());
        window.click("settings-nav-about", cx);
        assert!(window.try_find("about-github-btn").is_some());
        view.update(cx, |v, cx| {
            v.set_settings_search_query("代理", window, cx);
        });
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("proxy-mode-System").is_some()
    })
    .await;
    cx.update_window(handle, |_, window, cx| {
        window.click("settings-search-clear", cx);
        assert!(window.try_find("about-github-btn").is_some());
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn shows_error_banner_with_recovery_actions(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("error");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let monitors = vec![MonitorInfo {
        id: "mon-1".into(),
        index: 1,
        width: 1920,
        height: 1080,
        left: 0,
        top: 0,
        is_primary: true,
    }];
    let backend = Arc::new(FakeBackend::new(monitors.clone(), Vec::new(), dummy));
    backend.set_bing_error(CoreError::Network("proxy unreachable".into()));
    let service = make_service(paths, backend.clone());
    let service_check = service.clone();

    cx.update(gpui_kit::init);
    let (handle, view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("status-banner").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        assert!(window.try_find("banner-retry-btn").is_some());
        assert!(window.try_find("banner-proxy-btn").is_some());
        assert!(window.try_find("banner-local-btn").is_some());

        // Stale settings search must be cleared when jumping to Network from the banner.
        view.update(cx, |v, cx| v.set_settings_search_query("缓存", window, cx));
        window.click("banner-proxy-btn", cx);
        assert_eq!(
            window.find("active-tab-title").label(),
            Some(NavTab::Settings.label())
        );
        assert!(window.try_find("clear-cache-btn").is_none());
        assert!(window.try_find("proxy-mode-System").is_some());
        assert!(window.try_find("save-proxy-btn").is_none());
        window.click("proxy-mode-Custom", cx);
        assert!(window.try_find("save-proxy-btn").is_some());
        // Empty custom URL must not be persisted into config.toml until saved with a valid URL.
        assert_eq!(
            service_check.snapshot().config.proxy_mode,
            app_domain::ProxyMode::System
        );

        window.click("banner-local-btn", cx);
        assert_eq!(
            window.find("active-tab-title").label(),
            Some(NavTab::Local.label())
        );
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn multi_monitor_picker_applies_selected_monitor(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("multimon");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let monitors = vec![
        MonitorInfo {
            id: "mon-1".into(),
            index: 1,
            width: 3840,
            height: 2160,
            left: 0,
            top: 0,
            is_primary: true,
        },
        MonitorInfo {
            id: "mon-2".into(),
            index: 2,
            width: 2560,
            height: 1440,
            left: 3840,
            top: 0,
            is_primary: false,
        },
    ];
    let backend = Arc::new(FakeBackend::new(
        monitors.clone(),
        vec![sample_item("bing", "m1", "Fjord Light", 3840, 2160)],
        dummy,
    ));
    let backend_check = backend.clone();
    let service = make_service(paths, backend.clone());

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("apply-bing:m1").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.click("apply-bing:m1", cx);
        assert!(window.try_find("monitor-picker-overlay").is_some());
        assert!(window.try_find("picker-target-all").is_some());
        assert!(window.try_find("picker-target-monitor-mon-1").is_some());
        assert!(window.try_find("picker-target-monitor-mon-2").is_some());
        assert!(window.try_find("picker-target-span").is_some());
        window.click("picker-target-monitor-mon-2", cx);
        assert!(window.try_find("monitor-picker-overlay").is_none());
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |_, _| {
        !backend_check.applied_calls().is_empty()
    })
    .await;

    let calls = backend_check.applied_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, WallpaperTarget::Monitor("mon-2".into()));

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn single_monitor_applies_favorites_and_blacklists(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("singlemon");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let downloads_dir = paths.downloads_dir.clone();
    let monitors = vec![MonitorInfo {
        id: "mon-1".into(),
        index: 1,
        width: 1920,
        height: 1080,
        left: 0,
        top: 0,
        is_primary: true,
    }];
    let backend = Arc::new(FakeBackend::new(
        monitors.clone(),
        vec![sample_item("bing", "s1", "Lake Mist", 3840, 2160)],
        dummy,
    ));
    let backend_check = backend.clone();
    let service = make_service(paths, backend.clone());

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("apply-bing:s1").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        click_card_menu_item(window, "menu-bing:s1", "下载原图", cx);
        window.click("apply-bing:s1", cx);
        // Single monitor skips the picker dialog.
        assert!(window.try_find("monitor-picker-overlay").is_none());
        click_card_menu_item(window, "menu-bing:s1", "收藏", cx);
        window.click("tab-favorites", cx);
        assert!(window.try_find("card-bing:s1").is_some());
        click_card_menu_item(window, "menu-bing:s1", "拉黑壁纸", cx);
        window.click("tab-bing", cx);
        assert!(window.try_find("card-bing:s1").is_none());
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |_, _| {
        std::fs::read_dir(&downloads_dir).is_ok_and(|mut entries| entries.next().is_some())
    })
    .await;
    let downloaded = std::fs::read_dir(&downloads_dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(std::fs::read(downloaded).unwrap(), TEST_IMAGE_BYTES);

    cx.wait_for(handle, Duration::from_secs(2), |_, _| {
        !backend_check.applied_calls().is_empty()
    })
    .await;
    assert_eq!(backend_check.applied_calls()[0].0, WallpaperTarget::All);

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn phase2_byok_attribution_and_backdrop_settings(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("phase2");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let monitors = vec![MonitorInfo {
        id: "mon-1".into(),
        index: 1,
        width: 1920,
        height: 1080,
        left: 0,
        top: 0,
        is_primary: true,
    }];
    let backend = Arc::new(FakeBackend::new(monitors.clone(), Vec::new(), dummy));
    let backend_check = backend.clone();
    let service = make_service(paths, backend.clone());

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.update_window(handle, |_, window, cx| {
        window.click("tab-pexels", cx);
        assert_eq!(
            window.find("active-tab-title").label(),
            Some(NavTab::Pexels.label())
        );
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("status-banner").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.click("tab-unsplash", cx);
        assert_eq!(
            window.find("active-tab-title").label(),
            Some(NavTab::Unsplash.label())
        );
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("attr-unsplash:u1").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        assert_eq!(
            window.find("attr-unsplash:u1").label(),
            Some("Alex Chen · Unsplash")
        );
        window.click("apply-unsplash:u1", cx);
        window.click("tab-settings", cx);
        assert!(window.try_find("backdrop-mode-Mica").is_some());
        assert!(window.try_find("backdrop-mode-Acrylic").is_some());
        window.click("backdrop-mode-Mica", cx);
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |_, _| {
        !backend_check.applied_hook_keys().is_empty()
    })
    .await;
    assert_eq!(backend_check.applied_hook_keys(), vec!["unsplash:u1"]);

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn preview_overlay_navigation_actions_and_escape_priority(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("preview");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let monitors = vec![
        MonitorInfo {
            id: "mon-1".into(),
            index: 1,
            width: 3840,
            height: 2160,
            left: 0,
            top: 0,
            is_primary: true,
        },
        MonitorInfo {
            id: "mon-2".into(),
            index: 2,
            width: 2560,
            height: 1440,
            left: 3840,
            top: 0,
            is_primary: false,
        },
    ];
    let backend = Arc::new(FakeBackend::new(
        monitors,
        vec![
            sample_item("bing", "p1", "Morning Ridge", 3840, 2160),
            sample_item("bing", "p2", "Dusk Canyon", 3840, 2160),
        ],
        dummy,
    ));
    let backend_check = backend.clone();
    let service = make_service(paths, backend);

    cx.update(gpui_kit::init);
    let (handle, view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("card-bing:p1").is_some() && window.try_find("card-bing:p2").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        // Inner action button must not open preview overlay.
        click_card_menu_item(window, "menu-bing:p1", "收藏", cx);
        assert!(window.try_find("preview-overlay").is_none());

        // Clicking card opens preview overlay with counter and metadata.
        window.click("card-bing:p1", cx);
        assert!(window.try_find("preview-overlay").is_some());
        assert_eq!(window.find("preview-title").label(), Some("Morning Ridge"));
        assert_eq!(window.find("preview-counter").label(), Some("1 / 2"));

        // ArrowRight/ArrowLeft navigate between visible items.
        window.press("right", cx);
        assert_eq!(window.find("preview-title").label(), Some("Dusk Canyon"));
        assert_eq!(window.find("preview-counter").label(), Some("2 / 2"));

        window.press("left", cx);
        assert_eq!(window.find("preview-title").label(), Some("Morning Ridge"));

        // Lock screen button applies directly even on multi-monitor setups (no picker dialog).
        window.click("preview-lockscreen-btn", cx);
        assert!(window.try_find("monitor-picker-overlay").is_none());
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("preview-lockscreen-badge").is_some()
            && !backend_check.applied_lock_screen_calls().is_empty()
    })
    .await;
    assert_eq!(backend_check.applied_lock_screen_calls().len(), 1);

    cx.update_window(handle, |_, window, cx| {
        // Multi-monitor picker opens above preview; Escape closes picker first, then preview.
        window.click("preview-apply-btn", cx);
        assert!(window.try_find("monitor-picker-overlay").is_some());
        assert!(window.try_find("preview-overlay").is_some());

        window.press("escape", cx);
        assert!(window.try_find("monitor-picker-overlay").is_none());
        assert!(window.try_find("preview-overlay").is_some());

        window.press("escape", cx);
        assert!(window.try_find("preview-overlay").is_none());

        // Switching tabs closes an open preview.
        window.click("card-bing:p1", cx);
        assert!(window.try_find("preview-overlay").is_some());
    })
    .unwrap();

    view.update(cx, |v, cx| v.switch_tab(NavTab::Settings, cx));
    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("preview-overlay").is_none()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.click("tab-bing", cx);

        // Blacklisting inside preview advances to next item, then closes when none remain.
        window.click("card-bing:p1", cx);
        assert!(window.try_find("preview-reveal-btn").is_some());
        window.click("preview-ban-btn", cx);
        assert!(window.try_find("preview-overlay").is_some());
        assert_eq!(window.find("preview-title").label(), Some("Dusk Canyon"));

        window.click("preview-ban-btn", cx);
        assert!(window.try_find("preview-overlay").is_none());

        // Blacklist entries appear under Settings -> Rotation (and via search) and can be restored or cleared.
        window.click("tab-settings", cx);
        view.update(cx, |v, cx| {
            v.set_settings_search_query("黑名单", window, cx)
        });
        window.render_frame(cx);
        assert!(window.try_find("blacklist-restore-bing:p1").is_some());
        assert!(window.try_find("blacklist-restore-bing:p2").is_some());
        assert!(window.try_find("clear-blacklist-btn").is_some());
        window.click("blacklist-restore-bing:p1", cx);
        window.render_frame(cx);
        assert!(window.try_find("blacklist-restore-bing:p1").is_none());
        assert!(window.try_find("blacklist-restore-bing:p2").is_some());
        window.click("clear-blacklist-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("blacklist-restore-bing:p2").is_none());
        assert!(window.try_find("clear-blacklist-btn").is_none());
        // Reversible clear-blacklist offers an Undo toast that restores cleared keys.
        assert!(window.try_find("toast-action-blacklist").is_some());
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window
            .try_find("toast-action-blacklist")
            .is_some_and(|snap| snap.visible())
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.click("toast-action-blacklist", cx);
        window.render_frame(cx);
        if window.try_find("blacklist-restore-bing:p2").is_none() {
            let toast = window
                .try_find("toast-blacklist")
                .map(|s| (s.visible(), s.label().map(str::to_owned), s.bounds()));
            let btn = window
                .try_find("toast-action-blacklist")
                .map(|s| (s.visible(), s.bounds()));
            eprintln!("DIAG preview_overlay undo failed: toast={toast:?} btn={btn:?}");
        }
        assert!(window.try_find("blacklist-restore-bing:p2").is_some());
        window.click("clear-blacklist-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("blacklist-restore-bing:p2").is_none());
        window.click("settings-search-clear", cx);

        // Wallhaven purity toggles remain hidden until an API key is configured.
        window.click("settings-nav-sources", cx);
        window.render_frame(cx);
        assert!(window.try_find("wh-purity-0").is_none());
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn infinite_scroll_appends_pages_handles_error_and_halts_on_empty_delta(
    cx: &mut TestAppContext,
) {
    use std::sync::atomic::{AtomicU32, Ordering};

    let (root, paths) = make_temp_paths("infinite");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let monitors = vec![MonitorInfo {
        id: "mon-1".into(),
        index: 1,
        width: 1920,
        height: 1080,
        left: 0,
        top: 0,
        is_primary: true,
    }];
    let backend = Arc::new(FakeBackend::new(monitors, Vec::new(), dummy));
    let req_pages = Arc::new(Mutex::new(Vec::<u32>::new()));
    let p3_attempts = Arc::new(AtomicU32::new(0));
    let req_pages_cb = req_pages.clone();
    let p3_attempts_cb = p3_attempts.clone();
    backend.set_wallhaven_handler(move |q| {
        req_pages_cb.lock().unwrap().push(q.page);
        match q.page {
            1 => Ok(FeedPage {
                items: (1..=18)
                    .map(|i| sample_item("wallhaven", &format!("p1_{i}"), "P1", 3840, 2160))
                    .collect(),
                page: 1,
                has_more: true,
                from_cache: false,
            }),
            2 => Ok(FeedPage {
                items: (1..=12)
                    .map(|i| sample_item("wallhaven", &format!("p2_{i}"), "P2", 3840, 2160))
                    .collect(),
                page: 2,
                has_more: true,
                from_cache: false,
            }),
            3 => {
                let attempt = p3_attempts_cb.fetch_add(1, Ordering::SeqCst);
                if attempt == 0 {
                    Err(CoreError::Network("timeout".into()))
                } else {
                    // Return only duplicates of page 2 to verify empty-delta halt.
                    Ok(FeedPage {
                        items: vec![sample_item("wallhaven", "p2_1", "Dup", 3840, 2160)],
                        page: 3,
                        has_more: true,
                        from_cache: false,
                    })
                }
            }
            _ => Ok(FeedPage {
                items: Vec::new(),
                page: q.page,
                has_more: false,
                from_cache: false,
            }),
        }
    });
    let service = make_service(paths, backend);

    cx.update(gpui_kit::init);
    let (handle, view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.update_window(handle, |_, window, cx| {
        window.click("tab-wallhaven", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("card-wallhaven:p1_1").is_some()
    })
    .await;

    // Opening a scrollable page 1 at offset 0 must not auto-fetch page 2 immediately.
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(*req_pages.lock().unwrap(), vec![1]);

    // Scroll to bottom to trigger page 2 auto-load seamlessly.
    view.update(cx, |v, _| {
        v.scroll_handle(NavTab::Wallhaven).scroll_to_bottom();
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("card-wallhaven:p2_1").is_some()
    })
    .await;
    assert_eq!(*req_pages.lock().unwrap(), vec![1, 2]);

    // Scroll to bottom again -> page 3 fails, inline retry appears, no auto-retry loop.
    view.update(cx, |v, _| {
        v.scroll_handle(NavTab::Wallhaven).scroll_to_bottom();
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("gallery-footer-retry").is_some()
    })
    .await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(*req_pages.lock().unwrap(), vec![1, 2, 3]);

    // Retrying returns only duplicates -> halts auto-loading with manual fallback button.
    cx.update_window(handle, |_, window, cx| {
        window.click("gallery-footer-retry", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("load-more-btn").is_some()
    })
    .await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(*req_pages.lock().unwrap(), vec![1, 2, 3, 3]);

    // Refresh resets pagination cleanly back to page 1.
    cx.update_window(handle, |_, window, cx| {
        window.click("toolbar-refresh", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(2), |_, _| {
        req_pages.lock().unwrap().len() == 5
    })
    .await;
    assert_eq!(*req_pages.lock().unwrap(), vec![1, 2, 3, 3, 1]);

    let _ = std::fs::remove_dir_all(&root);
}

struct DegradedConfigRepo;

impl ConfigRepository for DegradedConfigRepo {
    fn load(&self) -> AppConfig {
        AppConfig::default()
    }

    fn save(&self, _config: &AppConfig) -> Result<(), AppError> {
        Err(AppError::Store("read-only protection".to_string()))
    }

    fn is_read_only_degraded(&self) -> bool {
        true
    }
}

#[gpui_kit::test]
async fn history_duplicate_entries_preview_nav_and_blacklist(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("hist_dup");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let monitors = vec![MonitorInfo {
        id: "mon-1".into(),
        index: 1,
        width: 1920,
        height: 1080,
        left: 0,
        top: 0,
        is_primary: true,
    }];
    let backend = Arc::new(FakeBackend::new(monitors, Vec::new(), dummy.clone()));
    let service = make_service(paths, backend);
    let service_check = service.clone();

    let entry_a = sample_item("bing", "a", "Title A", 3840, 2160).to_entry();
    let entry_b = sample_item("bing", "b", "Title B", 3840, 2160).to_entry();
    service
        .record_applied(entry_a.clone(), dummy.clone(), "all", 10, false)
        .unwrap();
    service
        .record_applied(entry_b, dummy.clone(), "all", 20, false)
        .unwrap();
    service
        .record_applied(entry_a, dummy, "all", 30, false)
        .unwrap();

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.update_window(handle, |_, window, cx| {
        window.click("tab-history", cx);
        window.render_frame(cx);
        assert!(window.try_find("card-hist-0-bing:a").is_some());
        assert!(window.try_find("card-hist-1-bing:b").is_some());
        assert!(window.try_find("card-hist-2-bing:a").is_some());

        window.click("card-hist-0-bing:a", cx);
        assert_eq!(window.find("preview-title").label(), Some("Title A"));
        assert_eq!(window.find("preview-counter").label(), Some("1 / 3"));

        window.press("right", cx);
        assert_eq!(window.find("preview-title").label(), Some("Title B"));
        assert_eq!(window.find("preview-counter").label(), Some("2 / 3"));

        window.press("right", cx);
        assert_eq!(window.find("preview-title").label(), Some("Title A"));
        assert_eq!(window.find("preview-counter").label(), Some("3 / 3"));

        // Blacklisting bing:a persists it in the blacklist while keeping history records intact.
        window.click("preview-ban-btn", cx);
        assert!(service_check.snapshot().state.is_blacklisted("bing:a"));
        assert_eq!(window.find("preview-title").label(), Some("Title A"));
        assert_eq!(window.find("preview-counter").label(), Some("3 / 3"));

        window.press("left", cx);
        assert_eq!(window.find("preview-title").label(), Some("Title B"));
        assert_eq!(window.find("preview-counter").label(), Some("2 / 3"));
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn topbar_sorting_persists_for_wallhaven_and_konachan(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("sorting_persist");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let monitors = vec![MonitorInfo {
        id: "mon-1".into(),
        index: 1,
        width: 1920,
        height: 1080,
        left: 0,
        top: 0,
        is_primary: true,
    }];
    let backend = Arc::new(FakeBackend::new(monitors, Vec::new(), dummy));
    let service = make_service(paths.clone(), backend);
    let service_check = service.clone();

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.update_window(handle, |_, window, cx| {
        window.click("tab-wallhaven", cx);
        window.render_frame(cx);
        window.click("toolbar-sort-Hot", cx);

        window.click("tab-konachan", cx);
        window.render_frame(cx);
        window.click("toolbar-kc-sort-Newest", cx);
    })
    .unwrap();

    let cfg = service_check.snapshot().config;
    assert_eq!(cfg.wallhaven_sorting, WallhavenSorting::Hot);
    assert_eq!(cfg.konachan_sorting, KonachanSorting::Newest);

    let reloaded =
        app_domain::ConfigRepository::load(&FileConfigRepository::new(paths.config_file));
    assert_eq!(reloaded.wallhaven_sorting, WallhavenSorting::Hot);
    assert_eq!(reloaded.konachan_sorting, KonachanSorting::Newest);

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn thumb_failed_placeholder_retries_and_preview_shows_error_placeholder(
    cx: &mut TestAppContext,
) {
    let (root, paths) = make_temp_paths("thumb_fail");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let monitors = vec![MonitorInfo {
        id: "mon-1".into(),
        index: 1,
        width: 1920,
        height: 1080,
        left: 0,
        top: 0,
        is_primary: true,
    }];
    let broken_item = sample_item("bing", "f1", "Broken Image", 3840, 2160);
    let backend = Arc::new(FakeBackend::new(monitors, vec![broken_item.clone()], dummy));
    backend.set_bing_raw_items(vec![broken_item.clone()], false);
    let backend_retry = backend.clone();
    let service = make_service(paths, backend);

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("thumb-failed-bing:f1").is_some()
    })
    .await;

    // Opening preview with no thumb and failing original load must show error placeholder.
    cx.update_window(handle, |_, window, cx| {
        window.click("card-bing:f1", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window
            .try_find("preview-image-surface")
            .is_some_and(|el| el.label() == Some("图片加载失败"))
    })
    .await;

    // Closing preview, restoring a valid image path, and refreshing clears thumb_failed.
    backend_retry.set_bing_raw_items(vec![broken_item], true);
    cx.update_window(handle, |_, window, cx| {
        window.press("escape", cx);
        window.click("toolbar-refresh", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("card-bing:f1").is_some()
            && window.try_find("thumb-failed-bing:f1").is_none()
    })
    .await;
    // Previewing after refresh must now load the valid local image rather than showing the error placeholder.
    cx.update_window(handle, |_, window, cx| {
        window.click("card-bing:f1", cx);
        window.render_frame(cx);
        assert!(
            window
                .try_find("preview-image-surface")
                .is_none_or(|el| el.label() != Some("图片加载失败"))
        );
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn read_only_degraded_warns_on_startup_and_save_failure_preserves_state(
    cx: &mut TestAppContext,
) {
    let (root, paths) = make_temp_paths("degraded");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let monitors = vec![MonitorInfo {
        id: "mon-1".into(),
        index: 1,
        width: 1920,
        height: 1080,
        left: 0,
        top: 0,
        is_primary: true,
    }];
    let backend = Arc::new(FakeBackend::new(monitors, Vec::new(), dummy));
    let net = NetRuntime::spawn(&ProxyConfig::default()).unwrap();
    let disk_cache = DiskCache::new(paths.thumbs_dir.clone(), paths.wallpapers_dir.clone());
    let service = Arc::new(
        ApplicationService::new_with_feed_gateway(
            paths.clone(),
            Arc::new(DegradedConfigRepo),
            Arc::new(FileStateRepository::new(paths.state_file)),
            backend.clone(),
            Arc::new(FakeSystemActions),
            backend,
            net,
            disk_cache,
        )
        .unwrap(),
    );
    let service_check = service.clone();

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.update_window(handle, |_, window, cx| {
        assert!(
            window
                .find("status-banner")
                .label()
                .is_some_and(|s| s.contains("只读保护模式")),
            "expected degraded startup banner"
        );

        window.click("tab-settings", cx);
        window.render_frame(cx);
        window.click("theme-mode-Dark", cx);
        assert_eq!(
            service_check.snapshot().config.theme_mode,
            ThemeMode::System
        );
        assert!(
            window
                .find("status-banner")
                .label()
                .is_some_and(|s| s.contains("read-only protection")),
            "expected save error banner after theme change"
        );

        window.click("settings-nav-system", cx);
        window.render_frame(cx);
        window.click("switch-autostart", cx);
        assert!(!service_check.snapshot().config.autostart);
        assert!(
            window.find("status-banner").label().is_some_and(
                |s| !s.contains("已开启开机自启") && s.contains("read-only protection")
            ),
            "expected save error banner after autostart toggle"
        );
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn recent_search_sibling_buttons_and_delete_behavior(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("recent_search_siblings");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let backend = Arc::new(FakeBackend::new(
        vec![MonitorInfo {
            id: "mon-1".into(),
            index: 1,
            width: 1920,
            height: 1080,
            left: 0,
            top: 0,
            is_primary: true,
        }],
        vec![sample_item("bing", "s1", "Alpine Dawn", 1920, 1080)],
        dummy,
    ));
    let service = make_service(paths, backend);
    service
        .push_recent_search("sunset")
        .expect("seed recent search");
    let service_check = service.clone();
    let term_hash = app_core::stable_hash_hex("sunset");
    let chip_id = gpui_kit::SharedString::from(format!("recent-search-{term_hash}"));
    let del_id = gpui_kit::SharedString::from(format!("recent-search-del-{term_hash}"));

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("card-bing:s1").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-k", cx);
        window.render_frame(cx);
        assert!(window.try_find("search-suggest-panel").is_some());
        assert!(window.try_find(chip_id.clone()).is_some());
        assert!(window.try_find(del_id.clone()).is_some());

        window.click(del_id, cx);
        window.render_frame(cx);
        assert!(!service_check.has_recent_searches());
        assert!(window.try_find(chip_id).is_none());
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn overlay_focus_trap_and_escape_restores_focus(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("focus_trap_restore");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let backend = Arc::new(FakeBackend::new(
        vec![
            MonitorInfo {
                id: "mon-1".into(),
                index: 1,
                width: 3840,
                height: 2160,
                left: 0,
                top: 0,
                is_primary: true,
            },
            MonitorInfo {
                id: "mon-2".into(),
                index: 2,
                width: 2560,
                height: 1440,
                left: 3840,
                top: 0,
                is_primary: false,
            },
        ],
        vec![sample_item("bing", "f1", "Quiet Lake", 3840, 2160)],
        dummy,
    ));
    let service = make_service(paths, backend);

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("card-bing:f1").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.click("card-bing:f1", cx);
        window.render_frame(cx);
        assert!(window.try_find("preview-overlay").is_some());
        let preview_trap = gpui_kit::base::active_focus_trap(window, cx);
        assert!(preview_trap.is_some());

        window.click("preview-apply-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("monitor-picker-overlay").is_some());
        let picker_trap = gpui_kit::base::active_focus_trap(window, cx);
        assert!(picker_trap.is_some());

        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("monitor-picker-overlay").is_none());
        assert!(window.try_find("preview-overlay").is_some());
        assert!(gpui_kit::base::active_focus_trap(window, cx) == preview_trap);

        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("preview-overlay").is_none());
        assert!(gpui_kit::base::active_focus_trap(window, cx).is_none());
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn renders_cleanly_across_multiple_rem_sizes(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("rem_scaling");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let backend = Arc::new(FakeBackend::new(
        vec![MonitorInfo {
            id: "mon-1".into(),
            index: 1,
            width: 1920,
            height: 1080,
            left: 0,
            top: 0,
            is_primary: true,
        }],
        vec![sample_item("bing", "r1", "Mist Valley", 1920, 1080)],
        dummy,
    ));
    let service = make_service(paths, backend);

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("card-bing:r1").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        for rem_px in [12.0_f32, 16.0, 20.0, 24.0] {
            window.set_rem_size(px(rem_px));
            window.render_frame(cx);
            let title = window.find("active-tab-title");
            let card = window.find("card-bing:r1");
            assert!(f32::from(title.bounds().size.width) > 0.0);
            assert!(f32::from(card.bounds().size.width) > 0.0);
        }
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn motion_mode_setting_updates_reduce_motion_flag(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("motion_mode");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let backend = Arc::new(FakeBackend::new(
        vec![MonitorInfo {
            id: "mon-1".into(),
            index: 1,
            width: 1920,
            height: 1080,
            left: 0,
            top: 0,
            is_primary: true,
        }],
        vec![sample_item("bing", "mm1", "Quiet Dawn", 1920, 1080)],
        dummy,
    ));
    let service = make_service(paths, backend);

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.update_window(handle, |_, window, cx| {
        window.click("tab-settings", cx);
        window.render_frame(cx);
        assert!(window.try_find("motion-mode-System").is_some());
        assert!(window.try_find("motion-mode-On").is_some());
        assert!(window.try_find("motion-mode-Reduced").is_some());

        window.click("motion-mode-Reduced", cx);
        assert!(cx.reduce_motion());

        window.click("motion-mode-On", cx);
        assert!(!cx.reduce_motion());

        window.click("motion-mode-System", cx);
        assert!(window.try_find("motion-mode-System").is_some());
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn card_hover_tracks_single_active_card_without_clobber(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("card_hover");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let backend = Arc::new(FakeBackend::new(
        vec![MonitorInfo {
            id: "mon-1".into(),
            index: 1,
            width: 1920,
            height: 1080,
            left: 0,
            top: 0,
            is_primary: true,
        }],
        vec![
            sample_item("bing", "h1", "First Ridge", 3840, 2160),
            sample_item("bing", "h2", "Second Valley", 3840, 2160),
        ],
        dummy,
    ));
    let service = make_service(paths, backend);

    cx.update(gpui_kit::init);
    let (handle, view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("card-bing:h1").is_some() && window.try_find("card-bing:h2").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.hover("card-bing:h1", cx);
        window.render_frame(cx);
        assert_eq!(view.read(cx).hovered_card_id(), Some("bing:h1"));

        window.hover("card-bing:h2", cx);
        window.render_frame(cx);
        assert_eq!(view.read(cx).hovered_card_id(), Some("bing:h2"));

        // Traverse back to exercise the non-clobber guard in reverse element order.
        window.hover("card-bing:h1", cx);
        window.render_frame(cx);
        assert_eq!(view.read(cx).hovered_card_id(), Some("bing:h1"));

        cx.set_reduce_motion(true);
        window.hover("card-bing:h2", cx);
        window.render_frame(cx);
        assert_eq!(view.read(cx).hovered_card_id(), Some("bing:h2"));

        window.click("tab-favorites", cx);
        window.render_frame(cx);
        assert_eq!(view.read(cx).hovered_card_id(), None);
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn animations_respect_reduce_motion_and_preserve_overlay_a11y(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("reduce_motion_a11y");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let backend = Arc::new(FakeBackend::new(
        vec![
            MonitorInfo {
                id: "mon-1".into(),
                index: 1,
                width: 3840,
                height: 2160,
                left: 0,
                top: 0,
                is_primary: true,
            },
            MonitorInfo {
                id: "mon-2".into(),
                index: 2,
                width: 2560,
                height: 1440,
                left: 3840,
                top: 0,
                is_primary: false,
            },
        ],
        vec![sample_item("bing", "a1", "Calm Horizon", 3840, 2160)],
        dummy,
    ));
    let service = make_service(paths, backend);

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("card-bing:a1").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        cx.set_reduce_motion(true);
        window.render_frame(cx);

        // Preview overlay keeps Role::Dialog and active focus trap.
        window.click("card-bing:a1", cx);
        window.render_frame(cx);
        assert_eq!(window.find("preview-overlay").role(), Some(Role::Dialog));
        let preview_trap = gpui_kit::base::active_focus_trap(window, cx);
        assert!(preview_trap.is_some());

        // Monitor picker overlay keeps Role::Dialog and layered focus trap.
        window.click("preview-apply-btn", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("monitor-picker-overlay").role(),
            Some(Role::Dialog)
        );
        assert!(gpui_kit::base::active_focus_trap(window, cx).is_some());

        // Escape dismisses immediately with no lingering exit phase.
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("monitor-picker-overlay").is_none());
        assert!(gpui_kit::base::active_focus_trap(window, cx) == preview_trap);

        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("preview-overlay").is_none());
        assert!(gpui_kit::base::active_focus_trap(window, cx).is_none());

        // Archive picker keeps Role::Dialog and closes immediately on Escape.
        window.click("archive-year-btn", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("archive-picker-popover").role(),
            Some(Role::Dialog)
        );
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("archive-picker-popover").is_none());

        // Filter popover and search suggestions keep Role::Dialog and close on Escape.
        window.click("tab-wallhaven", cx);
        window.render_frame(cx);
        window.click("toolbar-filter-btn", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("filter-popover-panel").role(),
            Some(Role::Dialog)
        );
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("filter-popover-panel").is_none());

        window.press("ctrl-k", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("search-suggest-panel").role(),
            Some(Role::Dialog)
        );
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("search-suggest-panel").is_none());

        // Trigger status banner via missing Pexels API key and verify Role::Status.
        window.click("tab-pexels", cx);
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("status-banner").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, _| {
        assert_eq!(window.find("status-banner").role(), Some(Role::Status));
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn transient_feedback_uses_toast_with_replace_and_dismiss(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("toast_feedback");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let backend = Arc::new(FakeBackend::new(
        vec![MonitorInfo {
            id: "mon-1".into(),
            index: 1,
            width: 1920,
            height: 1080,
            left: 0,
            top: 0,
            is_primary: true,
        }],
        vec![sample_item("bing", "t1", "Cloud Harbor", 3840, 2160)],
        dummy,
    ));
    let service = make_service(paths, backend);

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("menu-bing:t1").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        cx.set_reduce_motion(true);
        window.render_frame(cx);

        // Favorite confirmation appears as a floating Alert toast, not a layout-shifting banner.
        click_card_menu_item(window, "menu-bing:t1", "收藏", cx);
        assert!(window.try_find("status-banner").is_none());
        let toast = window.find("toast-favorite");
        assert_eq!(toast.role(), Some(Role::Alert));
        assert_eq!(toast.label(), Some("已收藏：Cloud Harbor"));

        // Toggling again replaces the keyed toast in-place.
        click_card_menu_item(window, "menu-bing:t1", "取消收藏", cx);
        assert_eq!(
            window.find("toast-favorite").label(),
            Some("已取消收藏：Cloud Harbor")
        );

        // Hover before dismissing the final toast to guard against sticky hover state.
        window.hover("toast-favorite", cx);
        window.render_frame(cx);
        window.click("toast-close-favorite", cx);
        window.render_frame(cx);
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("toast-favorite").is_none()
    })
    .await;

    // Subsequent toast triggered away from the bottom-right corner must still auto-hide.
    cx.update_window(handle, |_, window, cx| {
        window.hover("card-bing:t1", cx);
        click_card_menu_item(window, "menu-bing:t1", "收藏", cx);
        assert!(window.try_find("toast-favorite").is_some());
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(6), |window, _| {
        window.try_find("toast-favorite").is_none()
    })
    .await;

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn empty_state_deep_links_and_settings_semantics(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("empty_deep_link");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let backend = Arc::new(FakeBackend::new(
        vec![MonitorInfo {
            id: "mon-1".into(),
            index: 1,
            width: 1920,
            height: 1080,
            left: 0,
            top: 0,
            is_primary: true,
        }],
        vec![],
        dummy,
    ));
    let service = make_service(paths, backend);

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.update_window(handle, |_, window, cx| {
        cx.set_reduce_motion(true);

        // Missing Pexels API key empty-state CTA jumps directly to Settings -> Sources.
        window.click("tab-pexels", cx);
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("empty-action-btn").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.click("empty-action-btn", cx);
        window.render_frame(cx);
        let heading = window.find("active-tab-title");
        assert_eq!(heading.role(), Some(Role::Heading));
        assert_eq!(heading.label(), Some(NavTab::Settings.label()));
        assert!(window.try_find("wh-default-sort-Toplist").is_some());

        // Missing Local directory empty-state CTA jumps directly to Settings -> Local.
        window.click("tab-local", cx);
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("empty-action-btn").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.click("empty-action-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("add-local-dir-btn").is_some());
        assert!(window.try_find("wh-default-sort-Toplist").is_none());

        // Settings segmented controls expose Tab semantics consistent with topbar sort tabs.
        window.click("settings-nav-appearance", cx);
        window.render_frame(cx);
        assert_eq!(window.find("theme-mode-Light").role(), Some(Role::Tab));
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn blacklist_toast_undo_restores_item(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("blacklist_undo");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let backend = Arc::new(FakeBackend::new(
        vec![MonitorInfo {
            id: "mon-1".into(),
            index: 1,
            width: 1920,
            height: 1080,
            left: 0,
            top: 0,
            is_primary: true,
        }],
        vec![sample_item("bing", "u1", "Silver Ridge", 3840, 2160)],
        dummy,
    ));
    let service = make_service(paths, backend);
    let service_check = service.clone();

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("menu-bing:u1").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        cx.set_reduce_motion(true);
        click_card_menu_item(window, "menu-bing:u1", "拉黑壁纸", cx);
        assert!(service_check.snapshot().state.is_blacklisted("bing:u1"));
        assert!(window.try_find("toast-blacklist").is_some());
        assert!(window.try_find("toast-action-blacklist").is_some());

        window.click("toast-action-blacklist", cx);
        window.render_frame(cx);
        assert!(!service_check.snapshot().state.is_blacklisted("bing:u1"));
        assert_eq!(
            window.find("toast-blacklist").label(),
            Some("已从黑名单恢复该壁纸")
        );
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn clear_cache_requires_alert_dialog_confirmation(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("clear_cache_dialog");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let backend = Arc::new(FakeBackend::new(
        vec![MonitorInfo {
            id: "mon-1".into(),
            index: 1,
            width: 1920,
            height: 1080,
            left: 0,
            top: 0,
            is_primary: true,
        }],
        vec![sample_item("bing", "c1", "Calm Lake", 1920, 1080)],
        dummy,
    ));
    let service = make_service(paths, backend);

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.update_window(handle, |_, window, cx| {
        cx.set_reduce_motion(true);
        window.click("tab-settings", cx);
        window.click("settings-nav-storage", cx);
        window.render_frame(cx);
        assert!(window.try_find("clear-cache-btn").is_some());

        // Clicking clear-cache-btn opens AlertDialog without clearing immediately.
        window.click("clear-cache-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("cancel").is_some());
        assert!(window.try_find("ok").is_some());
        assert!(window.try_find("toast-cache").is_none());

        // Cancel closes dialog without triggering cleanup.
        window.click("cancel", cx);
        window.render_frame(cx);
        assert!(window.try_find("cancel").is_none());
        assert!(window.try_find("toast-cache").is_none());

        // Open dialog again; yield so deferred initial_focus_pending clears before confirming.
        window.click("clear-cache-btn", cx);
        window.render_frame(cx);
    })
    .unwrap();

    cx.executor().timer(Duration::from_millis(50)).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("ok", cx);
        window.render_frame(cx);
        if window.try_find("ok").is_some() {
            let ok_snap = window
                .try_find("ok")
                .map(|s| (s.visible(), s.disabled(), s.bounds()));
            eprintln!("DIAG clear_cache ok still open after click: ok={ok_snap:?}");
        }
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("toast-cache").is_some()
    })
    .await;

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn settings_dirty_checks_and_inline_proxy_validation(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("dirty_proxy");
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let backend = Arc::new(FakeBackend::new(
        vec![MonitorInfo {
            id: "mon-1".into(),
            index: 1,
            width: 1920,
            height: 1080,
            left: 0,
            top: 0,
            is_primary: true,
        }],
        Vec::new(),
        dummy,
    ));
    let service = make_service(paths, backend);

    cx.update(gpui_kit::init);
    let (handle, view) = cx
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
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.update_window(handle, |_, window, cx| {
        window.click("tab-settings", cx);
        window.click("settings-nav-sources", cx);
        window.render_frame(cx);
        assert_eq!(window.find("save-wh-key-btn").disabled(), Some(true));

        view.update(cx, |v, cx| {
            v.set_wallhaven_key_input("demo-key", window, cx);
        });
        window.render_frame(cx);
        assert_eq!(window.find("save-wh-key-btn").disabled(), None);

        window.click("settings-nav-network", cx);
        window.click("proxy-mode-Custom", cx);
        window.render_frame(cx);
        view.update(cx, |v, cx| {
            v.set_proxy_url_input("invalid://bad", window, cx);
        });
        window.render_frame(cx);
        window.click("save-proxy-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("proxy-url-error").is_some());

        view.update(cx, |v, cx| {
            v.set_proxy_url_input("http://127.0.0.1:7890", window, cx);
        });
        window.render_frame(cx);
        assert!(window.try_find("proxy-url-error").is_none());
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
async fn remove_local_folder_supports_undo_toast_and_compact_viewport(cx: &mut TestAppContext) {
    let (root, paths) = make_temp_paths("undo_local_compact");
    let local_dir = root.join("pics");
    std::fs::create_dir_all(&local_dir).unwrap();
    let folder_hash = app_core::stable_hash_hex(&local_dir.display().to_string());
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    let backend = Arc::new(FakeBackend::new(
        vec![MonitorInfo {
            id: "mon-1".into(),
            index: 1,
            width: 1920,
            height: 1080,
            left: 0,
            top: 0,
            is_primary: true,
        }],
        vec![sample_item("bing", "v1", "Valley Mist", 1920, 1080)],
        dummy,
    ));
    let service = make_service(paths, backend);
    service
        .update_config(|cfg| cfg.local_folder_paths.push(local_dir.clone()))
        .unwrap();
    let service_check = service.clone();

    cx.update(gpui_kit::init);
    let (handle, _view) = cx
        .update(|cx| {
            let cache = L1ImageCache::new(DEFAULT_L1_LIMIT_BYTES, cx);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(920.), px(560.)),
                    ))),
                    ..Default::default()
                },
                cx,
                move |window, cx| cx.new(|cx| MainWindow::new(service, cache, None, window, cx)),
            )
        })
        .await
        .expect("open test window");

    cx.update_window(handle, |_, window, cx| {
        cx.set_reduce_motion(true);
        window.render_frame(cx);
        let win_close = window.find("win-close");
        assert!(f32::from(win_close.bounds().size.width) > 0.0);

        window.click("tab-settings", cx);
        window.click("settings-nav-local", cx);
        window.render_frame(cx);
        let remove_id = SharedString::from(format!("remove-local-dir-{folder_hash}"));
        assert!(window.try_find(remove_id.clone()).is_some());

        window.click(remove_id, cx);
        window.render_frame(cx);
        assert!(
            !service_check
                .config()
                .local_folder_paths
                .contains(&local_dir)
        );
        assert!(window.try_find("toast-action-local-folder").is_some());

        window.click("toast-action-local-folder", cx);
        window.render_frame(cx);
        assert!(
            service_check
                .config()
                .local_folder_paths
                .contains(&local_dir)
        );
    })
    .unwrap();

    let _ = std::fs::remove_dir_all(&root);
}
