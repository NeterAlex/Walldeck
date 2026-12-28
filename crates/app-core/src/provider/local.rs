use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use crate::cache::stable_hash_hex;
use crate::model::{DownloadSource, FeedPage, FeedQuery, WallpaperItem};
use crate::provider::{BoxFuture, WallpaperProvider};
use crate::CoreError;

const MAX_SCAN_DEPTH: usize = 8;
const MAX_SCAN_FILES: usize = 5000;

#[derive(Clone)]
pub struct LocalFolderProvider {
    folders: Arc<RwLock<Vec<PathBuf>>>,
}

impl LocalFolderProvider {
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self {
            folders: Arc::new(RwLock::new(folders)),
        }
    }

    pub fn set_folders(&self, folders: Vec<PathBuf>) {
        let mut guard = self.folders.write().unwrap_or_else(|e| e.into_inner());
        *guard = folders;
    }

    pub fn scan(&self, query: &FeedQuery) -> Vec<WallpaperItem> {
        let folders = self
            .folders
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        scan_local_folders(
            &folders,
            query.min_width,
            query.min_height,
            true,
            &query.keyword,
        )
    }
}

fn supported_ext(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => Some("jpg"),
        "png" => Some("png"),
        "webp" => Some("webp"),
        _ => None,
    }
}

fn walk_dir_recursive(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_SCAN_DEPTH || out.len() >= MAX_SCAN_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_SCAN_FILES {
            break;
        }
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            walk_dir_recursive(&path, depth + 1, out);
        } else if file_type.is_file() && supported_ext(&path).is_some() {
            out.push(path);
        }
    }
}

/// Recursively scans local directories and filters candidates using only image
/// headers (`image::image_dimensions`), avoiding full pixel decoding.
pub fn scan_local_folders(
    folders: &[PathBuf],
    min_width: u32,
    min_height: u32,
    landscape_only: bool,
    keyword: &str,
) -> Vec<WallpaperItem> {
    let mut files = Vec::new();
    for folder in folders {
        if folder.is_dir() {
            walk_dir_recursive(folder, 0, &mut files);
        }
    }
    files.sort();
    files.dedup();

    let kw = keyword.trim().to_ascii_lowercase();
    let mut items = Vec::new();

    for path in files {
        let Some(ext) = supported_ext(&path) else {
            continue;
        };
        let title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("本地壁纸")
            .to_string();
        if !kw.is_empty() && !title.to_ascii_lowercase().contains(&kw) {
            continue;
        }
        let Ok((width, height)) = image::image_dimensions(&path) else {
            continue;
        };
        if landscape_only && width < height {
            continue;
        }
        if min_width > 0 && width < min_width {
            continue;
        }
        if min_height > 0 && height < min_height {
            continue;
        }
        let normalized = path.to_string_lossy().to_ascii_lowercase();
        let id = stable_hash_hex(&normalized);
        items.push(WallpaperItem {
            key: format!("local:{id}"),
            provider_id: "local".to_string(),
            id,
            title,
            width,
            height,
            thumb_url: String::new(),
            full_url: String::new(),
            fallback_full_url: None,
            page_url: String::new(),
            local_path: Some(path),
            category: Some("本地图库".to_string()),
            file_ext: ext.to_string(),
            author_name: None,
            author_url: None,
            download_location: None,
        });
    }

    items
}

impl WallpaperProvider for LocalFolderProvider {
    fn id(&self) -> &'static str {
        "local"
    }

    fn name(&self) -> &'static str {
        "本地图库"
    }

    fn fetch_featured(&self, query: &FeedQuery) -> BoxFuture<'_, Result<FeedPage, CoreError>> {
        let items = self.scan(query);
        Box::pin(async move {
            Ok(FeedPage {
                items,
                page: 1,
                has_more: false,
                from_cache: false,
            })
        })
    }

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
                primary_url: String::new(),
                fallback_url: None,
                local_path: item.local_path,
                ext: item.file_ext,
            })
        })
    }
}
