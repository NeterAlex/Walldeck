use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::SystemTime;

use app_domain::{LocalSortMode, OrientationFilter};

use crate::CoreError;
use crate::cache::stable_hash_hex;
use crate::model::{DownloadSource, FeedPage, FeedQuery, WallpaperItem, matches_all_terms};
use crate::provider::{BoxFuture, WallpaperProvider};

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
        let scoped: Vec<PathBuf> = match &query.local_folder {
            Some(selected) if folders.iter().any(|f| f == selected) => vec![selected.clone()],
            Some(_) => Vec::new(),
            None => folders,
        };
        scan_local_folders_with_options(
            &scoped,
            query.min_width,
            query.min_height,
            query.orientation,
            query.local_sort,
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
    let orientation = if landscape_only {
        OrientationFilter::Landscape
    } else {
        OrientationFilter::Any
    };
    scan_local_folders_with_options(
        folders,
        min_width,
        min_height,
        orientation,
        LocalSortMode::Name,
        keyword,
    )
}

pub fn scan_local_folders_with_options(
    folders: &[PathBuf],
    min_width: u32,
    min_height: u32,
    orientation: OrientationFilter,
    sort: LocalSortMode,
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

    let mut entries: Vec<(WallpaperItem, SystemTime)> = Vec::new();

    for path in files {
        let Some(ext) = supported_ext(&path) else {
            continue;
        };
        let title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("本地壁纸")
            .to_string();
        if !matches_all_terms(&title, keyword) {
            continue;
        }
        let Ok((width, height)) = image::image_dimensions(&path) else {
            continue;
        };
        if !orientation.matches_dims(width, height) {
            continue;
        }
        if !orientation.matches_min_dims(width, height, min_width, min_height) {
            continue;
        }
        let mtime = if sort == LocalSortMode::Newest {
            fs::metadata(&path)
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH)
        } else {
            SystemTime::UNIX_EPOCH
        };
        let normalized = path.to_string_lossy().to_ascii_lowercase();
        let id = stable_hash_hex(&normalized);
        entries.push((
            WallpaperItem {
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
            },
            mtime,
        ));
    }

    match sort {
        LocalSortMode::Newest => {
            entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.title.cmp(&b.0.title)))
        }
        LocalSortMode::Name => entries.sort_by_cached_key(|a| a.0.title.to_lowercase()),
        LocalSortMode::Resolution => entries.sort_by(|a, b| {
            let area_a = u64::from(a.0.width) * u64::from(a.0.height);
            let area_b = u64::from(b.0.width) * u64::from(b.0.height);
            area_b.cmp(&area_a).then_with(|| a.0.title.cmp(&b.0.title))
        }),
    }

    entries.into_iter().map(|(item, _)| item).collect()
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

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use std::time::UNIX_EPOCH;

    fn write_png(path: &Path, width: u32, height: u32) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        RgbImage::from_pixel(width, height, Rgb([40, 90, 140]))
            .save(path)
            .unwrap();
    }

    #[test]
    fn scan_sorts_filters_by_folder_and_respects_max_depth() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("walldeck_local_test_{nanos}"));
        let dir_a = root.join("alpha");
        let dir_b = root.join("beta");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();

        let small = dir_a.join("a_small.png");
        let large = dir_a.join("b_large.png");
        let other = dir_b.join("c_mid.png");
        write_png(&small, 1920, 1080);
        write_png(&large, 3840, 2160);
        write_png(&other, 2560, 1440);

        // Place an image past MAX_SCAN_DEPTH so walk_dir_recursive must skip it.
        let mut too_deep = dir_a.clone();
        for lvl in 0..=(MAX_SCAN_DEPTH + 1) {
            too_deep = too_deep.join(format!("d{lvl}"));
        }
        write_png(&too_deep.join("deep.png"), 3840, 2160);

        let by_name = scan_local_folders_with_options(
            &[dir_a.clone(), dir_b.clone()],
            1920,
            1080,
            OrientationFilter::Landscape,
            LocalSortMode::Name,
            "",
        );
        let names: Vec<_> = by_name.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(names, vec!["a_small", "b_large", "c_mid"]);

        let by_res = scan_local_folders_with_options(
            &[dir_a.clone(), dir_b.clone()],
            1920,
            1080,
            OrientationFilter::Landscape,
            LocalSortMode::Resolution,
            "",
        );
        let res_names: Vec<_> = by_res.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(res_names, vec!["b_large", "c_mid", "a_small"]);

        let provider = LocalFolderProvider::new(vec![dir_a.clone(), dir_b.clone()]);
        let scoped_query = FeedQuery {
            local_folder: Some(dir_b.clone()),
            local_sort: LocalSortMode::Newest,
            ..FeedQuery::default()
        };
        let scoped = provider.scan(&scoped_query);
        assert_eq!(scoped.len(), 1);
        assert_eq!(scoped[0].title, "c_mid");

        let unknown_query = FeedQuery {
            local_folder: Some(root.join("unconfigured")),
            ..FeedQuery::default()
        };
        assert!(provider.scan(&unknown_query).is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
