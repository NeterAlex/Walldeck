pub mod bing;
pub mod bing_archive;
pub mod konachan;
pub mod local;
pub mod pexels;
pub mod unsplash;
pub mod wallhaven;

use std::future::Future;
use std::pin::Pin;

pub use bing::BingProvider;
pub use bing_archive::{
    BING_ARCHIVE_MIN_YM, BingArchiveProvider, clamp_year_month, shift_year_month,
};
pub use konachan::KonachanProvider;
pub use local::{LocalFolderProvider, scan_local_folders};
pub use pexels::PexelsProvider;
pub use unsplash::UnsplashProvider;
pub use wallhaven::WallhavenProvider;

use crate::{CoreError, DownloadSource, FeedPage, FeedQuery, WallpaperItem};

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

/// Minimal RFC 3986 percent-encoder for query parameter values.
pub(crate) fn encode_query_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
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
