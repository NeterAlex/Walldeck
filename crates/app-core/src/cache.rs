use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;

use crate::CoreError;
use crate::http::NetRuntime;
use crate::model::WallpaperItem;

const MAX_THUMB_WIDTH: u32 = 640;
const MAX_SANITIZED_KEY_LEN: usize = 64;
const MAX_DECODE_DIM: u32 = 16_384;
const MAX_DECODE_ALLOC_BYTES: u64 = 256 * 1024 * 1024;
const STALE_TEMP_AGE: std::time::Duration = std::time::Duration::from_secs(10 * 60);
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
        self.thumb_bytes.saturating_add(self.original_bytes)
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
            .take(MAX_SANITIZED_KEY_LEN)
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.wallpapers_dir
            .join(format!("{sanitized}_{}.{safe_ext}", stable_hash_hex(key)))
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
            let pid = std::process::id();
            let seq = THUMB_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let hash = stable_hash_hex(&item.key);
            let tmp_src = self.thumbs_dir.join(format!(".{hash}.dl.{pid}.{seq}.tmp"));
            let url = item.thumb_url.clone();
            let fallback = item.fallback_full_url.clone();
            let tmp_dl = tmp_src.clone();
            let net_clone = net.clone();
            let res =
                net.block_on(async move { net_clone.download_to_file(&url, &tmp_dl).await })?;
            match res {
                Ok(_) => {
                    let finalize = finalize_remote_thumbnail(&tmp_src, &dest);
                    if finalize.is_err() {
                        let _ = fs::remove_file(&tmp_src);
                    }
                    finalize?;
                }
                Err(primary_err) => {
                    let _ = fs::remove_file(&tmp_src);
                    if let Some(fb) = fallback {
                        let tmp_fb = self.thumbs_dir.join(format!(".{hash}.fb.{pid}.{seq}.tmp"));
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
            return Err(CoreError::Decode(
                "wallpaper has no thumbnail source".into(),
            ));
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

        if sniff_image_kind(&dest).is_none() {
            let _ = fs::remove_file(&dest);
            return Err(CoreError::Decode(
                "downloaded wallpaper is not a supported image".into(),
            ));
        }

        let _ = evict_dir_lru(
            &self.wallpapers_dir,
            original_limit_bytes,
            Some(protected),
            Some(&dest),
        );
        Ok(dest)
    }

    pub fn evict_thumbs_lru(&self, limit_bytes: u64) -> EvictionReport {
        evict_dir_lru(&self.thumbs_dir, limit_bytes, None, None)
    }

    pub fn evict_originals_lru(
        &self,
        limit_bytes: u64,
        protected: &HashSet<PathBuf>,
    ) -> EvictionReport {
        evict_dir_lru(&self.wallpapers_dir, limit_bytes, Some(protected), None)
    }

    pub fn clear_thumbs(&self) -> EvictionReport {
        evict_dir_lru(&self.thumbs_dir, 0, None, None)
    }

    pub fn clear_unprotected_originals(&self, protected: &HashSet<PathBuf>) -> EvictionReport {
        evict_dir_lru(&self.wallpapers_dir, 0, Some(protected), None)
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

fn finalize_remote_thumbnail(tmp_src: &Path, dest: &Path) -> Result<(), CoreError> {
    let Some(kind) = sniff_image_kind(tmp_src) else {
        return Err(CoreError::Decode(
            "downloaded thumbnail is not a supported image".into(),
        ));
    };
    let size = fs::metadata(tmp_src).map(|m| m.len()).unwrap_or(0);
    // Re-encode if oversized or non-JPEG so `.jpg` thumbnails are always valid JPEGs
    // and `theme_sync` / decoders never fail on mislabeled PNG/WebP bytes.
    if size > REMOTE_THUMB_DOWNSCALE_THRESHOLD_BYTES || kind != "jpg" {
        generate_local_thumbnail(tmp_src, dest)?;
        let _ = fs::remove_file(tmp_src);
    } else {
        fs::rename(tmp_src, dest)?;
    }
    Ok(())
}

pub(crate) fn decode_image_with_limits(src: &Path) -> Result<image::DynamicImage, CoreError> {
    let mut reader = image::ImageReader::open(src)
        .map_err(|e| CoreError::Decode(e.to_string()))?
        .with_guessed_format()
        .map_err(|e| CoreError::Decode(e.to_string()))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DECODE_DIM);
    limits.max_image_height = Some(MAX_DECODE_DIM);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|e| CoreError::Decode(e.to_string()))
}

fn write_rgb_jpeg_atomic(rgb: &image::RgbImage, dest: &Path, quality: u8) -> Result<(), CoreError> {
    let parent = dest
        .parent()
        .ok_or_else(|| CoreError::Decode("image path has no parent".into()))?;
    fs::create_dir_all(parent)?;
    let seq = THUMB_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".img.{}.{seq}.tmp", std::process::id()));
    let encode_res = (|| -> Result<(), CoreError> {
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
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
        writer
            .into_inner()
            .map_err(std::io::Error::from)?
            .sync_all()?;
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

fn is_temp_file_name(name: &std::ffi::OsStr) -> bool {
    let Some(s) = name.to_str() else {
        return false;
    };
    s.starts_with('.') && (s.ends_with(".tmp") || s.contains(".tmp.") || s.contains(".dl."))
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
        return Err(CoreError::Decode(
            "lock screen source image is empty".into(),
        ));
    }
    fs::create_dir_all(staging_dir)?;

    let sniffed = sniff_image_kind(src);
    let passthrough_ext = match sniffed {
        Some("jpg") => Some("jpg"),
        Some("png") => Some("png"),
        _ => None,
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
        let tmp = staging_dir.join(format!(".lock.{}.{seq}.tmp", std::process::id()));
        if let Err(err) = fs::copy(src, &tmp).and_then(|_| {
            clear_readonly_if_set(&tmp);
            fs::rename(&tmp, &dest)
        }) {
            clear_readonly_if_set(&tmp);
            let _ = fs::remove_file(&tmp);
            return Err(CoreError::Io(err));
        }
    } else {
        let img = decode_image_with_limits(src)?;
        write_rgb_jpeg_atomic(&img.to_rgb8(), &dest, LOCK_SCREEN_JPEG_QUALITY)?;
    }

    Ok(dest)
}

/// Removes previous staged `lockscreen_*` files and leftover `.lock*.tmp*`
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
        let is_staged_or_tmp = name.and_then(|n| n.to_str()).is_some_and(|n| {
            n.starts_with(LOCK_SCREEN_FILE_PREFIX)
                || (n.starts_with(".lockscreen_") && n.contains(".tmp."))
                || (n.starts_with(".lock.") && n.ends_with(".tmp"))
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
    let img = decode_image_with_limits(src)?;
    let thumb = if img.width() > MAX_THUMB_WIDTH {
        let new_h = ((f64::from(img.height()))
            * (f64::from(MAX_THUMB_WIDTH) / f64::from(img.width())))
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
        if path.file_name().is_some_and(is_temp_file_name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let len = meta.len();
        total = total.saturating_add(len);
        count += 1;
        if let Some(p) = protected
            && p.contains(&path)
        {
            prot_bytes = prot_bytes.saturating_add(len);
        }
    }
    (total, count, prot_bytes)
}

fn evict_dir_lru(
    dir: &Path,
    limit_bytes: u64,
    protected: Option<&HashSet<PathBuf>>,
    extra_protected: Option<&Path>,
) -> EvictionReport {
    let Ok(entries) = fs::read_dir(dir) else {
        return EvictionReport::default();
    };
    let now = SystemTime::now();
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
        let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        if path.file_name().is_some_and(is_temp_file_name) {
            // Only reap orphaned temp files older than STALE_TEMP_AGE so active writers are untouched.
            if now
                .duration_since(mtime)
                .is_ok_and(|age| age >= STALE_TEMP_AGE)
            {
                let _ = fs::remove_file(&path);
            }
            continue;
        }
        let len = meta.len();
        let is_prot = protected.is_some_and(|set| set.contains(&path))
            || extra_protected.is_some_and(|p| p == path);
        total = total.saturating_add(len);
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
            report.freed_bytes = report.freed_bytes.saturating_add(len);
        }
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!("walldeck_{label}_{nanos}"));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn evicts_oldest_unprotected_files_respecting_protected_set() {
        let dir = TestDir::new("cache");
        let thumbs = dir.0.join("thumbs");
        let originals = dir.0.join("wallpapers");
        fs::create_dir_all(&thumbs).unwrap();
        fs::create_dir_all(&originals).unwrap();

        let p1 = originals.join("old_fav.jpg");
        let p2 = originals.join("old_temp.jpg");
        let p3 = originals.join("new_temp.jpg");
        let active_tmp = originals.join(".dl.123.1.abc.tmp");
        fs::write(&p1, vec![1u8; 500]).unwrap();
        fs::write(&p2, vec![2u8; 500]).unwrap();
        fs::write(&p3, vec![3u8; 500]).unwrap();
        fs::write(&active_tmp, vec![4u8; 500]).unwrap();

        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        fs::OpenOptions::new()
            .write(true)
            .open(&p1)
            .unwrap()
            .set_modified(t0)
            .unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&p2)
            .unwrap()
            .set_modified(t0 + Duration::from_secs(10))
            .unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&p3)
            .unwrap()
            .set_modified(t0 + Duration::from_secs(20))
            .unwrap();

        let mut protected = HashSet::new();
        protected.insert(p1.clone());

        let cache = DiskCache::new(thumbs, originals);
        let report = cache.evict_originals_lru(1000, &protected);
        assert_eq!(report.removed_files, 1);
        assert!(p1.exists(), "protected favorite must remain");
        assert!(!p2.exists(), "oldest unprotected file must be evicted");
        assert!(p3.exists(), "newer file must remain");
        assert!(active_tmp.exists(), "active temp file must not be evicted");
    }

    #[test]
    fn stages_mislabeled_webp_as_jpeg_and_cleans_old_and_tmp_files() {
        let dir = TestDir::new("lock_stage");
        let staging = dir.0.join("lockscreen");
        fs::create_dir_all(&staging).unwrap();

        // Write valid WebP bytes under a deceptive `.jpg` extension.
        let mislabeled = dir.0.join("fake.jpg");
        image::RgbImage::from_pixel(4, 4, image::Rgb([10, 120, 220]))
            .save_with_format(&mislabeled, image::ImageFormat::WebP)
            .unwrap();
        let stale_tmp = staging.join(".lockscreen_old.jpg.tmp.999");
        fs::write(&stale_tmp, b"tmp").unwrap();

        let readonly_src = dir.0.join("readonly.jpg");
        image::RgbImage::from_pixel(4, 4, image::Rgb([20, 30, 40]))
            .save_with_format(&readonly_src, image::ImageFormat::Jpeg)
            .unwrap();
        let mut perms = fs::metadata(&readonly_src).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&readonly_src, perms).unwrap();
        let ro_staged = stage_lock_screen_image(&readonly_src, &staging).unwrap();
        #[cfg(windows)]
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
    }

    #[test]
    fn finalize_remote_thumbnail_rejects_non_image_and_transcodes_png() {
        let dir = TestDir::new("thumb_finalize");
        let bad = dir.0.join("bad.tmp");
        let dest_bad = dir.0.join("bad.jpg");
        fs::write(&bad, b"<html>not an image</html>").unwrap();
        assert!(finalize_remote_thumbnail(&bad, &dest_bad).is_err());
        assert!(!dest_bad.exists());

        let png = dir.0.join("small.tmp");
        let dest_jpg = dir.0.join("small.jpg");
        image::RgbImage::from_pixel(8, 8, image::Rgb([100, 150, 200]))
            .save_with_format(&png, image::ImageFormat::Png)
            .unwrap();
        finalize_remote_thumbnail(&png, &dest_jpg).unwrap();
        assert_eq!(sniff_image_kind(&dest_jpg), Some("jpg"));
    }

    #[test]
    fn original_path_caps_sanitized_key_length() {
        let cache = DiskCache::new(PathBuf::from("t"), PathBuf::from("w"));
        let long_key = format!("konachan:{}", "a".repeat(400));
        let path = cache.original_path_for(&long_key, "png");
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.len() < 100);
        assert!(name.ends_with(".png"));
    }
}
