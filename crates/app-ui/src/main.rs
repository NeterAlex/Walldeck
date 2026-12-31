#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

use app_platform::{SingleInstanceGuard, show_error_dialog};
use app_store::{AppPaths, init_logging};

fn report_fatal_startup(message: &str) {
    eprintln!("{message}");
    if !cfg!(debug_assertions) {
        show_error_dialog("Walldeck 启动失败", message);
    }
}

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "unknown".to_string());
        tracing::error!(location = %location, panic = %info, "Walldeck panicked");
        default_hook(info);
    }));
}

fn main() -> ExitCode {
    let _instance_guard = match SingleInstanceGuard::acquire() {
        Ok(Some(guard)) => guard,
        Ok(None) => {
            // Another instance is already running; wake-up signal has been posted.
            return ExitCode::SUCCESS;
        }
        Err(err) => {
            report_fatal_startup(&format!("单实例检查失败：{err}"));
            return ExitCode::FAILURE;
        }
    };

    let paths = match AppPaths::from_env() {
        Ok(paths) => paths,
        Err(err) => {
            report_fatal_startup(&format!("无法解析 Windows 用户目录：{err}"));
            return ExitCode::FAILURE;
        }
    };

    if let Err(err) = paths.ensure_dirs() {
        report_fatal_startup(&format!("初始化数据目录失败：{err}"));
        return ExitCode::FAILURE;
    }

    if let Err(err) = init_logging(&paths.logs_dir) {
        eprintln!("Failed to initialize rolling logger: {err}");
    }
    install_panic_hook();

    tracing::info!(
        roaming = %paths.roaming_dir.display(),
        local = %paths.local_dir.display(),
        "Walldeck starting"
    );

    if let Err(err) = app_ui::run(paths) {
        tracing::error!(error = %err, "Walldeck terminated with error");
        if !cfg!(debug_assertions) {
            show_error_dialog("Walldeck 启动失败", &format!("程序运行异常退出：{err}"));
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
