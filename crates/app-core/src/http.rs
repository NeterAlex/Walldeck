use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use app_store::ProxyMode;
use reqwest::header::HeaderMap;
use reqwest::{Client, Proxy, StatusCode};
use serde::de::DeserializeOwned;
use tokio::runtime::{Builder, Handle};
use tokio::sync::oneshot;

use crate::CoreError;

const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_DOWNLOAD_BYTES: u64 = 64 * 1024 * 1024;
const USER_AGENT: &str = "Walldeck/0.1 (Windows 11; Desktop Wallpaper Client)";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProxyConfig {
    pub mode: ProxyMode,
    pub custom_url: String,
}

impl ProxyConfig {
    pub fn from_store(mode: ProxyMode, custom_url: &str) -> Self {
        Self {
            mode,
            custom_url: custom_url.trim().to_string(),
        }
    }
}

/// Builds a `reqwest::Client` using Windows SChannel (`native-tls`) and the
/// configured proxy mode (`system-proxy`, direct, or explicit custom URL).
pub fn build_reqwest_client(
    proxy: &ProxyConfig,
    timeout: Duration,
) -> Result<Client, CoreError> {
    let mut builder = Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(DEFAULT_CONNECT_TIMEOUT)
        .timeout(timeout);

    match proxy.mode {
        ProxyMode::System => {
            // Relies on reqwest's `system-proxy` feature (`hyper-util/client-proxy-system`).
        }
        ProxyMode::Direct => {
            builder = builder.no_proxy();
        }
        ProxyMode::Custom => {
            let trimmed = proxy.custom_url.trim();
            if trimmed.is_empty() {
                return Err(CoreError::InvalidProxy(
                    "自定义代理地址不能为空".to_string(),
                ));
            }
            let p = Proxy::all(trimmed)
                .map_err(|e| CoreError::InvalidProxy(format!("无法解析代理地址：{e}")))?;
            builder = builder.no_proxy().proxy(p);
        }
    }

    builder
        .build()
        .map_err(|e| CoreError::Network(e.to_string()))
}

#[derive(Debug)]
pub struct RawHttpResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

/// Single-threaded Tokio runtime dedicated exclusively to HTTP requests via `reqwest`.
/// Disk I/O and image decoding stay on GPUI's `BackgroundExecutor`.
#[derive(Clone)]
pub struct NetRuntime {
    handle: Handle,
    client: Arc<RwLock<Client>>,
    shutdown: Arc<RwLock<Option<oneshot::Sender<()>>>>,
    thread: Arc<RwLock<Option<JoinHandle<()>>>>,
}

impl NetRuntime {
    pub fn spawn(proxy: &ProxyConfig) -> Result<Self, CoreError> {
        let client = build_reqwest_client(proxy, DEFAULT_REQUEST_TIMEOUT)?;
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<Handle, CoreError>>(1);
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
                let _ = ready_tx.send(Ok(rt.handle().clone()));
                rt.block_on(async move {
                    let _ = shutdown_rx.await;
                });
            })?;

        let handle = ready_rx
            .recv()
            .map_err(|_| CoreError::RuntimeStopped)??;

        Ok(Self {
            handle,
            client: Arc::new(RwLock::new(client)),
            shutdown: Arc::new(RwLock::new(Some(shutdown_tx))),
            thread: Arc::new(RwLock::new(Some(thread))),
        })
    }

    pub fn client(&self) -> Client {
        self.client
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn reload_proxy(&self, proxy: &ProxyConfig) -> Result<(), CoreError> {
        let next = build_reqwest_client(proxy, DEFAULT_REQUEST_TIMEOUT)?;
        let mut guard = self.client.write().unwrap_or_else(|e| e.into_inner());
        *guard = next;
        tracing::info!(mode = ?proxy.mode, "reloaded HTTP client proxy settings");
        Ok(())
    }

    /// Runs an async future on the dedicated Tokio thread and blocks the calling
    /// background worker thread (e.g. GPUI `BackgroundExecutor`) until completion.
    pub fn block_on<F, T>(&self, fut: F) -> Result<T, CoreError>
    where
        F: std::future::Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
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
        if let Some(tx) = self
            .shutdown
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = tx.send(());
        }
        if let Some(handle) = self
            .thread
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = handle.join();
        }
    }

    pub async fn get_raw(
        &self,
        url: &str,
        extra_headers: Option<HeaderMap>,
    ) -> Result<RawHttpResponse, CoreError> {
        let mut req = self.client().get(url);
        if let Some(headers) = extra_headers {
            req = req.headers(headers);
        }
        let mut resp = req.send().await.map_err(map_reqwest_err)?;
        let status = resp.status();
        let headers = resp.headers().clone();
        let mut body = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(map_reqwest_err)? {
            if body.len() as u64 + chunk.len() as u64 > MAX_DOWNLOAD_BYTES {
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
            let preview = String::from_utf8_lossy(&raw.body[..raw.body.len().min(200)]).into_owned();
            return Err(CoreError::HttpStatus {
                status: raw.status.as_u16(),
                message: preview,
            });
        }
        serde_json::from_slice(&raw.body).map_err(|e| CoreError::Decode(e.to_string()))
    }

    pub async fn download_to_file(&self, url: &str, dest: &Path) -> Result<u64, CoreError> {
        let parent = dest
            .parent()
            .ok_or_else(|| CoreError::Decode("destination path has no parent".into()))?;
        fs::create_dir_all(parent)?;

        let mut resp = self
            .client()
            .get(url)
            .send()
            .await
            .map_err(map_reqwest_err)?;
        let status = resp.status();
        if !status.is_success() {
            return Err(CoreError::HttpStatus {
                status: status.as_u16(),
                message: format!("download failed for {url}"),
            });
        }

        let file_name = dest
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("download");
        let tmp = parent.join(format!(
            ".{file_name}.dl.{}.{}",
            std::process::id(),
            crate::cache::stable_hash_hex(url)
        ));

        let mut written = 0u64;
        let write_res: Result<(), CoreError> = async {
            let mut file = File::create(&tmp)?;
            while let Some(chunk) = resp.chunk().await.map_err(map_reqwest_err)? {
                written += chunk.len() as u64;
                if written > MAX_DOWNLOAD_BYTES {
                    return Err(CoreError::Decode("image exceeded 64 MB limit".into()));
                }
                file.write_all(&chunk)?;
            }
            if written == 0 {
                return Err(CoreError::Decode("empty image body".into()));
            }
            file.flush()?;
            file.sync_all()?;
            Ok(())
        }
        .await;

        if let Err(err) = write_res {
            let _ = fs::remove_file(&tmp);
            return Err(err);
        }

        if let Err(err) = fs::rename(&tmp, dest) {
            let _ = fs::remove_file(&tmp);
            return Err(CoreError::Io(err));
        }

        Ok(written)
    }
}

fn map_reqwest_err(err: reqwest::Error) -> CoreError {
    if err.is_timeout() {
        CoreError::Network("请求超时，请检查网络或代理设置".to_string())
    } else if err.is_connect() {
        CoreError::Network(format!("无法连接服务器或代理：{err}"))
    } else {
        CoreError::Network(err.to_string())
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
    }
}
