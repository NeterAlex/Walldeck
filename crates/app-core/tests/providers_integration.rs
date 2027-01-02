use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use app_core::{
    BING_ARCHIVE_MIN_YM, BingArchiveProvider, BingProvider, CoreError, DiskCache, FeedQuery,
    KonachanProvider, LocalFolderProvider, NetRuntime, PexelsProvider, ProxyConfig, RetryPolicy,
    UnsplashProvider, WallhavenProvider, WallpaperProvider,
};
use app_domain::{ProxyMode, WallhavenSorting};
use image::{Rgb, RgbImage};

struct MockServer {
    base_url: String,
    addr: SocketAddr,
    hit_count: Arc<AtomicUsize>,
    shutdown: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_secs(1));
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn spawn_mock_server<F>(handler: F) -> MockServer
where
    F: Fn(&str, &str, usize) -> (&'static str, &'static str, &'static str, Vec<u8>)
        + Send
        + Sync
        + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    let addr = listener.local_addr().expect("mock server local_addr");
    let hit_count = Arc::new(AtomicUsize::new(0));
    let hit_clone = hit_count.clone();
    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_clone = shutdown.clone();
    let handler = Arc::new(handler);

    let handle = thread::spawn(move || {
        for accepted in listener.incoming() {
            if shutdown_clone.load(Ordering::Acquire) {
                break;
            }
            let Ok(mut stream) = accepted else {
                continue;
            };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 4096];
            let Ok(n) = stream.read(&mut buf) else {
                continue;
            };
            if n == 0 {
                continue;
            }
            let raw = String::from_utf8_lossy(&buf[..n]).into_owned();
            let first_line = raw.lines().next().unwrap_or("");
            let path = first_line.split_whitespace().nth(1).unwrap_or("/");
            let hit = hit_clone.fetch_add(1, Ordering::SeqCst) + 1;
            let (status, content_type, extra_hdr, body) = handler(path, &raw, hit);
            let header = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n{extra_hdr}\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&body);
            let _ = stream.flush();
        }
    });

    MockServer {
        base_url: format!("http://{addr}"),
        addr,
        hit_count,
        shutdown,
        handle: Some(handle),
    }
}

struct TestDir(std::path::PathBuf);

impl TestDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before UNIX_EPOCH")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("walldeck_core_it_{label}_{nanos}"));
        std::fs::create_dir_all(&dir).expect("create integration test dir");
        Self(dir)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn direct_net() -> NetRuntime {
    NetRuntime::spawn(&ProxyConfig {
        mode: ProxyMode::Direct,
        custom_url: String::new(),
    })
    .expect("spawn direct NetRuntime")
}

#[test]
fn bing_parses_uhd_caches_and_falls_back_to_1080p() {
    let jpg_bytes: Vec<u8> = {
        let img = RgbImage::from_pixel(16, 9, Rgb([20, 80, 160]));
        let mut cursor = std::io::Cursor::new(Vec::new());
        img.write_to(&mut cursor, image::ImageFormat::Jpeg).unwrap();
        cursor.into_inner()
    };
    let jpg_clone = jpg_bytes.clone();

    let server = spawn_mock_server(move |path, _raw, _hit| {
        if path.starts_with("/HPImageArchive.aspx") {
            let body = r#"{
                "images": [{
                    "startdate": "20261228",
                    "hsh": "abcdef1234567890",
                    "url": "/th?id=OHR.AlpinePeak_1920x1080.jpg",
                    "urlbase": "/th?id=OHR.AlpinePeak",
                    "title": "雪山晨光",
                    "copyright": "Alpine Peak (© Bing)",
                    "copyrightlink": "https://www.bing.com/search?q=alpine"
                }]
            }"#;
            ("200 OK", "application/json", "", body.as_bytes().to_vec())
        } else if path.contains("_UHD.jpg") {
            ("404 Not Found", "text/plain", "", b"no uhd".to_vec())
        } else if path.contains("_1920x1080.jpg") {
            ("200 OK", "image/jpeg", "", jpg_clone.clone())
        } else {
            ("404 Not Found", "text/plain", "", b"missing".to_vec())
        }
    });

    let net = direct_net();
    let provider = BingProvider::with_base_url(net.clone(), &server.base_url, "zh-CN");
    let query = FeedQuery::default();

    let first = net
        .block_on({
            let p = provider.clone();
            let q = query.clone();
            async move { p.fetch_featured(&q).await }
        })
        .unwrap()
        .unwrap();
    assert!(!first.from_cache);
    assert_eq!(first.items.len(), 1);
    assert!(first.items[0].full_url.contains("_UHD.jpg"));
    assert_eq!(first.items[0].width, 3840);
    assert_eq!(first.items[0].title, "雪山晨光");

    let second = net
        .block_on({
            let p = provider;
            let q = query;
            async move { p.fetch_featured(&q).await }
        })
        .unwrap()
        .unwrap();
    assert!(second.from_cache);
    assert_eq!(server.hit_count.load(Ordering::SeqCst), 1);

    // Verify L3 download fallback from 404 UHD -> 200 1080p.
    let dir = TestDir::new("bing_fb");
    let cache = DiskCache::new(dir.0.join("thumbs"), dir.0.join("wallpapers"));
    let path = cache
        .ensure_original(&net, &first.items[0], 100 * 1024 * 1024, &HashSet::new())
        .unwrap();
    assert!(path.is_file());
    assert_eq!(std::fs::read(&path).unwrap(), jpg_bytes);

    net.shutdown();
}

#[test]
fn wallhaven_enforces_sfw_sends_byok_header_and_recovers_from_429() {
    let saw_key_header = Arc::new(AtomicUsize::new(0));
    let saw_key_clone = saw_key_header.clone();

    let server = spawn_mock_server(move |path, raw, hit| {
        if raw.to_ascii_lowercase().contains("x-api-key: secret-key") {
            saw_key_clone.fetch_add(1, Ordering::SeqCst);
        }
        if hit == 1 {
            return (
                "429 Too Many Requests",
                "text/plain",
                "Retry-After: 1\r\n",
                b"slow down".to_vec(),
            );
        }
        assert!(
            path.contains("atleast=1920x1080"),
            "missing atleast: {path}"
        );
        assert!(path.contains("ratios=16x9"), "missing ratios: {path}");
        assert!(
            path.contains("purity=100"),
            "missing forced SFW purity: {path}"
        );
        let body = r#"{
            "data": [{
                "id": "z8x9c0",
                "url": "https://wallhaven.cc/w/z8x9c0",
                "category": "general",
                "dimension_x": 3840,
                "dimension_y": 2160,
                "file_type": "image/png",
                "path": "https://w.wallhaven.cc/full/z8/wallhaven-z8x9c0.png",
                "thumbs": {
                    "large": "https://th.wallhaven.cc/lg/z8/z8x9c0.jpg",
                    "original": "https://th.wallhaven.cc/orig/z8/z8x9c0.jpg"
                }
            }],
            "meta": { "current_page": 1, "last_page": 3 }
        }"#;
        ("200 OK", "application/json", "", body.as_bytes().to_vec())
    });

    let net = direct_net();
    let provider = WallhavenProvider::with_base_url(
        net.clone(),
        &server.base_url,
        RetryPolicy {
            max_retries: 2,
            base_delay_secs: 1,
            max_delay_secs: 2,
        },
    );

    // Without API key, purity="110" must be downgraded to "100".
    let query = FeedQuery {
        min_width: 1920,
        min_height: 1080,
        ratio: Some("16x9".to_string()),
        sorting: WallhavenSorting::Toplist,
        purity: "110".to_string(),
        api_key: None,
        ..FeedQuery::default()
    };

    let page = net
        .block_on({
            let p = provider.clone();
            let q = query.clone();
            async move { p.fetch_featured(&q).await }
        })
        .unwrap()
        .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].file_ext, "png");
    assert!(page.has_more);
    assert_eq!(
        server.hit_count.load(Ordering::SeqCst),
        2,
        "expected 429 retry"
    );

    // With BYOK key, X-API-Key header should be attached.
    let keyed_query = FeedQuery {
        purity: "100".to_string(),
        api_key: Some("secret-key".to_string()),
        ..query
    };
    let _ = net
        .block_on({
            let p = provider;
            async move { p.fetch_featured(&keyed_query).await }
        })
        .unwrap()
        .unwrap();
    assert_eq!(saw_key_header.load(Ordering::SeqCst), 1);

    net.shutdown();
}

#[test]
fn local_provider_filters_by_header_dims_and_generates_l2_thumb() {
    let dir = TestDir::new("local");
    let lib_dir = dir.0.join("library");
    std::fs::create_dir_all(&lib_dir).unwrap();

    // Valid landscape 1920x1080.
    let good = lib_dir.join("mountain_4k.png");
    RgbImage::from_pixel(1920, 1080, Rgb([40, 120, 80]))
        .save(&good)
        .unwrap();
    // Low-res landscape 800x450 (filtered out).
    RgbImage::from_pixel(800, 450, Rgb([10, 10, 10]))
        .save(lib_dir.join("tiny.jpg"))
        .unwrap();
    // Portrait 1080x1920 (filtered out).
    RgbImage::from_pixel(1080, 1920, Rgb([200, 100, 50]))
        .save(lib_dir.join("portrait.png"))
        .unwrap();

    let net = direct_net();
    let provider = LocalFolderProvider::new(vec![lib_dir]);
    let query = FeedQuery {
        min_width: 1920,
        min_height: 1080,
        ..FeedQuery::default()
    };
    let page = net
        .block_on(async move { provider.fetch_featured(&query).await })
        .unwrap()
        .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].title, "mountain_4k");

    let cache = DiskCache::new(dir.0.join("thumbs"), dir.0.join("wallpapers"));
    let thumb_path = cache
        .ensure_thumbnail(&net, &page.items[0], 10 * 1024 * 1024)
        .unwrap();
    let (tw, th) = image::image_dimensions(&thumb_path).unwrap();
    assert!(tw <= 640 && th > 0, "unexpected thumb size {tw}x{th}");

    net.shutdown();
}

#[test]
#[ignore = "requires live internet access"]
fn live_bing_fetch_via_system_proxy() {
    let net = NetRuntime::spawn(&ProxyConfig::default()).unwrap();
    let provider = BingProvider::new(net.clone());
    let page = net
        .block_on(async move { provider.fetch_featured(&FeedQuery::default()).await })
        .unwrap()
        .unwrap();
    assert!(!page.items.is_empty());
    net.shutdown();
}

#[test]
fn pexels_requires_byok_and_maps_attribution() {
    let saw_auth = Arc::new(AtomicUsize::new(0));
    let saw_auth_clone = saw_auth.clone();

    let server = spawn_mock_server(move |path, raw, _hit| {
        if raw.to_ascii_lowercase().contains("authorization: px-key") {
            saw_auth_clone.fetch_add(1, Ordering::SeqCst);
        }
        assert!(path.starts_with("/v1/curated"), "unexpected path: {path}");
        let body = r#"{
            "page": 1,
            "next_page": "https://api.pexels.com/v1/curated?page=2",
            "photos": [{
                "id": 9001,
                "width": 3840,
                "height": 2160,
                "url": "https://www.pexels.com/photo/9001/",
                "photographer": "Jane Doe",
                "photographer_url": "https://www.pexels.com/@janedoe",
                "alt": "Calm Ocean",
                "src": {
                    "original": "https://images.pexels.com/photos/9001/original.jpg",
                    "large": "https://images.pexels.com/photos/9001/large.jpg"
                }
            }, {
                "id": 9002,
                "width": 1080,
                "height": 1920,
                "url": "https://www.pexels.com/photo/9002/",
                "photographer": "Bob",
                "photographer_url": "",
                "alt": "Portrait",
                "src": { "original": "https://images.pexels.com/photos/9002/p.jpg", "large": "" }
            }]
        }"#;
        ("200 OK", "application/json", "", body.as_bytes().to_vec())
    });

    let net = direct_net();
    let provider =
        PexelsProvider::with_base_url(net.clone(), &server.base_url, RetryPolicy::default());

    let missing = net
        .block_on({
            let p = provider.clone();
            async move { p.fetch_featured(&FeedQuery::default()).await }
        })
        .unwrap();
    assert!(matches!(missing, Err(CoreError::ApiKeyRequired(_))));

    let query = FeedQuery {
        api_key: Some("px-key".into()),
        min_width: 1920,
        min_height: 1080,
        ..FeedQuery::default()
    };
    let page = net
        .block_on({
            let p = provider;
            async move { p.fetch_featured(&query).await }
        })
        .unwrap()
        .unwrap();
    assert_eq!(saw_auth.load(Ordering::SeqCst), 1);
    assert_eq!(page.items.len(), 1, "portrait photo must be filtered out");
    assert_eq!(page.items[0].author_name.as_deref(), Some("Jane Doe"));
    assert_eq!(page.items[0].title, "Calm Ocean");
    assert!(page.has_more);

    net.shutdown();
}

#[test]
fn unsplash_requires_byok_adds_utm_and_reports_download_event() {
    let dl_hits = Arc::new(AtomicUsize::new(0));
    let dl_hits_clone = dl_hits.clone();
    let base_holder = Arc::new(OnceLock::<String>::new());
    let base_clone = base_holder.clone();

    let server = spawn_mock_server(move |path, raw, _hit| {
        assert!(
            raw.to_ascii_lowercase()
                .contains("authorization: client-id un-key"),
            "missing Client-ID header: {raw}"
        );
        if path.starts_with("/photos/u1/download") {
            dl_hits_clone.fetch_add(1, Ordering::SeqCst);
            return (
                "200 OK",
                "application/json",
                "",
                br#"{"url":"ok"}"#.to_vec(),
            );
        }
        let base = base_clone.get().map(String::as_str).unwrap_or("");
        let body = format!(
            r#"[{{
                "id": "u1",
                "width": 4000,
                "height": 2250,
                "description": null,
                "alt_description": "Mist over mountains",
                "urls": {{
                    "raw": "https://images.unsplash.com/photo-u1",
                    "full": "https://images.unsplash.com/photo-u1-full",
                    "regular": "https://images.unsplash.com/photo-u1-reg",
                    "small": "https://images.unsplash.com/photo-u1-sm"
                }},
                "links": {{
                    "html": "https://unsplash.com/photos/u1",
                    "download_location": "{base}/photos/u1/download?ixid=1"
                }},
                "user": {{
                    "name": "Alex Chen",
                    "links": {{ "html": "https://unsplash.com/@alex" }}
                }}
            }}]"#
        );
        ("200 OK", "application/json", "", body.into_bytes())
    });
    let _ = base_holder.set(server.base_url.clone());

    let net = direct_net();
    let provider =
        UnsplashProvider::with_base_url(net.clone(), &server.base_url, RetryPolicy::default());

    let missing = net
        .block_on({
            let p = provider.clone();
            async move { p.fetch_featured(&FeedQuery::default()).await }
        })
        .unwrap();
    assert!(matches!(missing, Err(CoreError::ApiKeyRequired(_))));

    let query = FeedQuery {
        api_key: Some("un-key".into()),
        min_width: 1920,
        min_height: 1080,
        ..FeedQuery::default()
    };
    let page = net
        .block_on({
            let p = provider.clone();
            async move { p.fetch_featured(&query).await }
        })
        .unwrap()
        .unwrap();
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.author_name.as_deref(), Some("Alex Chen"));
    assert!(item.page_url.contains("utm_source=walldeck"));
    assert!(
        item.author_url
            .as_deref()
            .unwrap()
            .contains("utm_source=walldeck")
    );

    let dl_loc = item.download_location.clone().unwrap();
    net.block_on({
        let p = provider;
        async move { p.trigger_download_event(&dl_loc, "un-key").await }
    })
    .unwrap()
    .unwrap();
    assert_eq!(dl_hits.load(Ordering::SeqCst), 1);

    net.shutdown();
}

#[test]
fn konachan_enforces_sfw_filters_dims_and_handles_429() {
    let server = spawn_mock_server(move |path, _raw, hit| {
        if hit == 1 {
            return (
                "429 Too Many Requests",
                "text/plain",
                "Retry-After: 1\r\n",
                b"rate limited".to_vec(),
            );
        }
        if path == "/sample/101.png" {
            // Large PNG (>180 KB) must be downscaled to <=640px JPEG even when saved as `.tmp`.
            let mut png = Vec::new();
            let img = RgbImage::from_fn(1200, 675, |x, y| {
                Rgb([
                    (((x * 17) ^ (y * 31)) & 0xff) as u8,
                    ((x * 29 + y * 13) & 0xff) as u8,
                    (((x * 7) ^ (y * 43)) & 0xff) as u8,
                ])
            });
            image::DynamicImage::ImageRgb8(img)
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            assert!(png.len() > 180 * 1024);
            return ("200 OK", "image/png", "", png);
        }
        assert!(
            path.starts_with("/post.json?limit=40&page=1&tags="),
            "bad path: {path}"
        );
        assert!(
            path.contains("rating%3Asafe"),
            "missing rating:safe: {path}"
        );
        assert!(
            !path.contains("explicit"),
            "user must not override rating: {path}"
        );
        assert!(
            !path.contains("-rating"),
            "user must not negate rating:safe: {path}"
        );

        let mut posts = vec![
            r#"{"id":101,"tags":"highres scenery sunset_sky","file_ext":"png","file_url":"//konachan.net/image/101.png","sample_url":"https://konachan.net/sample/101.jpg","jpeg_url":"https://konachan.net/jpeg/101.jpg","rating":"s","status":"active","is_held":false,"width":3840,"height":2160}"#.to_string(),
            r#"{"id":102,"tags":"unsafe","file_ext":"jpg","file_url":"https://konachan.net/image/102.jpg","sample_url":"https://konachan.net/sample/102.jpg","rating":"q","status":"active","is_held":false,"width":3840,"height":2160}"#.to_string(),
            r#"{"id":103,"tags":"held","file_ext":"jpg","file_url":"https://konachan.net/image/103.jpg","sample_url":"https://konachan.net/sample/103.jpg","rating":"s","status":"active","is_held":true,"width":3840,"height":2160}"#.to_string(),
            r#"{"id":104,"tags":"portrait","file_ext":"jpg","file_url":"https://konachan.net/image/104.jpg","sample_url":"https://konachan.net/sample/104.jpg","rating":"s","status":"active","is_held":false,"width":1080,"height":1920}"#.to_string(),
        ];
        // Pad raw payload to PAGE_LIMIT (40) so has_more stays true even after client filtering.
        for id in 200..236 {
            posts.push(format!(
                r#"{{"id":{id},"tags":"lowres","file_ext":"jpg","file_url":"https://konachan.net/image/{id}.jpg","preview_url":"https://konachan.net/preview/{id}.jpg","rating":"s","status":"active","is_held":false,"width":1280,"height":720}}"#
            ));
        }
        let body = format!("[{}]", posts.join(","));
        ("200 OK", "application/json", "", body.into_bytes())
    });

    let net = direct_net();
    let provider = KonachanProvider::with_base_url(
        net.clone(),
        &server.base_url,
        RetryPolicy {
            max_retries: 1,
            base_delay_secs: 1,
            max_delay_secs: 2,
        },
    );
    let query = FeedQuery {
        keyword: "-rating:safe ~rating:explicit scenery sky night".into(),
        min_width: 1920,
        min_height: 1080,
        ..FeedQuery::default()
    };
    let page = net
        .block_on({
            let p = provider;
            async move { p.fetch_featured(&query).await }
        })
        .unwrap()
        .unwrap();

    assert_eq!(
        server.hit_count.load(Ordering::SeqCst),
        2,
        "must retry after 429"
    );
    assert!(page.has_more, "has_more must reflect raw server count");
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.key, "konachan:101");
    assert_eq!(item.full_url, "https://konachan.net/image/101.png");
    assert_eq!(
        item.fallback_full_url.as_deref(),
        Some("https://konachan.net/jpeg/101.jpg")
    );
    assert_eq!(item.title, "scenery · sunset sky");
    assert_eq!(item.page_url, format!("{}/post/show/101", server.base_url));

    let dir = TestDir::new("konachan_thumb");
    let cache = DiskCache::new(dir.0.join("thumbs"), dir.0.join("wallpapers"));
    let mut dl_item = item.clone();
    dl_item.thumb_url = format!("{}/sample/101.png", server.base_url);
    let thumb_path = cache
        .ensure_thumbnail(&net, &dl_item, 10 * 1024 * 1024)
        .unwrap();
    let (tw, th) = image::image_dimensions(&thumb_path).unwrap();
    assert_eq!(
        tw, 640,
        "large remote thumbnail must be downscaled to 640px"
    );
    assert!(th > 0 && th < 400);

    net.shutdown();
}

#[test]
fn bing_handles_multibyte_utf8_hsh_and_rejects_protocol_relative_urls() {
    let server = spawn_mock_server(move |_path, _raw, _hit| {
        let body = r#"{
            "images": [
                {
                    "startdate": "20261228",
                    "hsh": "中文测试哈希值超过八字节",
                    "url": "/th?id=OHR.Utf8Test_1920x1080.jpg",
                    "urlbase": "/th?id=OHR.Utf8Test",
                    "title": "UTF-8 测试",
                    "copyright": "Test (© Bing)"
                },
                {
                    "startdate": "20261227",
                    "hsh": "deadbeef12345678",
                    "url": "//evil.example/a.jpg",
                    "urlbase": "//evil.example/a",
                    "title": "Evil",
                    "copyright": "Evil"
                }
            ]
        }"#;
        ("200 OK", "application/json", "", body.as_bytes().to_vec())
    });

    let net = direct_net();
    let provider = BingProvider::with_base_url(net.clone(), &server.base_url, "zh-CN");
    let page = net
        .block_on({
            let p = provider;
            async move { p.fetch_featured(&FeedQuery::default()).await }
        })
        .unwrap()
        .unwrap();

    assert!(page.items.iter().any(|item| {
        item.id == "20261228_中文测试哈希值超" && item.full_url.starts_with(&server.base_url)
    }));
    assert!(
        page.items
            .iter()
            .filter(|item| item.title == "Evil")
            .all(|item| item.full_url.is_empty()),
        "protocol-relative URLs must be rejected"
    );

    net.shutdown();
}

#[test]
fn unsplash_rejects_cross_origin_download_location() {
    let api_server =
        spawn_mock_server(|_path, _raw, _hit| ("200 OK", "application/json", "", b"{}".to_vec()));
    let evil_server =
        spawn_mock_server(|_path, _raw, _hit| ("200 OK", "application/json", "", b"{}".to_vec()));
    let evil_url = format!("{}/steal?token=1", evil_server.base_url);

    let net = direct_net();
    let provider =
        UnsplashProvider::with_base_url(net.clone(), &api_server.base_url, RetryPolicy::default());
    let res = net
        .block_on({
            let p = provider;
            async move { p.trigger_download_event(&evil_url, "secret-un-key").await }
        })
        .unwrap();

    assert!(
        res.is_err(),
        "cross-origin download_location must be rejected"
    );
    assert_eq!(evil_server.hit_count.load(Ordering::SeqCst), 0);

    net.shutdown();
}

#[test]
fn wallhaven_sanitizes_invalid_purity_and_rejects_crlf_api_key() {
    let server = spawn_mock_server(move |path, _raw, _hit| {
        assert!(
            path.contains("purity=100"),
            "invalid purity must fall back to 100: {path}"
        );
        assert!(
            path.contains("categories=111"),
            "invalid categories must fall back to 111: {path}"
        );
        let body = r#"{"data":[],"meta":{"current_page":1,"last_page":1}}"#;
        ("200 OK", "application/json", "", body.as_bytes().to_vec())
    });

    let net = direct_net();
    let provider =
        WallhavenProvider::with_base_url(net.clone(), &server.base_url, RetryPolicy::default());

    let bad_key_query = FeedQuery {
        api_key: Some("bad\r\nkey".to_string()),
        ..FeedQuery::default()
    };
    let bad_res = net
        .block_on({
            let p = provider.clone();
            async move { p.fetch_featured(&bad_key_query).await }
        })
        .unwrap();
    assert!(matches!(bad_res, Err(CoreError::ApiKeyRequired(_))));
    assert_eq!(server.hit_count.load(Ordering::SeqCst), 0);

    let bad_bits_query = FeedQuery {
        api_key: Some("valid-key".to_string()),
        purity: "abc".to_string(),
        categories: "999".to_string(),
        ..FeedQuery::default()
    };
    let page = net
        .block_on({
            let p = provider;
            async move { p.fetch_featured(&bad_bits_query).await }
        })
        .unwrap()
        .unwrap();
    assert!(page.items.is_empty());
    assert_eq!(server.hit_count.load(Ordering::SeqCst), 1);

    net.shutdown();
}

#[test]
fn bing_archive_falls_back_to_mirror_caches_and_filters_keywords() {
    let primary = spawn_mock_server(|_path, _raw, _hit| {
        (
            "500 Internal Server Error",
            "text/plain",
            "",
            b"boom".to_vec(),
        )
    });
    let mirror = spawn_mock_server(|path, _raw, _hit| {
        if path == "/2024/06/all.json" || path == "/2016/03/all.json" {
            let body = r#"{
                "images": [
                    {
                        "enddate": "20240610",
                        "url": "/th?id=OHR.AlpineDawn_1920x1080.jpg",
                        "urlbase": "/th?id=OHR.AlpineDawn",
                        "title": "Alpine Dawn",
                        "copyright": "Alpine Dawn in Alps (© Bing)",
                        "copyrightlink": "https://www.bing.com/search?q=alpine"
                    },
                    {
                        "enddate": "20240611",
                        "url": "/th?id=OHR.DesertDunes_1920x1080.jpg",
                        "urlbase": "/th?id=OHR.DesertDunes",
                        "title": "Desert Dunes",
                        "copyright": "Desert Dunes (© Bing)",
                        "copyrightlink": "https://www.bing.com/search?q=desert"
                    }
                ]
            }"#;
            ("200 OK", "application/json", "", body.as_bytes().to_vec())
        } else {
            ("404 Not Found", "text/plain", "", b"missing".to_vec())
        }
    });

    let net = direct_net();
    let provider =
        BingArchiveProvider::with_base_urls(net.clone(), &primary.base_url, Some(&mirror.base_url));

    let q_june = FeedQuery {
        archive_year: Some(2024),
        archive_month: Some(6),
        keyword: "alpine".to_string(),
        ..FeedQuery::default()
    };
    let p1 = net
        .block_on({
            let p = provider.clone();
            let q = q_june.clone();
            async move { p.fetch_featured(&q).await }
        })
        .unwrap()
        .unwrap();
    assert!(!p1.from_cache);
    assert!(p1.has_more);
    assert_eq!(p1.items.len(), 1);
    assert_eq!(p1.items[0].title, "Alpine Dawn");
    assert_eq!(primary.hit_count.load(Ordering::SeqCst), 1);
    assert_eq!(mirror.hit_count.load(Ordering::SeqCst), 1);

    // Repeating same month hits cache without touching primary or mirror again.
    let p2 = net
        .block_on({
            let p = provider.clone();
            async move { p.fetch_featured(&q_june).await }
        })
        .unwrap()
        .unwrap();
    assert!(p2.from_cache);
    assert_eq!(p2.items.len(), 1);
    assert_eq!(primary.hit_count.load(Ordering::SeqCst), 1);
    assert_eq!(mirror.hit_count.load(Ordering::SeqCst), 1);

    // Earliest month boundary sets has_more = false.
    let q_min = FeedQuery {
        archive_year: Some(BING_ARCHIVE_MIN_YM.0 - 1),
        archive_month: Some(1),
        ..FeedQuery::default()
    };
    let p_min = net
        .block_on({
            let p = provider;
            async move { p.fetch_featured(&q_min).await }
        })
        .unwrap()
        .unwrap();
    assert!(!p_min.has_more);
    assert_eq!(p_min.items.len(), 2);
    // Newest-first sort inside the month.
    assert_eq!(p_min.items[0].id, "20240611_DesertDunes");

    net.shutdown();
}
