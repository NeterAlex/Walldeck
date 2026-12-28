use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use app_core::{
    CacheStats, CoreError, EvictionReport, FeedPage, FeedQuery, RotationScheduler, WallpaperItem,
};
use app_platform::{MonitorInfo, WallpaperTarget};
use app_store::{AppConfig, AppPaths, AppState, WallpaperFitMode};
use app_ui::{
    AppBackend, DEFAULT_L1_LIMIT_BYTES, L1ImageCache, MainWindow, NavTab, SharedAppData,
};
use gpui_kit::test::{TestAppContextExt, TestWindowExt};
use gpui_kit::{
    AppContext, Bounds, ScrollDelta, TestAppContext, WindowBounds, WindowOptions, point, px, size,
};

struct FakeBackend {
    monitors: Vec<MonitorInfo>,
    bing_items: Vec<WallpaperItem>,
    fail_bing: Mutex<Option<CoreError>>,
    applied: Mutex<Vec<(WallpaperTarget, PathBuf)>>,
    applied_hooks: Mutex<Vec<String>>,
    dummy_file: PathBuf,
}

impl FakeBackend {
    fn new(monitors: Vec<MonitorInfo>, bing_items: Vec<WallpaperItem>, dummy_file: PathBuf) -> Self {
        Self {
            monitors,
            bing_items,
            fail_bing: Mutex::new(None),
            applied: Mutex::new(Vec::new()),
            applied_hooks: Mutex::new(Vec::new()),
            dummy_file,
        }
    }

    fn set_bing_error(&self, err: CoreError) {
        *self.fail_bing.lock().unwrap() = Some(err);
    }

    fn applied_calls(&self) -> Vec<(WallpaperTarget, PathBuf)> {
        self.applied.lock().unwrap().clone()
    }

    fn applied_hook_keys(&self) -> Vec<String> {
        self.applied_hooks.lock().unwrap().clone()
    }
}

impl AppBackend for FakeBackend {
    fn list_monitors(&self) -> Vec<MonitorInfo> {
        self.monitors.clone()
    }

    fn is_user_busy_fullscreen(&self) -> bool {
        false
    }

    fn fetch_bing(&self, _query: &FeedQuery) -> Result<FeedPage, CoreError> {
        if let Some(err) = self.fail_bing.lock().unwrap().take() {
            return Err(err);
        }
        Ok(FeedPage {
            items: self.bing_items.clone(),
            page: 1,
            has_more: false,
            from_cache: false,
        })
    }

    fn fetch_wallhaven(&self, _query: &FeedQuery) -> Result<FeedPage, CoreError> {
        Ok(FeedPage {
            items: vec![sample_item("wallhaven", "wh1", "Cyber Dawn", 3840, 2160)],
            page: 1,
            has_more: false,
            from_cache: false,
        })
    }

    fn fetch_pexels(&self, query: &FeedQuery) -> Result<FeedPage, CoreError> {
        if query.api_key.as_deref().is_none_or(|k| k.is_empty()) {
            return Err(CoreError::ApiKeyRequired("请先在设置中填写 Pexels API Key"));
        }
        Ok(FeedPage {
            items: Vec::new(),
            page: 1,
            has_more: false,
            from_cache: false,
        })
    }

    fn fetch_unsplash(&self, _query: &FeedQuery) -> Result<FeedPage, CoreError> {
        let mut item = sample_item("unsplash", "u1", "Alpine Lake", 4000, 2250);
        item.author_name = Some("Alex Chen".into());
        item.author_url = Some("https://unsplash.com/@alex?utm_source=walldeck".into());
        item.download_location = Some("https://api.unsplash.com/photos/u1/download".into());
        Ok(FeedPage {
            items: vec![item],
            page: 1,
            has_more: false,
            from_cache: false,
        })
    }

    fn fetch_local(&self, _query: &FeedQuery) -> Result<FeedPage, CoreError> {
        Ok(FeedPage {
            items: Vec::new(),
            page: 1,
            has_more: false,
            from_cache: false,
        })
    }

    fn set_local_folders(&self, _folders: Vec<PathBuf>) {}

    fn ensure_thumbnail(&self, _item: &WallpaperItem, _limit_bytes: u64) -> Result<PathBuf, CoreError> {
        Err(CoreError::Decode("no thumb in headless test".into()))
    }

    fn ensure_original(
        &self,
        _item: &WallpaperItem,
        _limit_bytes: u64,
        _protected: &HashSet<PathBuf>,
    ) -> Result<PathBuf, CoreError> {
        Ok(self.dummy_file.clone())
    }

    fn apply_wallpaper(
        &self,
        target: WallpaperTarget,
        path: &Path,
        _fit: WallpaperFitMode,
    ) -> Result<(), CoreError> {
        self.applied.lock().unwrap().push((target, path.to_path_buf()));
        Ok(())
    }

    fn on_wallpaper_applied(&self, item: &WallpaperItem, _config: &AppConfig) {
        self.applied_hooks.lock().unwrap().push(item.key.clone());
    }

    fn probe_luminance(&self, _item: &WallpaperItem, _thumb_limit_bytes: u64) -> Option<f32> {
        Some(0.75)
    }

    fn cache_stats(&self, _protected: &HashSet<PathBuf>) -> CacheStats {
        CacheStats::default()
    }

    fn clear_cache(&self, _protected: &HashSet<PathBuf>) -> (EvictionReport, EvictionReport) {
        (EvictionReport::default(), EvictionReport::default())
    }

    fn reload_proxy(&self, _config: &AppConfig) -> Result<(), CoreError> {
        Ok(())
    }

    fn clear_feed_caches(&self) {}

    fn apply_autostart(&self, _enabled: bool) -> Result<(), CoreError> {
        Ok(())
    }

    fn open_logs_dir(&self, _logs_dir: &Path) -> Result<(), CoreError> {
        Ok(())
    }

    fn open_external_url(&self, _url: &str) -> Result<(), CoreError> {
        Ok(())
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

fn make_temp_paths(label: &str) -> (PathBuf, AppPaths) {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("walldeck_ui_test_{label}_{nanos}"));
    let paths = AppPaths::from_roots(root.join("roaming"), root.join("local"));
    paths.ensure_dirs().unwrap();
    let dummy = paths.wallpapers_dir.join("dummy.jpg");
    std::fs::write(&dummy, b"img").unwrap();
    (root, paths)
}

fn make_shared(paths: AppPaths, monitors: Vec<MonitorInfo>) -> Arc<Mutex<SharedAppData>> {
    Arc::new(Mutex::new(SharedAppData {
        paths,
        config: AppConfig::default(),
        state: AppState::default(),
        monitors,
        scheduler: RotationScheduler::new(true, Duration::from_secs(3600), Instant::now()),
        rotation_cursor: 0,
    }))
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
    let shared = make_shared(paths, monitors);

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
                move |window, cx| {
                    cx.new(|cx| MainWindow::new(shared, backend, cache, None, window, cx))
                },
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("card-bing:b1").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        assert_eq!(window.find("active-tab-title").label(), Some(NavTab::Bing.label()));
        assert!(window.try_find("card-bing:b1").is_some());

        window.click("tab-wallhaven", cx);
        assert_eq!(window.find("active-tab-title").label(), Some(NavTab::Wallhaven.label()));

        window.click("tab-local", cx);
        assert_eq!(window.find("active-tab-title").label(), Some(NavTab::Local.label()));
        assert!(window.try_find("gallery-empty-state").is_some());

        window.click("tab-favorites", cx);
        assert_eq!(window.find("active-tab-title").label(), Some(NavTab::Favorites.label()));

        window.click("tab-history", cx);
        assert_eq!(window.find("active-tab-title").label(), Some(NavTab::History.label()));

        window.click("tab-settings", cx);
        assert_eq!(window.find("active-tab-title").label(), Some(NavTab::Settings.label()));
        assert!(window.try_find("clear-cache-btn").is_some());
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
    let shared = make_shared(paths, monitors);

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
                move |window, cx| {
                    cx.new(|cx| MainWindow::new(shared, backend, cache, None, window, cx))
                },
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

        window.click("banner-proxy-btn", cx);
        assert_eq!(window.find("active-tab-title").label(), Some(NavTab::Settings.label()));

        window.click("banner-local-btn", cx);
        assert_eq!(window.find("active-tab-title").label(), Some(NavTab::Local.label()));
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
    let shared = make_shared(paths, monitors);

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
                move |window, cx| {
                    cx.new(|cx| MainWindow::new(shared, backend, cache, None, window, cx))
                },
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
        assert!(window.try_find("picker-target-monitor-1").is_some());
        assert!(window.try_find("picker-target-monitor-2").is_some());
        assert!(window.try_find("picker-target-span").is_some());
        window.click("picker-target-monitor-2", cx);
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
    let shared = make_shared(paths, monitors);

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
                move |window, cx| {
                    cx.new(|cx| MainWindow::new(shared, backend, cache, None, window, cx))
                },
            )
        })
        .await
        .expect("open test window");

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("apply-bing:s1").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.click("download-bing:s1", cx);
        window.click("apply-bing:s1", cx);
        // Single monitor skips the picker dialog.
        assert!(window.try_find("monitor-picker-overlay").is_none());
        window.click("fav-bing:s1", cx);
        window.click("tab-favorites", cx);
        assert!(window.try_find("card-bing:s1").is_some());
        window.click("ban-bing:s1", cx);
        window.click("tab-bing", cx);
        assert!(window.try_find("card-bing:s1").is_none());
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |_, _| {
        std::fs::read_dir(&downloads_dir)
            .is_ok_and(|mut entries| entries.next().is_some())
    })
    .await;
    let downloaded = std::fs::read_dir(&downloads_dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(std::fs::read(downloaded).unwrap(), b"img");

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
    let shared = make_shared(paths, monitors);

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
                move |window, cx| {
                    cx.new(|cx| MainWindow::new(shared, backend, cache, None, window, cx))
                },
            )
        })
        .await
        .expect("open test window");

    cx.update_window(handle, |_, window, cx| {
        window.click("tab-pexels", cx);
        assert_eq!(window.find("active-tab-title").label(), Some(NavTab::Pexels.label()));
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("status-banner").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.click("tab-unsplash", cx);
        assert_eq!(window.find("active-tab-title").label(), Some(NavTab::Unsplash.label()));
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("attr-unsplash:u1").is_some()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        assert_eq!(
            window.find("attr-unsplash:u1").label(),
            Some("Photo by Alex Chen · Unsplash")
        );
        window.click("apply-unsplash:u1", cx);
        window.click("tab-settings", cx);
        assert!(window.try_find("backdrop-mode-Mica").is_some());
        assert!(window.try_find("backdrop-mode-Acrylic").is_some());
        // Scroll down the settings container so the Appearance section enters the viewport.
        window.scroll(
            "settings-scroll",
            ScrollDelta::Lines(point(0.0, -15.0)),
            cx,
        );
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
