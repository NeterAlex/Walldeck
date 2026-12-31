pub mod bing;
pub mod bing_archive;
pub mod konachan;
pub mod local;
pub mod pexels;
pub mod unsplash;
pub mod wallhaven;

use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::Instant;

use reqwest::header::HeaderMap;
use reqwest::{StatusCode, Url};

pub use bing::BingProvider;
pub use bing_archive::{
    BING_ARCHIVE_MIN_YM, BingArchiveProvider, clamp_year_month, shift_year_month,
};
pub use konachan::KonachanProvider;
pub use local::{LocalFolderProvider, scan_local_folders};
pub use pexels::PexelsProvider;
pub use unsplash::UnsplashProvider;
pub use wallhaven::WallhavenProvider;

use crate::http::{NetRuntime, body_preview};
use crate::rate_limit::{RetryPolicy, TokenBucket, parse_retry_after_secs};
use crate::{CoreError, DownloadSource, FeedPage, FeedQuery, WallpaperItem, lock_unpoisoned};
use serde::de::DeserializeOwned;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Unified plugin interface for static wallpaper providers.
pub trait WallpaperProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;

    fn fetch_featured(&self, query: &FeedQuery) -> BoxFuture<'_, Result<FeedPage, CoreError>>;
    fn search(&self, query: &FeedQuery) -> BoxFuture<'_, Result<FeedPage, CoreError>>;
    fn resolve_download_url(
        &self,
        item: &WallpaperItem,
    ) -> BoxFuture<'_, Result<DownloadSource, CoreError>>;

    fn on_applied(&self, _item: &WallpaperItem) {}
}

/// Checks both orientation and minimum-dimension constraints against `query`.
pub(crate) fn matches_query_dims(query: &FeedQuery, width: u32, height: u32) -> bool {
    query.orientation.matches_dims(width, height)
        && query
            .orientation
            .matches_min_dims(width, height, query.min_width, query.min_height)
}

/// Percent-encoder for query parameter values (form-style `+` for spaces).
pub(crate) fn encode_query_component(input: &str) -> String {
    encode_percent(input, true)
}

/// Strict RFC 3986 path-segment encoder (`%20` for spaces). Rejects `.` / `..`.
pub(crate) fn encode_path_segment(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return None;
    }
    Some(encode_percent(trimmed, false))
}

fn encode_percent(input: &str, space_as_plus: bool) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' if space_as_plus => out.push('+'),
            _ => {
                out.push('%');
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0F) as usize] as char);
            }
        }
    }
    out
}

/// Verifies `candidate` shares the exact scheme, host, and port with `base_url`.
pub(crate) fn is_same_origin(base_url: &str, candidate: &str) -> bool {
    let (Ok(base), Ok(cand)) = (Url::parse(base_url), Url::parse(candidate)) else {
        return false;
    };
    matches!(cand.scheme(), "http" | "https")
        && base.scheme() == cand.scheme()
        && base.host_str().is_some()
        && base.host_str() == cand.host_str()
        && base.port_or_known_default() == cand.port_or_known_default()
}

/// Joins a relative Bing path onto `origin`, rejecting non-leading-slash or protocol-relative values.
pub(crate) fn join_origin_relative(origin: &str, relative: &str) -> Option<String> {
    if !relative.starts_with('/') || relative.starts_with("//") {
        return None;
    }
    Some(format!("{}{relative}", origin.trim_end_matches('/')))
}

/// Atomically reserves a slot in `bucket` and waits until the slot becomes ready.
pub(crate) async fn acquire_bucket_token(bucket: &Mutex<TokenBucket>) {
    let wait = lock_unpoisoned(bucket).reserve(Instant::now());
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
}

/// Shared HTTP GET helper with optional token-bucket pacing and `429` retry/backoff.
pub(crate) async fn fetch_bytes_with_backoff(
    net: &NetRuntime,
    url: &str,
    headers: Option<HeaderMap>,
    bucket: Option<&Mutex<TokenBucket>>,
    retry_policy: RetryPolicy,
) -> Result<Vec<u8>, CoreError> {
    for attempt in 0..=retry_policy.max_retries {
        if let Some(bucket) = bucket {
            acquire_bucket_token(bucket).await;
        }
        let raw = net.get_raw(url, headers.clone()).await?;
        if raw.status == StatusCode::TOO_MANY_REQUESTS {
            let retry_after = parse_retry_after_secs(&raw.headers);
            let delay = retry_policy.backoff_delay(attempt, retry_after);
            if attempt == retry_policy.max_retries {
                return Err(CoreError::RateLimited {
                    retry_after_secs: delay.as_secs().max(1),
                });
            }
            tokio::time::sleep(delay).await;
            continue;
        }
        if !raw.status.is_success() {
            return Err(CoreError::HttpStatus {
                status: raw.status.as_u16(),
                message: body_preview(&raw.body),
            });
        }
        return Ok(raw.body);
    }
    Err(CoreError::RateLimited {
        retry_after_secs: retry_policy.base_delay_secs,
    })
}

/// Fetches a URL with optional pacing/backoff and deserializes its JSON body.
pub(crate) async fn fetch_json_with_backoff<T: DeserializeOwned>(
    net: &NetRuntime,
    url: &str,
    headers: Option<HeaderMap>,
    bucket: Option<&Mutex<TokenBucket>>,
    retry_policy: RetryPolicy,
) -> Result<T, CoreError> {
    let body = fetch_bytes_with_backoff(net, url, headers, bucket, retry_policy).await?;
    serde_json::from_slice(&body).map_err(|e| CoreError::Decode(e.to_string()))
}
