use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle, ThreadId};
use std::time::Duration;

pub use app_domain::ProxyConfig;
use app_domain::ProxyMode;
use reqwest::header::HeaderMap;
use reqwest::redirect::Policy;
use reqwest::{Client, Proxy, StatusCode, Url};
use serde::de::DeserializeOwned;
use tokio::runtime::{Builder, Handle};
use tokio::sync::{mpsc, oneshot};

use crate::{CoreError, lock_unpoisoned};

const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(45);
pub(crate) const MAX_JSON_BYTES: u64 = 8 * 1024 * 1024;
pub(crate) const MAX_TRACKING_BYTES: u64 = 64 * 1024;
const MAX_DOWNLOAD_BYTES: u64 = 64 * 1024 * 1024;
const MAX_INITIAL_BODY_CAPACITY: usize = 64 * 1024;
const MAX_REDIRECTS: usize = 10;
const DOWNLOAD_CHANNEL_DEPTH: usize = 8;
const USER_AGENT: &str = concat!(
    "Walldeck/",
    env!("CARGO_PKG_VERSION"),
    " (Windows 11; Desktop Wallpaper Client)"
);
static DOWNLOAD_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Removes a newly created temp file on drop unless explicitly disarmed after rename.
pub(crate) struct TempFileGuard {
    path: PathBuf,
    active: bool,
}

impl TempFileGuard {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path, active: true }
    }

    pub(crate) fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn initial_body_capacity(content_len: Option<u64>, max_bytes: u64) -> usize {
    let bounded = content_len
        .unwrap_or(0)
        .min(max_bytes)
        .min(MAX_INITIAL_BODY_CAPACITY as u64);
    usize::try_from(bounded).unwrap_or(MAX_INITIAL_BODY_CAPACITY)
}

fn validate_proxy_url(raw: &str) -> Result<Url, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidProxy(
            "自定义代理地址不能为空".to_string(),
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(CoreError::InvalidProxy(
            "自定义代理地址不能包含控制字符".to_string(),
        ));
    }
    let parsed = Url::parse(trimmed)
        .map_err(|e| CoreError::InvalidProxy(format!("无法解析代理地址：{e}")))?;
    match parsed.scheme() {
        "http" | "https" | "socks5" | "socks5h" => {
            if parsed.host_str().is_none_or(str::is_empty) {
                return Err(CoreError::InvalidProxy(
                    "自定义代理地址缺少主机名".to_string(),
                ));
            }
            Ok(parsed)
        }
        scheme => Err(CoreError::InvalidProxy(format!(
            "不支持的代理协议：{scheme}（仅支持 http/https/socks5/socks5h）"
        ))),
    }
}

pub(crate) fn body_preview(body: &[u8]) -> String {
    String::from_utf8_lossy(&body[..body.len().min(200)]).into_owned()
}

pub(crate) fn origin_tuple(url: &Url) -> Option<(&str, &str, Option<u16>)> {
    Some((url.scheme(), url.host_str()?, url.port_or_known_default()))
}

fn check_redirect_hop(
    prev: &Url,
    next: &Url,
    previous_len: usize,
    block_cross_origin: bool,
) -> Result<(), &'static str> {
    if previous_len >= MAX_REDIRECTS {
        return Err("too many redirects");
    }
    if !matches!(next.scheme(), "http" | "https") {
        return Err("redirect to unsupported URL scheme blocked");
    }
    if prev.scheme() == "https" && next.scheme() == "http" {
        return Err("HTTPS-to-HTTP redirect downgrade blocked");
    }
    if block_cross_origin && origin_tuple(prev) != origin_tuple(next) {
        return Err("cross-origin redirect blocked for authenticated request");
    }
    Ok(())
}

fn safe_redirect_policy(block_cross_origin: bool) -> Policy {
    Policy::custom(move |attempt| {
        let Some(prev) = attempt.previous().last() else {
            return attempt.follow();
        };
        match check_redirect_hop(
            prev,
            attempt.url(),
            attempt.previous().len(),
            block_cross_origin,
        ) {
            Ok(()) => attempt.follow(),
            Err(reason) => attempt.error(reason),
        }
    })
}

/// Builds a `reqwest::Client` using TLS 1.2+, strict redirect policy, and the
/// configured proxy mode (`system-proxy`, direct, or explicit custom URL).
fn build_reqwest_client_inner(
    proxy: &ProxyConfig,
    timeout: Duration,
    block_cross_origin: bool,
) -> Result<Client, CoreError> {
    let mut builder = Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(DEFAULT_CONNECT_TIMEOUT)
        .timeout(timeout)
        .min_tls_version(reqwest::tls::Version::TLS_1_2)
        .redirect(safe_redirect_policy(block_cross_origin));

    match proxy.mode {
        ProxyMode::System => {
            // Relies on reqwest's `system-proxy` feature (`hyper-util/client-proxy-system`).
        }
        ProxyMode::Direct => {
            builder = builder.no_proxy();
        }
        ProxyMode::Custom => {
            let parsed = validate_proxy_url(&proxy.custom_url)?;
            let p = Proxy::all(parsed)
                .map_err(|e| CoreError::InvalidProxy(format!("无法解析代理地址：{e}")))?;
            builder = builder.no_proxy().proxy(p);
        }
    }

    builder
        .build()
        .map_err(|e| CoreError::Network(e.to_string()))
}

pub fn build_reqwest_client(proxy: &ProxyConfig, timeout: Duration) -> Result<Client, CoreError> {
    build_reqwest_client_inner(proxy, timeout, false)
}

#[derive(Clone)]
struct HttpClients {
    general: Client,
    strict_auth: Client,
}

impl HttpClients {
    fn build(proxy: &ProxyConfig, timeout: Duration) -> Result<Self, CoreError> {
        Ok(Self {
            general: build_reqwest_client_inner(proxy, timeout, false)?,
            strict_auth: build_reqwest_client_inner(proxy, timeout, true)?,
        })
    }
}

#[derive(Debug)]
pub struct RawHttpResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

/// Single-threaded Tokio runtime dedicated exclusively to HTTP requests via `reqwest`.
/// Disk writes are offloaded to Tokio's blocking pool so `walldeck-net` never blocks.
#[derive(Clone)]
pub struct NetRuntime {
    handle: Handle,
    thread_id: ThreadId,
    clients: Arc<RwLock<HttpClients>>,
    shutdown: Arc<Mutex<Option<oneshot::Sender<()>>>>,
    thread: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl NetRuntime {
    pub fn spawn(proxy: &ProxyConfig) -> Result<Self, CoreError> {
        let clients = HttpClients::build(proxy, DEFAULT_REQUEST_TIMEOUT)?;
        let (ready_tx, ready_rx) =
            std::sync::mpsc::sync_channel::<Result<(Handle, ThreadId), CoreError>>(1);
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

        let thread = thread::Builder::new()
            .name("walldeck-net".to_string())
            .spawn(move || {
                let rt = match Builder::new_current_thread().enable_all().build() {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = ready_tx.send(Err(CoreError::Network(format!(
                            "failed to start Tokio runtime: {e}"
                        ))));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok((rt.handle().clone(), thread::current().id())));
                rt.block_on(async move {
                    let _ = shutdown_rx.await;
                });
            })?;

        let (handle, thread_id) = ready_rx.recv().map_err(|_| CoreError::RuntimeStopped)??;

        Ok(Self {
            handle,
            thread_id,
            clients: Arc::new(RwLock::new(clients)),
            shutdown: Arc::new(Mutex::new(Some(shutdown_tx))),
            thread: Arc::new(Mutex::new(Some(thread))),
        })
    }

    pub fn client(&self) -> Client {
        self.clients
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .general
            .clone()
    }

    fn client_for(&self, has_auth_headers: bool) -> Client {
        let guard = self.clients.read().unwrap_or_else(|e| e.into_inner());
        if has_auth_headers {
            guard.strict_auth.clone()
        } else {
            guard.general.clone()
        }
    }

    /// Builds and validates new HTTP clients before committing the swap.
    pub fn prepare_proxy(proxy: &ProxyConfig) -> Result<PreparedProxyClients, CoreError> {
        Ok(PreparedProxyClients(HttpClients::build(
            proxy,
            DEFAULT_REQUEST_TIMEOUT,
        )?))
    }

    pub fn install_prepared_proxy(&self, prepared: PreparedProxyClients, mode: ProxyMode) {
        let mut guard = self.clients.write().unwrap_or_else(|e| e.into_inner());
        *guard = prepared.0;
        tracing::info!(?mode, "reloaded HTTP client proxy settings");
    }

    pub fn reload_proxy(&self, proxy: &ProxyConfig) -> Result<(), CoreError> {
        let prepared = Self::prepare_proxy(proxy)?;
        self.install_prepared_proxy(prepared, proxy.mode);
        Ok(())
    }

    /// Runs an async future on the dedicated Tokio thread and blocks the calling
    /// background worker thread (e.g. GPUI `BackgroundExecutor`) until completion.
    pub fn block_on<F, T>(&self, fut: F) -> Result<T, CoreError>
    where
        F: std::future::Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        if thread::current().id() == self.thread_id {
            return Err(CoreError::Network(
                "internal error: block_on called on walldeck-net runtime thread".to_string(),
            ));
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.handle.spawn(async move {
            let _ = tx.send(fut.await);
        });
        rx.recv().map_err(|_| CoreError::RuntimeStopped)
    }

    pub fn handle(&self) -> &Handle {
        &self.handle
    }

    pub fn shutdown(&self) {
        if let Some(tx) = lock_unpoisoned(&self.shutdown).take() {
            let _ = tx.send(());
        }
        let handle = lock_unpoisoned(&self.thread).take();
        if let Some(handle) = handle
            && handle.thread().id() != thread::current().id()
        {
            let _ = handle.join();
        }
    }

    pub async fn get_raw(
        &self,
        url: &str,
        extra_headers: Option<HeaderMap>,
    ) -> Result<RawHttpResponse, CoreError> {
        self.get_raw_limited(url, extra_headers, MAX_JSON_BYTES)
            .await
    }

    pub async fn get_raw_limited(
        &self,
        url: &str,
        extra_headers: Option<HeaderMap>,
        max_bytes: u64,
    ) -> Result<RawHttpResponse, CoreError> {
        let has_auth_headers = extra_headers.as_ref().is_some_and(|h| !h.is_empty());
        let mut req = self.client_for(has_auth_headers).get(url);
        if let Some(headers) = extra_headers {
            req = req.headers(headers);
        }
        let mut resp = req.send().await.map_err(map_reqwest_err)?;
        let content_len = resp.content_length();
        if content_len.is_some_and(|len| len > max_bytes) {
            return Err(CoreError::Decode("response exceeded max size limit".into()));
        }
        let status = resp.status();
        let headers = if status == StatusCode::TOO_MANY_REQUESTS {
            resp.headers().clone()
        } else {
            HeaderMap::new()
        };
        let mut body = Vec::with_capacity(initial_body_capacity(content_len, max_bytes));
        while let Some(chunk) = resp.chunk().await.map_err(map_reqwest_err)? {
            let next_len = (body.len() as u64).saturating_add(chunk.len() as u64);
            if next_len > max_bytes {
                return Err(CoreError::Decode("response exceeded max size limit".into()));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(RawHttpResponse {
            status,
            headers,
            body,
        })
    }

    pub async fn get_json<T: DeserializeOwned>(
        &self,
        url: &str,
        extra_headers: Option<HeaderMap>,
    ) -> Result<T, CoreError> {
        let raw = self.get_raw(url, extra_headers).await?;
        if !raw.status.is_success() {
            return Err(CoreError::HttpStatus {
                status: raw.status.as_u16(),
                message: body_preview(&raw.body),
            });
        }
        serde_json::from_slice(&raw.body).map_err(|e| CoreError::Decode(e.to_string()))
    }

    pub async fn download_to_file(&self, url: &str, dest: &Path) -> Result<u64, CoreError> {
        self.download_to_file_checked(url, dest, false).await
    }

    pub(crate) async fn download_to_file_checked(
        &self,
        url: &str,
        dest: &Path,
        verify_magic: bool,
    ) -> Result<u64, CoreError> {
        let parent = dest
            .parent()
            .ok_or_else(|| CoreError::Decode("destination path has no parent".into()))?
            .to_path_buf();
        let dest_path = dest.to_path_buf();

        let mut resp = self
            .client()
            .get(url)
            .send()
            .await
            .map_err(map_reqwest_err)?;
        let status = resp.status();
        if !status.is_success() {
            tracing::debug!(status = status.as_u16(), url = %url, "download HTTP error");
            return Err(CoreError::HttpStatus {
                status: status.as_u16(),
                message: "壁纸文件下载失败".to_string(),
            });
        }
        if resp
            .content_length()
            .is_some_and(|len| len > MAX_DOWNLOAD_BYTES)
        {
            return Err(CoreError::Decode("image exceeded 64 MB limit".into()));
        }

        let seq = DOWNLOAD_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!(
            ".dl.{}.{seq}.{}.tmp",
            std::process::id(),
            crate::cache::stable_hash_hex(url)
        ));

        let (chunk_tx, mut chunk_rx) = mpsc::channel(DOWNLOAD_CHANNEL_DEPTH);
        let should_commit = Arc::new(AtomicBool::new(false));
        let commit_for_writer = should_commit.clone();

        let writer_handle = self
            .handle
            .spawn_blocking(move || -> Result<u64, CoreError> {
                fs::create_dir_all(&parent)?;
                let file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
                let mut tmp_guard = TempFileGuard::new(tmp.clone());
                let mut writer = BufWriter::new(file);
                let mut written = 0u64;
                let mut head = [0u8; 12];
                let mut head_len = 0usize;
                while let Some(chunk) = chunk_rx.blocking_recv() {
                    let bytes = AsRef::<[u8]>::as_ref(&chunk);
                    if verify_magic && head_len < head.len() {
                        let copy_n = (head.len() - head_len).min(bytes.len());
                        head[head_len..head_len + copy_n].copy_from_slice(&bytes[..copy_n]);
                        head_len += copy_n;
                    }
                    written = written.saturating_add(bytes.len() as u64);
                    writer.write_all(bytes)?;
                }
                if !commit_for_writer.load(Ordering::Acquire) {
                    return Err(CoreError::Network("下载未完整结束".to_string()));
                }
                if written == 0 {
                    return Err(CoreError::Decode("empty image body".into()));
                }
                if verify_magic && crate::cache::sniff_image_kind_bytes(&head[..head_len]).is_none()
                {
                    return Err(CoreError::Decode(
                        "downloaded wallpaper is not a supported image".into(),
                    ));
                }
                writer
                    .into_inner()
                    .map_err(std::io::Error::from)?
                    .sync_all()?;
                fs::rename(&tmp, &dest_path)?;
                tmp_guard.disarm();
                Ok(written)
            });

        let mut received = 0u64;
        let mut send_failed = false;
        while let Some(chunk) = match resp.chunk().await {
            Ok(chunk) => chunk,
            Err(err) => {
                drop(chunk_tx);
                let _ = writer_handle.await;
                return Err(map_reqwest_err(err));
            }
        } {
            received = received.saturating_add(chunk.len() as u64);
            if received > MAX_DOWNLOAD_BYTES {
                drop(chunk_tx);
                let _ = writer_handle.await;
                return Err(CoreError::Decode("image exceeded 64 MB limit".into()));
            }
            if chunk_tx.send(chunk).await.is_err() {
                send_failed = true;
                break;
            }
        }
        if !send_failed {
            should_commit.store(true, Ordering::Release);
        }
        drop(chunk_tx);

        writer_handle
            .await
            .map_err(|_| CoreError::Network("下载写入任务意外终止".to_string()))?
    }
}

/// Pre-validated HTTP clients ready for atomic installation into `NetRuntime`.
pub struct PreparedProxyClients(HttpClients);

fn map_reqwest_err(err: reqwest::Error) -> CoreError {
    if err.is_timeout() {
        CoreError::Network("请求超时，请检查网络或代理设置".to_string())
    } else if err.is_connect() {
        let err = err.without_url();
        CoreError::Network(format!("无法连接服务器或代理：{err}"))
    } else {
        CoreError::Network(err.without_url().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_proxy_validates_url() {
        let empty = ProxyConfig {
            mode: ProxyMode::Custom,
            custom_url: "   ".to_string(),
        };
        assert!(matches!(
            build_reqwest_client(&empty, Duration::from_secs(5)),
            Err(CoreError::InvalidProxy(_))
        ));

        let valid = ProxyConfig {
            mode: ProxyMode::Custom,
            custom_url: "http://127.0.0.1:7890".to_string(),
        };
        assert!(build_reqwest_client(&valid, Duration::from_secs(5)).is_ok());

        let direct = ProxyConfig {
            mode: ProxyMode::Direct,
            custom_url: String::new(),
        };
        assert!(build_reqwest_client(&direct, Duration::from_secs(5)).is_ok());

        for bad_url in [
            "http://127.0.0.1:7890\r\nX-Injected: 1",
            "socks5://",
            "http://:7890",
        ] {
            let bad = ProxyConfig {
                mode: ProxyMode::Custom,
                custom_url: bad_url.to_string(),
            };
            assert!(
                matches!(
                    build_reqwest_client(&bad, Duration::from_secs(5)),
                    Err(CoreError::InvalidProxy(_))
                ),
                "expected InvalidProxy for {bad_url:?}"
            );
        }
    }

    #[test]
    fn initial_body_capacity_caps_untrusted_content_length() {
        assert_eq!(initial_body_capacity(None, MAX_JSON_BYTES), 0);
        assert_eq!(initial_body_capacity(Some(1024), MAX_JSON_BYTES), 1024);
        assert_eq!(
            initial_body_capacity(Some(500 * 1024 * 1024), 600 * 1024 * 1024),
            MAX_INITIAL_BODY_CAPACITY
        );
        assert_eq!(initial_body_capacity(Some(2048), 512), 512);
    }

    #[test]
    fn map_reqwest_err_strips_url_credentials() {
        let net = NetRuntime::spawn(&ProxyConfig {
            mode: ProxyMode::Direct,
            custom_url: String::new(),
        })
        .unwrap();
        let res = net
            .block_on(async move {
                reqwest::Client::new()
                    .get("http://alice:s3cr3t@127.0.0.1:1/private?q=secret")
                    .send()
                    .await
                    .map_err(map_reqwest_err)
            })
            .unwrap();
        net.shutdown();
        let err_msg = res.unwrap_err().to_string();
        assert!(!err_msg.contains("alice"), "leaked username: {err_msg}");
        assert!(!err_msg.contains("s3cr3t"), "leaked password: {err_msg}");
        assert!(!err_msg.contains("secret"), "leaked query: {err_msg}");
    }

    #[test]
    fn download_to_file_does_not_commit_truncated_stream() {
        use std::io::Read as _;
        use std::net::TcpListener;
        use std::time::{SystemTime, UNIX_EPOCH};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: 1000\r\nConnection: close\r\n\r\npartial123",
                );
                let _ = stream.flush();
            }
        });

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("walldeck_http_trunc_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("image.jpg");
        let url = format!("http://{addr}/image.jpg");

        let net = NetRuntime::spawn(&ProxyConfig {
            mode: ProxyMode::Direct,
            custom_url: String::new(),
        })
        .unwrap();
        let dest_for_dl = dest.clone();
        let net_dl = net.clone();
        let result = net
            .block_on(async move { net_dl.download_to_file(&url, &dest_for_dl).await })
            .unwrap();
        let _ = server.join();
        net.shutdown();

        assert!(result.is_err(), "truncated stream must return an error");
        assert!(!dest.exists(), "partial download must not be committed");
        let leftovers: Vec<_> = fs::read_dir(&dir).unwrap().filter_map(Result::ok).collect();
        assert!(leftovers.is_empty(), "temp file must be cleaned up");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_redirect_hop_enforces_scheme_downgrade_origin_and_hop_limit() {
        let https_a = Url::parse("https://api.example.com/start").unwrap();
        let https_a_next = Url::parse("https://api.example.com/next").unwrap();
        let http_a = Url::parse("http://api.example.com/downgrade").unwrap();
        let https_b = Url::parse("https://evil.example.org/steal").unwrap();
        let file_url = Url::parse("file:///etc/passwd").unwrap();

        assert!(check_redirect_hop(&https_a, &https_a_next, 1, true).is_ok());
        assert!(check_redirect_hop(&https_a, &https_b, 1, false).is_ok());
        assert!(check_redirect_hop(&https_a, &https_b, 1, true).is_err());
        assert!(check_redirect_hop(&https_a, &http_a, 1, false).is_err());
        assert!(check_redirect_hop(&https_a, &file_url, 1, false).is_err());
        assert!(check_redirect_hop(&https_a, &https_a_next, MAX_REDIRECTS, false).is_err());
        assert!(check_redirect_hop(&https_a, &https_a_next, MAX_REDIRECTS - 1, false).is_ok());
    }

    #[test]
    fn socks5_proxies_send_socks5_greeting_instead_of_http_connect() {
        use std::io::Read as _;
        use std::net::TcpListener;
        use std::time::Instant;

        for (scheme, target_url) in [
            ("socks5", "http://127.0.0.1:9/"),
            ("socks5h", "http://example.invalid/"),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            listener.set_nonblocking(true).unwrap();
            let server = thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(
                                Instant::now() < deadline,
                                "timed out waiting for proxy connection"
                            );
                            thread::sleep(Duration::from_millis(10));
                        }
                        Err(err) => panic!("accept failed: {err}"),
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut buf = [0u8; 4];
                let n = stream.read(&mut buf).unwrap();
                assert!(n >= 2, "expected SOCKS5 greeting bytes, got {n}");
                // Reply with SOCKS5 no-acceptable-methods so the client fails fast.
                let _ = stream.write_all(&[0x05, 0xFF]);
                buf[0]
            });

            let net = NetRuntime::spawn(&ProxyConfig {
                mode: ProxyMode::Custom,
                custom_url: format!("{scheme}://{addr}"),
            })
            .unwrap();
            let net_req = net.clone();
            let result = net
                .block_on(async move { net_req.get_raw_limited(target_url, None, 1024).await })
                .unwrap();
            net.shutdown();

            assert!(result.is_err());
            let first_byte = server.join().unwrap();
            assert_eq!(
                first_byte, 0x05,
                "{scheme} proxy must send SOCKS5 greeting byte 0x05, not HTTP CONNECT"
            );
        }
    }
}
