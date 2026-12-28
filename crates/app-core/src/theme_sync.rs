use std::collections::HashSet;
use std::path::Path;

use image::imageops::FilterType;

use crate::model::WallpaperItem;

/// Desired wallpaper brightness tone derived from Windows system light/dark mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeTone {
    Light,
    Dark,
}

impl ThemeTone {
    pub fn from_is_light(is_light: bool) -> Self {
        if is_light { Self::Light } else { Self::Dark }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "浅色",
            Self::Dark => "深色",
        }
    }

    /// Returns the effective search keyword bias for theme-linked rotation.
    pub fn effective_keyword<'a>(
        self,
        custom_light: &'a str,
        custom_dark: &'a str,
    ) -> &'a str {
        match self {
            Self::Light => {
                let k = custom_light.trim();
                if k.is_empty() {
                    "bright minimal daylight"
                } else {
                    k
                }
            }
            Self::Dark => {
                let k = custom_dark.trim();
                if k.is_empty() {
                    "dark moody night"
                } else {
                    k
                }
            }
        }
    }
}

/// Computes normalized Rec. 709 mean luminance in `0.0..=1.0` by downscaling
/// to `32x32` first for minimal CPU and memory usage.
pub fn mean_luminance_from_file(path: &Path) -> Option<f32> {
    let img = image::open(path).ok()?;
    let small = img.resize_exact(32, 32, FilterType::Nearest).to_rgb8();
    let pixels = small.pixels();
    let mut sum = 0.0f64;
    let mut count = 0u64;
    for p in pixels {
        let r = p[0] as f64 / 255.0;
        let g = p[1] as f64 / 255.0;
        let b = p[2] as f64 / 255.0;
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

/// Picks a candidate matching the desired `ThemeTone` using a caller-provided
/// luminance probe, falling back gracefully to any eligible candidate.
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
    let matched: Vec<&WallpaperItem> = pool
        .iter()
        .copied()
        .filter(|item| probe_luminance(item).is_some_and(|lum| luminance_matches_tone(lum, tone)))
        .collect();
    if !matched.is_empty() {
        Some(matched[cursor_seed % matched.len()])
    } else {
        Some(pool[cursor_seed % pool.len()])
    }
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
