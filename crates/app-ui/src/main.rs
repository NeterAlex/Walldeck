#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use app_platform::SingleInstanceGuard;
use app_store::{AppPaths, init_logging};

fn main() {
    let _instance_guard = match SingleInstanceGuard::acquire() {
        Ok(Some(guard)) => guard,
        Ok(None) => {
            // Another instance is already running; wake-up signal has been posted.
            return;
        }
        Err(err) => {
            eprintln!("Single-instance check failed: {err}");
            return;
        }
    };

    let paths = match AppPaths::from_env() {
        Ok(paths) => paths,
        Err(err) => {
            eprintln!("Failed to resolve Windows user directories: {err}");
            return;
        }
    };

    if let Err(err) = paths.ensure_dirs() {
        eprintln!("Failed to initialize data directories: {err}");
        return;
    }

    if let Err(err) = init_logging(&paths.logs_dir) {
        eprintln!("Failed to initialize rolling logger: {err}");
    }

    tracing::info!(
        roaming = %paths.roaming_dir.display(),
        local = %paths.local_dir.display(),
        "Walldeck starting"
    );

    if let Err(err) = app_ui::run(paths) {
        tracing::error!(error = %err, "Walldeck terminated with error");
    }
}
