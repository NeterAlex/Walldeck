pub mod bing;
pub mod bing_archive;
pub mod konachan;
pub mod local;
pub mod pexels;
pub mod unsplash;
pub mod wallhaven;

use std::fmt::Write as _;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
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

use crate::http::{NetRuntime, body_preview, origin_tuple};
use crate::rate_limit::{RetryPolicy, TokenBucket, TtlCache, parse_retry_after_secs};
use crate::{CoreError, DownloadSource, FeedPage, FeedQuery, WallpaperItem, lock_unpoisoned};
use serde::de::DeserializeOwned;

pub(crate) const BING_ORIGIN: &str = "https://www.bing.com";
pub(crate) const DEFAULT_FEED_CACHE_TTL: Duration = Duration::from_mins(7);

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Unified plugin interface for static wallpaper providers.
pub trait WallpaperProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;

    fn fetch_featured(&self, query: &FeedQuery) -> BoxFuture<'_, Result<FeedPage, CoreError>>;

    fn search(&self, query: &FeedQuery) -> BoxFuture<'_, Result<FeedPage, CoreError>> {
        self.fetch_featured(query)
    }

    fn resolve_download_url(
        &self,
        item: &WallpaperItem,
    ) -> BoxFuture<'_, Result<DownloadSource, CoreError>> {
        let item = item.clone();
        Box::pin(async move {
            Ok(DownloadSource {
                primary_url: item.full_url,
                fallback_url: item.fallback_full_url,
                local_path: None,
                ext: item.file_ext,
            })
        })
    }

    fn on_applied(&self, _item: &WallpaperItem) {}
}

pub(crate) fn require_api_key<'a>(
    query: &'a FeedQuery,
    err_msg: &'static str,
) -> Result<&'a str, CoreError> {
    query
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .ok_or(CoreError::ApiKeyRequired(err_msg))
}

pub(crate) fn sensitive_header(
    name: HeaderName,
    value: &str,
    err_msg: &'static str,
) -> Result<HeaderMap, CoreError> {
    let mut headers = HeaderMap::new();
    let mut val = HeaderValue::from_str(value).map_err(|_| CoreError::ApiKeyRequired(err_msg))?;
    val.set_sensitive(true);
    headers.insert(name, val);
    Ok(headers)
}

pub(crate) fn get_cached_feed(cache: &Mutex<TtlCache<FeedPage>>, key: &str) -> Option<FeedPage> {
    let mut cached = lock_unpoisoned(cache).get(key, Instant::now())?;
    cached.from_cache = true;
    Some(cached)
}

pub(crate) fn put_cached_feed(cache: &Mutex<TtlCache<FeedPage>>, key: String, feed: &FeedPage) {
    lock_unpoisoned(cache).insert(key, feed.clone(), Instant::now());
}

pub(crate) fn effective_search_keyword(query: &FeedQuery) -> Option<&str> {
    let kw = query.keyword.trim();
    if !kw.is_empty() {
        Some(kw)
    } else {
        query
            .theme_tone
            .map(|t| crate::theme_sync::effective_theme_keyword(t, "", ""))
    }
}

pub(crate) fn needs_search_endpoint(query: &FeedQuery, force_search: bool, has_kw: bool) -> bool {
    force_search
        || has_kw
        || query.color.is_some()
        || query.orientation == app_domain::OrientationFilter::Portrait
}

pub(crate) fn append_orientation_and_color(
    url: &mut String,
    query: &FeedQuery,
    color_param: impl FnOnce(app_domain::ColorSwatch) -> &'static str,
) {
    if let Some(orientation) = query.orientation.api_param() {
        let _ = write!(url, "&orientation={orientation}");
    }
    if let Some(color) = query.color {
        let _ = write!(url, "&color={}", color_param(color));
    }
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
                out.push(HEX[usize::from(byte >> 4)] as char);
                out.push(HEX[usize::from(byte & 0x0F)] as char);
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
        && origin_tuple(&base).is_some()
        && origin_tuple(&base) == origin_tuple(&cand)
}

/// Joins a relative Bing path onto `origin`, rejecting non-leading-slash, protocol-relative,
/// backslash-prefixed, or cross-origin values.
pub(crate) fn join_origin_relative(origin: &str, relative: &str) -> Option<String> {
    if !relative.starts_with('/') || relative.starts_with("//") || relative.starts_with("/\\") {
        return None;
    }
    let joined = format!("{}{relative}", origin.trim_end_matches('/'));
    is_same_origin(origin, &joined).then_some(joined)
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
    mut headers: Option<HeaderMap>,
    bucket: Option<&Mutex<TokenBucket>>,
    retry_policy: RetryPolicy,
) -> Result<Vec<u8>, CoreError> {
    let mut attempt = 0;
    loop {
        if let Some(bucket) = bucket {
            acquire_bucket_token(bucket).await;
        }
        let req_headers = if attempt == retry_policy.max_retries {
            headers.take()
        } else {
            headers.clone()
        };
        let raw = net.get_raw(url, req_headers).await?;
        if raw.status == StatusCode::TOO_MANY_REQUESTS {
            let retry_after = parse_retry_after_secs(&raw.headers);
            let delay = retry_policy.backoff_delay(attempt, retry_after);
            if attempt == retry_policy.max_retries {
                return Err(CoreError::RateLimited {
                    retry_after_secs: delay.as_secs().max(1),
                });
            }
            attempt += 1;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_origin_relative_rejects_protocol_relative_and_backslash_prefixes() {
        assert_eq!(
            join_origin_relative("https://www.bing.com", "/th?id=OHR.Test"),
            Some("https://www.bing.com/th?id=OHR.Test".to_string())
        );
        assert_eq!(
            join_origin_relative("https://www.bing.com", "//evil.example/x.jpg"),
            None
        );
        assert_eq!(
            join_origin_relative("https://www.bing.com", "/\\evil.example/x.jpg"),
            None
        );
        assert_eq!(
            join_origin_relative("https://www.bing.com", "https://www.bing.com/ok.jpg"),
            None
        );
    }
}
