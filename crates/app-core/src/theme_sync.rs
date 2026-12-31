use std::collections::HashSet;
use std::path::Path;

pub use app_domain::ThemeTone;
use image::ImageReader;
use image::imageops::FilterType;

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
    let mut reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let small = img.resize_exact(32, 32, FilterType::Nearest).to_rgb8();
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
    let eligible: Vec<&WallpaperItem> = candidates
        .iter()
        .filter(|i| !blacklist.contains(&i.key) && current_key != Some(i.key.as_str()))
        .collect();
    let pool = if eligible.is_empty() {
        candidates
            .iter()
            .filter(|i| !blacklist.contains(&i.key))
            .collect::<Vec<_>>()
    } else {
        eligible
    };
    if pool.is_empty() {
        return None;
    }
    let start = cursor_seed % pool.len();
    let probe_count = pool.len().min(MAX_TONE_PROBES);
    for offset in 0..probe_count {
        let item = pool[(start + offset) % pool.len()];
        if probe_luminance(item).is_some_and(|lum| luminance_matches_tone(lum, tone)) {
            return Some(item);
        }
    }
    Some(pool[start])
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn classifies_bright_and_dark_images() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("walldeck_lum_{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();

        let bright = dir.join("bright.png");
        let dark = dir.join("dark.png");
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

        let _ = std::fs::remove_dir_all(&dir);
    }
}
