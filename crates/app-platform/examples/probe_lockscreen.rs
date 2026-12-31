//! Diagnostic CLI to verify WinRT `LockScreen` integration, Group Policy
//! locks, Spotlight status, and optional lock screen update (`--set <path>`).

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::path::PathBuf;

    use app_platform::{
        is_lock_screen_policy_blocked, is_lock_screen_spotlight_enabled,
        read_lock_screen_original_uri, set_lock_screen_image,
    };

    println!("=== Walldeck Lock Screen Platform Probe ===");
    println!("arch                  : {}", std::env::consts::ARCH);
    println!(
        "policy_blocked        : {}",
        is_lock_screen_policy_blocked()
    );
    println!(
        "spotlight_enabled     : {}",
        is_lock_screen_spotlight_enabled()
    );
    match read_lock_screen_original_uri() {
        Ok(uri) => println!(
            "original_image_uri    : {}",
            uri.as_deref().unwrap_or("<none>")
        ),
        Err(err) => println!("original_image_uri    : <error: {err}>"),
    }

    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--set") {
        let Some(path_str) = args.get(pos + 1) else {
            return Err("missing path argument after --set".into());
        };
        let path = PathBuf::from(path_str);
        println!("applying lock screen  : {}", path.display());
        let outcome = set_lock_screen_image(&path)?;
        println!("done (disabled_spotlight={}).", outcome.disabled_spotlight);
    }

    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("probe_lockscreen is only supported on Windows.");
}
