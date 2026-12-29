use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;

use crate::http::NetRuntime;
use crate::model::WallpaperItem;
use crate::CoreError;

const MAX_THUMB_WIDTH: u32 = 640;
const REMOTE_THUMB_DOWNSCALE_THRESHOLD_BYTES: u64 = 180 * 1024;
const THUMB_JPEG_QUALITY: u8 = 82;
const LOCK_SCREEN_JPEG_QUALITY: u8 = 92;
const LOCK_SCREEN_FILE_PREFIX: &str = "lockscreen_";
static LOCK_SCREEN_SEQ: AtomicU64 = AtomicU64::new(0);
static THUMB_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Deterministic 64-bit FNV-1a hex digest used for cache file names.
pub fn stable_hash_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub thumb_bytes: u64,
    pub thumb_count: usize,
    pub original_bytes: u64,
    pub original_count: usize,
    pub protected_original_bytes: u64,
}

impl CacheStats {
    pub fn total_bytes(&self) -> u64 {
        self.thumb_bytes + self.original_bytes
    }

    pub fn format_mb(bytes: u64) -> String {
        if bytes >= 1024 * 1024 * 1024 {
            format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
        } else {
            format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EvictionReport {
    pub removed_files: usize,
    pub freed_bytes: u64,
}

/// Manages L2 disk thumbnails (`cache/thumbs/`) and L3 downloaded originals (`wallpapers/`).
#[derive(Debug, Clone)]
pub struct DiskCache {
    pub thumbs_dir: PathBuf,
    pub wallpapers_dir: PathBuf,
}

impl DiskCache {
    pub fn new(thumbs_dir: PathBuf, wallpapers_dir: PathBuf) -> Self {
        Self {
            thumbs_dir,
            wallpapers_dir,
        }
    }

    pub fn thumb_path_for(&self, key: &str) -> PathBuf {
        self.thumbs_dir
            .join(format!("{}.jpg", stable_hash_hex(key)))
    }

    pub fn original_path_for(&self, key: &str, ext: &str) -> PathBuf {
        let safe_ext = match ext.to_ascii_lowercase().as_str() {
            "png" => "png",
            "webp" => "webp",
            _ => "jpg",
        };
        let sanitized: String = key
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.wallpapers_dir
            .join(format!("{sanitized}_{}.{safe_ext}", &stable_hash_hex(key)[..6]))
    }

    /// Returns an L2 cached thumbnail path, generating or downloading it if missing.
    pub fn ensure_thumbnail(
        &self,
        net: &NetRuntime,
        item: &WallpaperItem,
        thumb_limit_bytes: u64,
    ) -> Result<PathBuf, CoreError> {
        let dest = self.thumb_path_for(&item.key);
        if dest.is_file() {
            touch_file(&dest);
            return Ok(dest);
        }

        if let Some(local_src) = &item.local_path
            && local_src.is_file()
        {
            generate_local_thumbnail(local_src, &dest)?;
        } else if !item.thumb_url.is_empty() {
            let url = item.thumb_url.clone();
            let fallback = item.fallback_full_url.clone();
            let seq = THUMB_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let tmp_src = self
                .thumbs_dir
                .join(format!(".{}.dl.tmp.{seq}", stable_hash_hex(&item.key)));
            let tmp_dl = tmp_src.clone();
            let net_clone = net.clone();
            let res =
                net.block_on(async move { net_clone.download_to_file(&url, &tmp_dl).await })?;
            match res {
                Ok(_) => {
                    let size = fs::metadata(&tmp_src).map(|m| m.len()).unwrap_or(0);
                    if size > REMOTE_THUMB_DOWNSCALE_THRESHOLD_BYTES
                        && generate_local_thumbnail(&tmp_src, &dest).is_ok()
                    {
                        let _ = fs::remove_file(&tmp_src);
                    } else {
                        fs::rename(&tmp_src, &dest).inspect_err(|_| {
                            let _ = fs::remove_file(&tmp_src);
                        })?;
                    }
                }
                Err(primary_err) => {
                    let _ = fs::remove_file(&tmp_src);
                    if let Some(fb) = fallback {
                        let tmp_fb = self
                            .thumbs_dir
                            .join(format!(".{}.fb.tmp.{seq}", stable_hash_hex(&item.key)));
                        let tmp_clone = tmp_fb.clone();
                        let net_clone = net.clone();
                        let fb_res = net.block_on(async move {
                            net_clone.download_to_file(&fb, &tmp_clone).await
                        })?;
                        if fb_res.is_ok() {
                            let gen_res = generate_local_thumbnail(&tmp_fb, &dest);
                            let _ = fs::remove_file(&tmp_fb);
                            gen_res?;
                        } else {
                            let _ = fs::remove_file(&tmp_fb);
                            return Err(primary_err);
                        }
                    } else {
                        return Err(primary_err);
                    }
                }
            }
        } else {
            return Err(CoreError::Decode("wallpaper has no thumbnail source".into()));
        }

        let _ = self.evict_thumbs_lru(thumb_limit_bytes);
        Ok(dest)
    }

    /// Returns the existing local or L3 cached original path without downloading.
    pub fn existing_original_path(&self, item: &WallpaperItem) -> Option<PathBuf> {
        if let Some(local_src) = &item.local_path
            && local_src.is_file()
        {
            return Some(local_src.clone());
        }
        let dest = self.original_path_for(&item.key, &item.file_ext);
        dest.is_file().then_some(dest)
    }

    /// Ensures the full-resolution wallpaper exists locally in L3 (or returns local source path).
    pub fn ensure_original(
        &self,
        net: &NetRuntime,
        item: &WallpaperItem,
        original_limit_bytes: u64,
        protected: &HashSet<PathBuf>,
    ) -> Result<PathBuf, CoreError> {
        if let Some(local_src) = &item.local_path
            && local_src.is_file()
        {
            return Ok(local_src.clone());
        }

        let dest = self.original_path_for(&item.key, &item.file_ext);
        if dest.is_file() {
            touch_file(&dest);
            return Ok(dest);
        }

        let primary = item.full_url.clone();
        let fallback = item.fallback_full_url.clone();
        let dest_clone = dest.clone();
        let net_clone = net.clone();

        let res = net.block_on(async move {
            match net_clone.download_to_file(&primary, &dest_clone).await {
                Ok(n) => Ok(n),
                Err(first_err) => {
                    if let Some(fb) = fallback {
                        tracing::warn!(
                            error = %first_err,
                            fallback = %fb,
                            "primary wallpaper download failed; trying fallback"
                        );
                        net_clone.download_to_file(&fb, &dest_clone).await
                    } else {
                        Err(first_err)
                    }
                }
            }
        })?;
        res?;

        let mut next_protected = protected.clone();
        next_protected.insert(dest.clone());
        let _ = self.evict_originals_lru(original_limit_bytes, &next_protected);
        Ok(dest)
    }

    pub fn evict_thumbs_lru(&self, limit_bytes: u64) -> EvictionReport {
        evict_dir_lru(&self.thumbs_dir, limit_bytes, None)
    }

    pub fn evict_originals_lru(
        &self,
        limit_bytes: u64,
        protected: &HashSet<PathBuf>,
    ) -> EvictionReport {
        evict_dir_lru(&self.wallpapers_dir, limit_bytes, Some(protected))
    }

    pub fn clear_thumbs(&self) -> EvictionReport {
        evict_dir_lru(&self.thumbs_dir, 0, None)
    }

    pub fn clear_unprotected_originals(&self, protected: &HashSet<PathBuf>) -> EvictionReport {
        evict_dir_lru(&self.wallpapers_dir, 0, Some(protected))
    }

    pub fn stats(&self, protected: &HashSet<PathBuf>) -> CacheStats {
        let (thumb_bytes, thumb_count, _) = dir_usage(&self.thumbs_dir, None);
        let (original_bytes, original_count, protected_original_bytes) =
            dir_usage(&self.wallpapers_dir, Some(protected));
        CacheStats {
            thumb_bytes,
            thumb_count,
            original_bytes,
            original_count,
            protected_original_bytes,
        }
    }
}

fn write_rgb_jpeg_atomic(
    rgb: &image::RgbImage,
    dest: &Path,
    quality: u8,
) -> Result<(), CoreError> {
    let parent = dest
        .parent()
        .ok_or_else(|| CoreError::Decode("image path has no parent".into()))?;
    fs::create_dir_all(parent)?;
    let seq = THUMB_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(
        ".{}.tmp.{}.{seq}",
        dest.file_name().and_then(|s| s.to_str()).unwrap_or("img"),
        std::process::id()
    ));
    let encode_res = (|| -> Result<(), CoreError> {
        let file = File::create(&tmp)?;
        let mut writer = BufWriter::new(file);
        let mut enc = JpegEncoder::new_with_quality(&mut writer, quality);
        enc.encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| CoreError::Decode(e.to_string()))?;
        writer.flush()?;
        Ok(())
    })();

    if let Err(err) = encode_res {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    fs::rename(&tmp, dest).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        CoreError::Io(err)
    })?;
    Ok(())
}

fn clear_readonly_if_set(path: &Path) {
    #[cfg(windows)]
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            // Safe on Windows: clears FILE_ATTRIBUTE_READONLY without changing NTFS ACLs.
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
    }
    #[cfg(not(windows))]
    let _ = path;
}

fn sniff_image_kind(src: &Path) -> Option<&'static str> {
    let mut buf = [0u8; 12];
    let mut file = File::open(src).ok()?;
    let n = file.read(&mut buf).ok()?;
    let head = &buf[..n];
    if head.len() >= 3 && head[..3] == [0xFF, 0xD8, 0xFF] {
        Some("jpg")
    } else if head.len() >= 8 && head[..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
        Some("png")
    } else if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// Stages a source image into `staging_dir` under a unique filename so Windows
/// does not treat consecutive lock screen updates as a no-op.
///
/// Copies `jpg`/`jpeg`/`png` losslessly with zero re-encoding, and transcodes
/// `webp` (including WebP bytes mislabeled as `.jpg`) or unknown formats to RGB
/// JPEG for universal WIC compatibility.
pub fn stage_lock_screen_image(src: &Path, staging_dir: &Path) -> Result<PathBuf, CoreError> {
    if !src.is_file() {
        return Err(CoreError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("lock screen source file not found: {}", src.display()),
        )));
    }
    if fs::metadata(src)?.len() == 0 {
        return Err(CoreError::Decode("lock screen source image is empty".into()));
    }
    fs::create_dir_all(staging_dir)?;

    let sniffed = sniff_image_kind(src);
    let raw_ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let passthrough_ext = match sniffed {
        Some("jpg") => Some("jpg"),
        Some("png") => Some("png"),
        Some("webp") => None,
        _ => match raw_ext.as_deref() {
            Some("jpg" | "jpeg") => Some("jpg"),
            Some("png") => Some("png"),
            _ => None,
        },
    };

    let ts_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = LOCK_SCREEN_SEQ.fetch_add(1, Ordering::Relaxed);
    let hash = &stable_hash_hex(&src.to_string_lossy())[..6];
    let target_ext = passthrough_ext.unwrap_or("jpg");
    let dest = staging_dir.join(format!(
        "{LOCK_SCREEN_FILE_PREFIX}{ts_ms}_{seq}_{hash}.{target_ext}"
    ));

    if passthrough_ext.is_some() {
        let tmp = staging_dir.join(format!(
            ".{}.tmp.{}",
            dest.file_name().and_then(|s| s.to_str()).unwrap_or("lock"),
            std::process::id()
        ));
        if let Err(err) = fs::copy(src, &tmp).and_then(|_| {
            clear_readonly_if_set(&tmp);
            fs::rename(&tmp, &dest)
        }) {
            clear_readonly_if_set(&tmp);
            let _ = fs::remove_file(&tmp);
            return Err(CoreError::Io(err));
        }
    } else {
        let img = image::ImageReader::open(src)
            .map_err(|e| CoreError::Decode(e.to_string()))?
            .with_guessed_format()
            .map_err(|e| CoreError::Decode(e.to_string()))?
            .decode()
            .map_err(|e| CoreError::Decode(e.to_string()))?;
        write_rgb_jpeg_atomic(&img.to_rgb8(), &dest, LOCK_SCREEN_JPEG_QUALITY)?;
    }

    Ok(dest)
}

/// Removes previous staged `lockscreen_*` files and leftover `.lockscreen_*.tmp.*`
/// files in `staging_dir`, keeping `keep`.
pub fn cleanup_old_lock_screen_files(staging_dir: &Path, keep: &Path) {
    let Ok(entries) = fs::read_dir(staging_dir) else {
        return;
    };
    let keep_name = keep.file_name();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name();
        if name == keep_name {
            continue;
        }
        let is_staged_or_tmp = name
            .and_then(|n| n.to_str())
            .is_some_and(|n| {
                n.starts_with(LOCK_SCREEN_FILE_PREFIX)
                    || (n.starts_with(".lockscreen_") && n.contains(".tmp."))
            });
        if is_staged_or_tmp
            && entry.metadata().is_ok_and(|m| m.is_file())
            && fs::remove_file(&path).is_err()
        {
            clear_readonly_if_set(&path);
            let _ = fs::remove_file(&path);
        }
    }
}

fn generate_local_thumbnail(src: &Path, dest: &Path) -> Result<(), CoreError> {
    let img = image::ImageReader::open(src)
        .map_err(|e| CoreError::Decode(e.to_string()))?
        .with_guessed_format()
        .map_err(|e| CoreError::Decode(e.to_string()))?
        .decode()
        .map_err(|e| CoreError::Decode(e.to_string()))?;
    let thumb = if img.width() > MAX_THUMB_WIDTH {
        let new_h = ((img.height() as f64) * (MAX_THUMB_WIDTH as f64 / img.width() as f64))
            .round()
            .max(1.0) as u32;
        img.resize_exact(MAX_THUMB_WIDTH, new_h, FilterType::Triangle)
    } else {
        img
    };
    write_rgb_jpeg_atomic(&thumb.to_rgb8(), dest, THUMB_JPEG_QUALITY)
}

fn touch_file(path: &Path) {
    if let Ok(file) = fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

fn dir_usage(dir: &Path, protected: Option<&HashSet<PathBuf>>) -> (u64, usize, u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0, 0);
    };
    let mut total = 0u64;
    let mut count = 0usize;
    let mut prot_bytes = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let len = meta.len();
        total += len;
        count += 1;
        if let Some(p) = protected
            && p.contains(&path)
        {
            prot_bytes += len;
        }
    }
    (total, count, prot_bytes)
}

fn evict_dir_lru(
    dir: &Path,
    limit_bytes: u64,
    protected: Option<&HashSet<PathBuf>>,
) -> EvictionReport {
    let Ok(entries) = fs::read_dir(dir) else {
        return EvictionReport::default();
    };
    let mut files: Vec<(PathBuf, u64, SystemTime, bool)> = Vec::new();
    let mut total = 0u64;

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let len = meta.len();
        let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let is_prot = protected.is_some_and(|set| set.contains(&path));
        total += len;
        files.push((path, len, mtime, is_prot));
    }

    if total <= limit_bytes {
        return EvictionReport::default();
    }

    files.sort_by_key(|(_, _, mtime, _)| *mtime);
    let mut report = EvictionReport::default();

    for (path, len, _, is_prot) in files {
        if total <= limit_bytes {
            break;
        }
        if is_prot {
            continue;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
            report.removed_files += 1;
            report.freed_bytes += len;
        }
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn evicts_oldest_unprotected_files_respecting_protected_set() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("walldeck_cache_{nanos}"));
        let thumbs = dir.join("thumbs");
        let originals = dir.join("wallpapers");
        fs::create_dir_all(&thumbs).unwrap();
        fs::create_dir_all(&originals).unwrap();

        let p1 = originals.join("old_fav.jpg");
        let p2 = originals.join("old_temp.jpg");
        let p3 = originals.join("new_temp.jpg");
        fs::write(&p1, vec![1u8; 500]).unwrap();
        fs::write(&p2, vec![2u8; 500]).unwrap();
        fs::write(&p3, vec![3u8; 500]).unwrap();

        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        fs::OpenOptions::new().write(true).open(&p1).unwrap().set_modified(t0).unwrap();
        fs::OpenOptions::new().write(true).open(&p2).unwrap().set_modified(t0 + Duration::from_secs(10)).unwrap();
        fs::OpenOptions::new().write(true).open(&p3).unwrap().set_modified(t0 + Duration::from_secs(20)).unwrap();

        let mut protected = HashSet::new();
        protected.insert(p1.clone());

        let cache = DiskCache::new(thumbs, originals);
        let report = cache.evict_originals_lru(1000, &protected);
        assert_eq!(report.removed_files, 1);
        assert!(p1.exists(), "protected favorite must remain");
        assert!(!p2.exists(), "oldest unprotected file must be evicted");
        assert!(p3.exists(), "newer file must remain");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stages_mislabeled_webp_as_jpeg_and_cleans_old_and_tmp_files() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("walldeck_lock_stage_{nanos}"));
        let staging = dir.join("lockscreen");
        fs::create_dir_all(&staging).unwrap();

        // Write valid WebP bytes under a deceptive `.jpg` extension.
        let mislabeled = dir.join("fake.jpg");
        image::RgbImage::from_pixel(4, 4, image::Rgb([10, 120, 220]))
            .save_with_format(&mislabeled, image::ImageFormat::WebP)
            .unwrap();
        let stale_tmp = staging.join(".lockscreen_old.jpg.tmp.999");
        fs::write(&stale_tmp, b"tmp").unwrap();

        let readonly_src = dir.join("readonly.jpg");
        fs::write(&readonly_src, b"fakejpg").unwrap();
        let mut perms = fs::metadata(&readonly_src).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&readonly_src, perms).unwrap();
        let ro_staged = stage_lock_screen_image(&readonly_src, &staging).unwrap();
        assert!(!fs::metadata(&ro_staged).unwrap().permissions().readonly());

        let first = stage_lock_screen_image(&mislabeled, &staging).unwrap();
        let second = stage_lock_screen_image(&mislabeled, &staging).unwrap();
        assert_ne!(first, second);
        assert_eq!(first.extension().and_then(|e| e.to_str()), Some("jpg"));
        assert_eq!(sniff_image_kind(&second), Some("jpg"));

        cleanup_old_lock_screen_files(&staging, &second);
        assert!(!first.exists());
        assert!(!ro_staged.exists());
        assert!(!stale_tmp.exists());
        assert!(second.exists());

        clear_readonly_if_set(&readonly_src);
        let _ = fs::remove_dir_all(&dir);
    }
}
