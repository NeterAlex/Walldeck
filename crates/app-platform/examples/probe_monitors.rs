//! Diagnostic CLI to verify Stage 1 STA `IDesktopWallpaper` integration,
//! ghost monitor filtering, fullscreen detection, theme detection, and optional
//! wallpaper switching (`--set <path>`).

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::path::PathBuf;

    use app_platform::{
        DesktopWallpaperHost, WallpaperFit, WallpaperTarget, is_autostart_enabled,
        read_apps_use_light_theme,
    };

    let host = DesktopWallpaperHost::spawn()?;
    let client = host.client();
    let report = client.probe_monitors()?;

    println!("=== Walldeck Stage 1 Platform Probe ===");
    println!("raw device path count : {}", report.raw_device_path_count);
    println!("filtered ghost count  : {}", report.filtered_ghost_count);
    println!("active monitor count  : {}", report.active_monitors.len());
    for m in &report.active_monitors {
        let wp = client
            .get_wallpaper(Some(&m.id))?
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<none>".to_string());
        println!(
            "  [{}] {}x{} ({}, {}, wh={}) origin=({},{}) primary={} id={} wallpaper={wp}",
            m.index,
            m.width,
            m.height,
            m.aspect_label(),
            m.resolution_badge(),
            m.wallhaven_ratio(),
            m.left,
            m.top,
            m.is_primary,
            m.id,
        );
    }

    println!(
        "fullscreen/busy       : {}",
        client.is_user_busy_fullscreen()?
    );
    println!("apps_use_light_theme  : {}", read_apps_use_light_theme());
    println!("autostart_enabled     : {}", is_autostart_enabled());

    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--set") {
        let Some(path_str) = args.get(pos + 1) else {
            return Err("missing path argument after --set".into());
        };
        let path = PathBuf::from(path_str);
        println!("applying wallpaper to all monitors: {}", path.display());
        client.set_wallpaper(WallpaperTarget::All, &path, WallpaperFit::Fill)?;
        println!("done.");
    }

    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("probe_monitors is only supported on Windows.");
}
