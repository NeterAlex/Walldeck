use std::collections::HashSet;
use std::path::Path;

pub use app_domain::ThemeTone;
use image::imageops::FilterType;

use crate::cache::decode_image_with_limits;
use crate::model::WallpaperItem;

const MAX_TONE_PROBES: usize = 24;

/// Returns the effective search keyword bias for theme-linked rotation, falling
/// back to built-in bright/dark keywords when custom keywords are empty.
pub fn effective_theme_keyword<'a>(
    tone: ThemeTone,
    custom_light: &'a str,
    custom_dark: &'a str,
) -> &'a str {
    let custom = tone.effective_keyword(custom_light, custom_dark).trim();
    if !custom.is_empty() {
        return custom;
    }
    match tone {
        ThemeTone::Light => "bright minimal daylight",
        ThemeTone::Dark => "dark moody night",
    }
}

/// Computes normalized Rec. 709 mean luminance in `0.0..=1.0` using magic-byte
/// format sniffing and explicit decode limits, downscaling to `32x32` first.
pub fn mean_luminance_from_file(path: &Path) -> Option<f32> {
    let img = decode_image_with_limits(path).ok()?;
    let small = img.resize_exact(32, 32, FilterType::Nearest).into_rgb8();
    let pixels = small.pixels();
    let mut sum = 0.0f64;
    let mut count = 0u64;
    for p in pixels {
        let r = f64::from(p[0]) / 255.0;
        let g = f64::from(p[1]) / 255.0;
        let b = f64::from(p[2]) / 255.0;
        sum += 0.2126 * r + 0.7152 * g + 0.0722 * b;
        count += 1;
    }
    if count == 0 {
        None
    } else {
        // Mean normalized Rec. 709 luminance is in 0.0..=1.0; f32 precision is sufficient.
        #[allow(clippy::cast_possible_truncation)]
        Some((sum / count as f64) as f32)
    }
}

pub fn luminance_matches_tone(luminance: f32, tone: ThemeTone) -> bool {
    match tone {
        ThemeTone::Light => luminance >= 0.48,
        ThemeTone::Dark => luminance < 0.48,
    }
}

/// Picks a candidate matching the desired `ThemeTone`, rotating from `cursor_seed`
/// and stopping at the first match (capped at `MAX_TONE_PROBES` probes).
pub fn pick_candidate_for_tone<'a>(
    candidates: &'a [WallpaperItem],
    blacklist: &HashSet<String>,
    current_key: Option<&str>,
    tone: ThemeTone,
    cursor_seed: usize,
    mut probe_luminance: impl FnMut(&WallpaperItem) -> Option<f32>,
) -> Option<&'a WallpaperItem> {
    let (count, exclude_current) =
        crate::scheduler::candidate_pool_info(candidates, blacklist, current_key)?;
    let start = cursor_seed % count;
    let probe_count = count.min(MAX_TONE_PROBES);
    let pool = || {
        candidates.iter().filter(|item| {
            crate::scheduler::is_candidate_eligible(item, blacklist, exclude_current, current_key)
        })
    };
    let mut fallback = None;
    for item in pool().cycle().skip(start).take(probe_count) {
        if fallback.is_none() {
            fallback = Some(item);
        }
        if probe_luminance(item).is_some_and(|lum| luminance_matches_tone(lum, tone)) {
            return Some(item);
        }
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestDir(std::path::PathBuf);

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn classifies_bright_and_dark_images() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = TestDir(std::env::temp_dir().join(format!("walldeck_lum_{nanos}")));
        std::fs::create_dir_all(&dir.0).unwrap();

        let bright = dir.0.join("bright.png");
        let dark = dir.0.join("dark.png");
        RgbImage::from_pixel(64, 36, Rgb([235, 240, 248]))
            .save(&bright)
            .unwrap();
        RgbImage::from_pixel(64, 36, Rgb([18, 22, 32]))
            .save(&dark)
            .unwrap();

        let l_bright = mean_luminance_from_file(&bright).unwrap();
        let l_dark = mean_luminance_from_file(&dark).unwrap();
        assert!(luminance_matches_tone(l_bright, ThemeTone::Light));
        assert!(!luminance_matches_tone(l_bright, ThemeTone::Dark));
        assert!(luminance_matches_tone(l_dark, ThemeTone::Dark));
        assert!(!luminance_matches_tone(l_dark, ThemeTone::Light));
    }

    #[test]
    fn pick_candidate_for_tone_caps_probes_and_skips_excluded() {
        let items: Vec<WallpaperItem> = (0..30)
            .map(|i| WallpaperItem {
                key: format!("bing:{i}"),
                provider_id: "bing".into(),
                id: i.to_string(),
                title: format!("Item {i}"),
                width: 1920,
                height: 1080,
                thumb_url: String::new(),
                full_url: String::new(),
                fallback_full_url: None,
                page_url: String::new(),
                local_path: None,
                category: None,
                file_ext: "jpg".into(),
                author_name: None,
                author_url: None,
                download_location: None,
            })
            .collect();

        // None match Light -> must stop probing at MAX_TONE_PROBES and fall back to pool[start].
        let mut probes = 0usize;
        let picked =
            pick_candidate_for_tone(&items, &HashSet::new(), None, ThemeTone::Light, 3, |_| {
                probes += 1;
                Some(0.1)
            })
            .unwrap();
        assert_eq!(probes, MAX_TONE_PROBES);
        assert_eq!(picked.key, "bing:3");

        // Blacklist & current skipped; matches first bright item within rotation order.
        let mut blacklist = HashSet::new();
        blacklist.insert("bing:0".to_string());
        let picked_match = pick_candidate_for_tone(
            &items[..4],
            &blacklist,
            Some("bing:1"),
            ThemeTone::Light,
            0,
            |item| if item.id == "3" { Some(0.9) } else { Some(0.1) },
        )
        .unwrap();
        assert_eq!(picked_match.key, "bing:3");

        // All blacklisted -> returns None.
        let all_black: HashSet<String> = items[..2].iter().map(|i| i.key.clone()).collect();
        assert!(
            pick_candidate_for_tone(&items[..2], &all_black, None, ThemeTone::Dark, 0, |_| Some(
                0.1
            ))
            .is_none()
        );
    }
}
