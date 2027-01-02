use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

/// Minimal inline SVG asset source (replaces `gpui-kit`'s full Lucide bundle).
#[derive(Clone, Copy, Debug, Default)]
pub struct WalldeckAssets;

const ASSETS: &[(&str, &[u8])] = &[
    (
        "brand/walldeck-32.png",
        include_bytes!("../../../assets/walldeck-32.png"),
    ),
    (
        "icons/ban.svg",
        include_bytes!("../../../assets/icons/ban.svg"),
    ),
    (
        "icons/camera.svg",
        include_bytes!("../../../assets/icons/camera.svg"),
    ),
    (
        "icons/check.svg",
        include_bytes!("../../../assets/icons/check.svg"),
    ),
    (
        "icons/chevron-down.svg",
        include_bytes!("../../../assets/icons/chevron-down.svg"),
    ),
    (
        "icons/chevron-left.svg",
        include_bytes!("../../../assets/icons/chevron-left.svg"),
    ),
    (
        "icons/chevron-right.svg",
        include_bytes!("../../../assets/icons/chevron-right.svg"),
    ),
    (
        "icons/chevron-up.svg",
        include_bytes!("../../../assets/icons/chevron-up.svg"),
    ),
    (
        "icons/clock.svg",
        include_bytes!("../../../assets/icons/clock.svg"),
    ),
    (
        "icons/code.svg",
        include_bytes!("../../../assets/icons/code.svg"),
    ),
    (
        "icons/compass.svg",
        include_bytes!("../../../assets/icons/compass.svg"),
    ),
    (
        "icons/download.svg",
        include_bytes!("../../../assets/icons/download.svg"),
    ),
    (
        "icons/ellipsis.svg",
        include_bytes!("../../../assets/icons/ellipsis.svg"),
    ),
    (
        "icons/external-link.svg",
        include_bytes!("../../../assets/icons/external-link.svg"),
    ),
    (
        "icons/eye-off.svg",
        include_bytes!("../../../assets/icons/eye-off.svg"),
    ),
    (
        "icons/eye.svg",
        include_bytes!("../../../assets/icons/eye.svg"),
    ),
    (
        "icons/folder-open.svg",
        include_bytes!("../../../assets/icons/folder-open.svg"),
    ),
    (
        "icons/folder.svg",
        include_bytes!("../../../assets/icons/folder.svg"),
    ),
    (
        "icons/globe.svg",
        include_bytes!("../../../assets/icons/globe.svg"),
    ),
    (
        "icons/hard-drive.svg",
        include_bytes!("../../../assets/icons/hard-drive.svg"),
    ),
    (
        "icons/heart.svg",
        include_bytes!("../../../assets/icons/heart.svg"),
    ),
    (
        "icons/image.svg",
        include_bytes!("../../../assets/icons/image.svg"),
    ),
    (
        "icons/images.svg",
        include_bytes!("../../../assets/icons/images.svg"),
    ),
    (
        "icons/info.svg",
        include_bytes!("../../../assets/icons/info.svg"),
    ),
    (
        "icons/keyboard.svg",
        include_bytes!("../../../assets/icons/keyboard.svg"),
    ),
    (
        "icons/loader.svg",
        include_bytes!("../../../assets/icons/loader.svg"),
    ),
    (
        "icons/lock.svg",
        include_bytes!("../../../assets/icons/lock.svg"),
    ),
    (
        "icons/minus.svg",
        include_bytes!("../../../assets/icons/minus.svg"),
    ),
    (
        "icons/monitor.svg",
        include_bytes!("../../../assets/icons/monitor.svg"),
    ),
    (
        "icons/moon.svg",
        include_bytes!("../../../assets/icons/moon.svg"),
    ),
    (
        "icons/palette.svg",
        include_bytes!("../../../assets/icons/palette.svg"),
    ),
    (
        "icons/panel-left.svg",
        include_bytes!("../../../assets/icons/panel-left.svg"),
    ),
    (
        "icons/pause.svg",
        include_bytes!("../../../assets/icons/pause.svg"),
    ),
    (
        "icons/play.svg",
        include_bytes!("../../../assets/icons/play.svg"),
    ),
    (
        "icons/plus.svg",
        include_bytes!("../../../assets/icons/plus.svg"),
    ),
    (
        "icons/refresh-cw.svg",
        include_bytes!("../../../assets/icons/refresh-cw.svg"),
    ),
    (
        "icons/search.svg",
        include_bytes!("../../../assets/icons/search.svg"),
    ),
    (
        "icons/settings.svg",
        include_bytes!("../../../assets/icons/settings.svg"),
    ),
    (
        "icons/skip-back.svg",
        include_bytes!("../../../assets/icons/skip-back.svg"),
    ),
    (
        "icons/skip-forward.svg",
        include_bytes!("../../../assets/icons/skip-forward.svg"),
    ),
    (
        "icons/sliders.svg",
        include_bytes!("../../../assets/icons/sliders.svg"),
    ),
    (
        "icons/sparkles.svg",
        include_bytes!("../../../assets/icons/sparkles.svg"),
    ),
    (
        "icons/star-fill.svg",
        include_bytes!("../../../assets/icons/star-fill.svg"),
    ),
    (
        "icons/star.svg",
        include_bytes!("../../../assets/icons/star.svg"),
    ),
    (
        "icons/sun.svg",
        include_bytes!("../../../assets/icons/sun.svg"),
    ),
    (
        "icons/trash.svg",
        include_bytes!("../../../assets/icons/trash.svg"),
    ),
    (
        "icons/triangle-alert.svg",
        include_bytes!("../../../assets/icons/triangle-alert.svg"),
    ),
    (
        "icons/window-close.svg",
        include_bytes!("../../../assets/icons/window-close.svg"),
    ),
    (
        "icons/window-maximize.svg",
        include_bytes!("../../../assets/icons/window-maximize.svg"),
    ),
    (
        "icons/window-minimize.svg",
        include_bytes!("../../../assets/icons/window-minimize.svg"),
    ),
    (
        "icons/window-restore.svg",
        include_bytes!("../../../assets/icons/window-restore.svg"),
    ),
    ("icons/x.svg", include_bytes!("../../../assets/icons/x.svg")),
];

impl AssetSource for WalldeckAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Ok(idx) = ASSETS.binary_search_by_key(&path, |(key, _)| *key) {
            return Ok(Some(Cow::Borrowed(ASSETS[idx].1)));
        }
        Ok(None)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let start = ASSETS.partition_point(|(key, _)| *key < path);
        Ok(ASSETS[start..]
            .iter()
            .take_while(|(key, _)| key.starts_with(path))
            .map(|(key, _)| SharedString::from(*key))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::ASSETS;

    #[test]
    fn assets_are_strictly_sorted() {
        for pair in ASSETS.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "ASSETS out of order: {:?} >= {:?}",
                pair[0].0,
                pair[1].0
            );
        }
    }
}
