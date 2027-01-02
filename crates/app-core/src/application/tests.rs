use std::time::{SystemTime, UNIX_EPOCH};

use super::gateway::merge_unique_items;
use super::*;
use app_domain::{RotationSource, ThemeTone};

struct FakeConfigRepo {
    config: Mutex<AppConfig>,
    saves: Mutex<usize>,
    fail_save: Mutex<bool>,
}

impl FakeConfigRepo {
    fn new(config: AppConfig) -> Self {
        Self {
            config: Mutex::new(config),
            saves: Mutex::new(0),
            fail_save: Mutex::new(false),
        }
    }
}

impl ConfigRepository for FakeConfigRepo {
    fn load(&self) -> AppConfig {
        self.config.lock().unwrap().clone()
    }

    fn save(&self, config: &AppConfig) -> Result<(), AppError> {
        if *self.fail_save.lock().unwrap() {
            return Err(AppError::Store("disk full".into()));
        }
        *self.config.lock().unwrap() = config.clone();
        *self.saves.lock().unwrap() += 1;
        Ok(())
    }
}

struct FakeStateRepo {
    state: Mutex<AppState>,
    saves: Mutex<usize>,
}

impl FakeStateRepo {
    fn new(state: AppState) -> Self {
        Self {
            state: Mutex::new(state),
            saves: Mutex::new(0),
        }
    }
}

impl StateRepository for FakeStateRepo {
    fn load(&self) -> AppState {
        self.state.lock().unwrap().clone()
    }

    fn save(&self, state: &AppState) -> Result<(), AppError> {
        *self.state.lock().unwrap() = state.clone();
        *self.saves.lock().unwrap() += 1;
        Ok(())
    }
}

struct FakePlatform {
    fullscreen: Mutex<bool>,
    fail_apply: Mutex<bool>,
    applied: Mutex<Vec<(WallpaperTarget, PathBuf, WallpaperFitMode)>>,
}

impl Default for FakePlatform {
    fn default() -> Self {
        Self {
            fullscreen: Mutex::new(false),
            fail_apply: Mutex::new(false),
            applied: Mutex::new(Vec::new()),
        }
    }
}

impl WallpaperPlatform for FakePlatform {
    fn list_monitors(&self) -> Result<Vec<MonitorInfo>, AppError> {
        Ok(vec![MonitorInfo {
            id: "mon-1".into(),
            index: 1,
            width: 3840,
            height: 2160,
            left: 0,
            top: 0,
            is_primary: true,
        }])
    }

    fn is_user_busy_fullscreen(&self) -> Result<bool, AppError> {
        Ok(*self.fullscreen.lock().unwrap())
    }

    fn apply_wallpaper(
        &self,
        target: WallpaperTarget,
        path: &Path,
        fit: WallpaperFitMode,
    ) -> Result<(), AppError> {
        if *self.fail_apply.lock().unwrap() {
            return Err(AppError::Platform("apply failed".into()));
        }
        self.applied
            .lock()
            .unwrap()
            .push((target, path.to_path_buf(), fit));
        Ok(())
    }

    fn apply_lock_screen(&self, _path: &Path) -> Result<LockScreenOutcome, AppError> {
        if *self.fail_apply.lock().unwrap() {
            return Err(AppError::Platform("apply failed".into()));
        }
        Ok(LockScreenOutcome::default())
    }
}

struct FakeSystem;

impl SystemActions for FakeSystem {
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

struct FakeFeedGateway {
    calls: Mutex<Vec<(FeedSource, Option<String>, String)>>,
    items: Mutex<Vec<CoreWallpaperItem>>,
    applied_hooks: Mutex<Vec<String>>,
    cleared: Mutex<usize>,
    local_folders: Mutex<Vec<Vec<PathBuf>>>,
}

impl FakeFeedGateway {
    fn new(items: Vec<CoreWallpaperItem>) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            items: Mutex::new(items),
            applied_hooks: Mutex::new(Vec::new()),
            cleared: Mutex::new(0),
            local_folders: Mutex::new(Vec::new()),
        }
    }
}

impl FeedGateway for FakeFeedGateway {
    fn fetch(&self, source: FeedSource, query: &FeedQuery) -> Result<FeedPage, AppError> {
        self.calls
            .lock()
            .unwrap()
            .push((source, query.api_key.clone(), query.keyword.clone()));
        Ok(FeedPage {
            items: self.items.lock().unwrap().clone(),
            page: 1,
            has_more: false,
            from_cache: false,
        })
    }
    fn set_local_folders(&self, folders: Vec<PathBuf>) {
        self.local_folders.lock().unwrap().push(folders);
    }
    fn clear_caches(&self) {
        *self.cleared.lock().unwrap() += 1;
    }
    fn reload_proxy(&self, _proxy: &ProxyConfig) -> Result<(), AppError> {
        Ok(())
    }
    fn on_wallpaper_applied(&self, item: &CoreWallpaperItem, _config: &AppConfig) {
        self.applied_hooks.lock().unwrap().push(item.key.clone());
    }
}

struct TestDir(PathBuf);

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_fixture(label: &str) -> (TestDir, AppPaths, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = TestDir(std::env::temp_dir().join(format!("walldeck_app_svc_{label}_{nanos}")));
    let paths = AppPaths::from_roots(root.0.join("roaming"), root.0.join("local"));
    paths.ensure_dirs().unwrap();
    let img = paths.wallpapers_dir.join("sample.jpg");
    std::fs::write(&img, b"img").unwrap();
    (root, paths, img)
}

fn sample_item(provider: &str, id: &str, local_path: PathBuf) -> CoreWallpaperItem {
    CoreWallpaperItem {
        key: format!("{provider}:{id}"),
        provider_id: provider.to_string(),
        id: id.to_string(),
        title: format!("Title {id}"),
        width: 3840,
        height: 2160,
        thumb_url: String::new(),
        full_url: String::new(),
        fallback_full_url: None,
        page_url: String::new(),
        local_path: Some(local_path),
        category: None,
        file_ext: "jpg".to_string(),
        author_name: None,
        author_url: None,
        download_location: None,
    }
}

fn build_service(
    paths: &AppPaths,
    config: AppConfig,
    state: AppState,
    items: Vec<CoreWallpaperItem>,
) -> (
    ApplicationService,
    Arc<FakeConfigRepo>,
    Arc<FakeStateRepo>,
    Arc<FakePlatform>,
    Arc<FakeFeedGateway>,
) {
    let cfg_repo = Arc::new(FakeConfigRepo::new(config));
    let state_repo = Arc::new(FakeStateRepo::new(state));
    let platform = Arc::new(FakePlatform::default());
    let feeds = Arc::new(FakeFeedGateway::new(items));
    let net = NetRuntime::spawn(&ProxyConfig::default()).unwrap();
    let disk_cache = DiskCache::new(paths.thumbs_dir.clone(), paths.wallpapers_dir.clone());
    let service = ApplicationService::new_with_feed_gateway(
        paths.clone(),
        cfg_repo.clone(),
        state_repo.clone(),
        platform.clone(),
        Arc::new(FakeSystem),
        feeds.clone(),
        net,
        disk_cache,
    )
    .unwrap();
    (service, cfg_repo, state_repo, platform, feeds)
}

#[test]
fn rotation_routes_api_keys_and_favorites_source() {
    let (root, paths, img) = temp_fixture("routing");
    let fav_entry = sample_item("unsplash", "fav1", img.clone()).to_entry();
    let mut state = AppState::default();
    state.toggle_favorite(fav_entry.clone());
    let config = AppConfig {
        rotation_source: RotationSource::Pexels,
        pexels_api_key: "px-key".into(),
        unsplash_access_key: "us-key".into(),
        dark_wallpaper_keyword: "night".into(),
        ..AppConfig::default()
    };
    let (service, _cfg_repo, state_repo, platform, feeds) = build_service(
        &paths,
        config,
        state,
        vec![sample_item("pexels", "p1", img)],
    );

    let applied = service.rotate_once(Some(ThemeTone::Dark), false).unwrap();
    assert_eq!(applied.key, "pexels:p1");
    assert_eq!(
        *feeds.calls.lock().unwrap(),
        vec![(FeedSource::Pexels, Some("px-key".into()), "night".into())]
    );
    assert_eq!(*feeds.applied_hooks.lock().unwrap(), vec!["pexels:p1"]);
    assert_eq!(platform.applied.lock().unwrap().len(), 1);
    assert_eq!(*state_repo.saves.lock().unwrap(), 1);

    service
        .update_config_and_schedule(|cfg| {
            cfg.rotation_source = RotationSource::Favorites;
        })
        .unwrap();
    feeds.calls.lock().unwrap().clear();
    let fav_applied = service.rotate_once(None, true).unwrap();
    assert_eq!(fav_applied.key, fav_entry.key);
    assert!(feeds.calls.lock().unwrap().is_empty());
    assert_eq!(service.snapshot().rotation_cursor, 1);

    drop(root);
}

#[test]
fn rotation_handles_fullscreen_blacklist_and_apply_failure() {
    let (root, paths, img) = temp_fixture("failures");
    let config = AppConfig {
        rotation_source: RotationSource::Bing,
        skip_fullscreen: true,
        ..AppConfig::default()
    };
    let (service, _cfg_repo, state_repo, platform, feeds) = build_service(
        &paths,
        config,
        AppState::default(),
        vec![sample_item("bing", "b1", img)],
    );

    *platform.fullscreen.lock().unwrap() = true;
    assert!(matches!(
        service.rotate_once(None, true),
        Err(AppError::FullscreenBusy)
    ));
    assert!(feeds.calls.lock().unwrap().is_empty());

    *platform.fullscreen.lock().unwrap() = false;
    *platform.fail_apply.lock().unwrap() = true;
    assert!(matches!(
        service.rotate_once(None, true),
        Err(AppError::Platform(_))
    ));
    assert!(feeds.applied_hooks.lock().unwrap().is_empty());
    assert_eq!(*state_repo.saves.lock().unwrap(), 0);
    assert!(service.snapshot().state.current.is_none());

    *platform.fail_apply.lock().unwrap() = false;
    service.blacklist_key("bing:b1").unwrap();
    assert!(matches!(
        service.rotate_once(None, false),
        Err(AppError::EmptyFeed)
    ));

    drop(root);
}

#[test]
fn failed_save_and_invalid_proxy_do_not_mutate_memory() {
    let (root, paths, _img) = temp_fixture("atomicity");
    let config = AppConfig {
        proxy_mode: app_domain::ProxyMode::Direct,
        custom_proxy_url: String::new(),
        ..AppConfig::default()
    };
    let (service, cfg_repo, _state_repo, _platform, _feeds) =
        build_service(&paths, config, AppState::default(), Vec::new());

    assert!(matches!(
        service.apply_proxy_settings(app_domain::ProxyMode::Custom, Some(String::new())),
        Err(AppError::InvalidProxy(_))
    ));
    assert_eq!(
        service.snapshot().config.proxy_mode,
        app_domain::ProxyMode::Direct
    );
    assert_eq!(*cfg_repo.saves.lock().unwrap(), 0);

    *cfg_repo.fail_save.lock().unwrap() = true;
    assert!(matches!(
        service.update_config(|cfg| cfg.proxy_mode = app_domain::ProxyMode::System),
        Err(AppError::Store(_))
    ));
    assert_eq!(
        service.snapshot().config.proxy_mode,
        app_domain::ProxyMode::Direct
    );

    drop(root);
}

#[test]
fn apply_prev_history_preserves_state_when_missing_or_apply_fails() {
    let (root, paths, img) = temp_fixture("prev_history");
    let missing_img = paths.wallpapers_dir.join("deleted.jpg");
    let mut state = AppState::default();
    let entry_old = sample_item("bing", "old", missing_img.clone()).to_entry();
    let entry_new = sample_item("bing", "new", img.clone()).to_entry();
    state.record_applied(entry_old, missing_img.clone(), "全部屏幕", 100);
    state.record_applied(entry_new, img, "全部屏幕", 200);
    let (service, _cfg_repo, state_repo, platform, _feeds) =
        build_service(&paths, AppConfig::default(), state, Vec::new());

    // Missing file must error without advancing cursor or saving.
    assert!(matches!(service.apply_prev_history(), Err(AppError::Io(_))));
    assert_eq!(service.snapshot().state.history_cursor, Some(0));
    assert_eq!(*state_repo.saves.lock().unwrap(), 0);

    // Recreate file, fail platform apply -> cursor still unchanged.
    std::fs::write(&missing_img, b"img").unwrap();
    *platform.fail_apply.lock().unwrap() = true;
    assert!(matches!(
        service.apply_prev_history(),
        Err(AppError::Platform(_))
    ));
    assert_eq!(service.snapshot().state.history_cursor, Some(0));
    assert_eq!(*state_repo.saves.lock().unwrap(), 0);

    // Succeed -> cursor moves and state persists.
    *platform.fail_apply.lock().unwrap() = false;
    let restored = service.apply_prev_history().unwrap().unwrap();
    assert_eq!(restored.entry.key, "bing:old");
    assert_eq!(service.snapshot().state.history_cursor, Some(1));
    assert_eq!(*state_repo.saves.lock().unwrap(), 1);

    drop(root);
}

#[test]
fn update_config_and_schedule_syncs_api_keys_and_folders() {
    let (root, paths, _img) = temp_fixture("schedule_sync");
    let (service, _cfg_repo, _state_repo, _platform, feeds) = build_service(
        &paths,
        AppConfig::default(),
        AppState::default(),
        Vec::new(),
    );

    let folder = root.0.join("custom_wallpapers");
    service
        .update_config_and_schedule(|cfg| {
            cfg.wallhaven_api_key = "new-key".into();
            cfg.local_folder_paths = vec![folder.clone()];
        })
        .unwrap();

    assert_eq!(*feeds.cleared.lock().unwrap(), 1);
    assert_eq!(*feeds.local_folders.lock().unwrap(), vec![vec![folder]]);

    drop(root);
}

#[test]
fn merge_unique_items_dedups_and_preserves_order() {
    let p = PathBuf::from("x.jpg");
    let a = sample_item("bing", "a", p.clone());
    let b = sample_item("bing-archive", "b", p.clone());
    let a_dup = sample_item("bing-archive", "a", p.clone());
    let c = sample_item("bing-archive", "c", p);

    let merged = merge_unique_items([a, b, a_dup, c], |item| item.id.clone());
    let keys: Vec<_> = merged.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys, vec!["bing:a", "bing-archive:b", "bing-archive:c"]);
}

#[test]
fn apply_lock_screen_cleans_old_and_rolls_back_on_error() {
    let (root, paths, _img) = temp_fixture("lockscreen_cleanup");
    let png_path = paths.wallpapers_dir.join("real.png");
    image::RgbImage::from_pixel(16, 9, image::Rgb([30, 60, 120]))
        .save(&png_path)
        .unwrap();
    let stale = paths.lockscreen_dir.join("lockscreen_old.png");
    std::fs::write(&stale, b"stale").unwrap();

    let (service, _cfg_repo, _state_repo, platform, _feeds) = build_service(
        &paths,
        AppConfig::default(),
        AppState::default(),
        Vec::new(),
    );

    // Failure removes newly staged file and leaves previous files untouched.
    *platform.fail_apply.lock().unwrap() = true;
    assert!(matches!(
        service.apply_lock_screen(&png_path),
        Err(AppError::Platform(_))
    ));
    let entries_after_fail: Vec<_> = std::fs::read_dir(&paths.lockscreen_dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries_after_fail, vec!["lockscreen_old.png"]);

    // Success retains only the newly staged file and removes stale copies.
    *platform.fail_apply.lock().unwrap() = false;
    service.apply_lock_screen(&png_path).unwrap();
    let entries_after_ok: Vec<_> = std::fs::read_dir(&paths.lockscreen_dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries_after_ok.len(), 1);
    assert_ne!(entries_after_ok[0], "lockscreen_old.png");

    drop(root);
}

#[test]
fn phase1_service_summaries_and_lock_screen_guard() {
    let (root, paths, img) = temp_fixture("phase1_summaries");
    let mut config = AppConfig {
        rotation_enabled: true,
        rotation_interval: app_domain::RotationInterval::Hour1,
        ..AppConfig::default()
    };
    config.sanitize();

    let mut state = AppState::default();
    let current_item = sample_item("bing", "cur", img.clone());
    let mut current_entry = current_item.to_entry();
    current_entry.page_url = "https://example.com/cur".to_string();
    state.record_applied(current_entry, img.clone(), "All", 100);
    let lock_entry = sample_item("wallhaven", "lock", img.clone()).to_entry();
    state.record_lock_screen(lock_entry, img, 110);
    state.push_recent_search("sunset");
    state.push_recent_search("ocean");
    state.blacklist.insert("bing:z".to_string());
    state.blacklist.insert("bing:a".to_string());

    let (service, _cfg_repo, _state_repo, _platform, _feeds) =
        build_service(&paths, config, state, Vec::new());

    let monitors = service.monitors();
    assert_eq!(monitors.len(), 1);
    assert_eq!(monitors[0].id, "mon-1");
    assert_eq!(monitors[0].width, 3840);
    assert_eq!(monitors[0].height, 2160);
    assert!(service.has_recent_searches());
    assert_eq!(service.recent_searches(), vec!["ocean", "sunset"]);
    assert_eq!(service.sorted_blacklist(), vec!["bing:a", "bing:z"]);
    assert_eq!(
        service.current_record().map(|rec| rec.entry.key),
        Some("bing:cur".to_string())
    );
    assert!(!service.is_rotation_paused());
    assert!(service.toggle_pause());
    assert!(service.is_rotation_paused());

    let summary = service.sidebar_summary();
    assert_eq!(summary.favorites_count, 0);
    assert_eq!(summary.history_count, 1);
    assert_eq!(summary.current_key.as_deref(), Some("bing:cur"));
    assert_eq!(summary.current_provider_id.as_deref(), Some("bing"));
    assert_eq!(
        summary.current_source_link.as_deref(),
        Some("https://example.com/cur")
    );
    assert_eq!(summary.lock_screen_title.as_deref(), Some("Title lock"));
    assert!(summary.rotation_enabled);
    assert!(summary.rotation_paused);
    assert_eq!(
        summary.rotation_interval,
        app_domain::RotationInterval::Hour1
    );

    assert!(!service.is_lock_screen_applying());
    let guard = service
        .try_acquire_lock_screen()
        .expect("first lock screen acquire should succeed");
    assert!(service.is_lock_screen_applying());
    assert!(service.try_acquire_lock_screen().is_none());
    drop(guard);
    assert!(!service.is_lock_screen_applying());
    assert!(service.try_acquire_lock_screen().is_some());

    drop(root);
}
