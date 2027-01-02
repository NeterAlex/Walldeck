use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{LPARAM, RECT, RPC_E_DISCONNECTED, TRUE};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::Shell::{
    DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DesktopWallpaper,
    IDesktopWallpaper, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
    SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows::core::{BOOL, PCWSTR};

use app_domain::{MonitorInfo, MonitorProbeReport, WallpaperFit, WallpaperTarget};

use crate::PlatformError;
use crate::util::{ComApartmentGuard, PwstrGuard, path_to_wide, to_wide, win32_err};

// `windows 0.101.0` exposes `RPC_NT_SERVER_UNAVAILABLE`, not Win32 `RPC_S_SERVER_UNAVAILABLE` (1722).
const HRESULT_RPC_S_SERVER_UNAVAILABLE: i32 = 0x8007_06BAu32.cast_signed();

fn is_disconnected_err(err: &windows::core::Error) -> bool {
    let code = err.code().0;
    code == RPC_E_DISCONNECTED.0 || code == HRESULT_RPC_S_SERVER_UNAVAILABLE
}

fn wallpaper_fit_to_win32(fit: WallpaperFit) -> DESKTOP_WALLPAPER_POSITION {
    match fit {
        WallpaperFit::Fill => DWPOS_FILL,
        WallpaperFit::Fit => DWPOS_FIT,
        WallpaperFit::Center => DWPOS_CENTER,
        WallpaperFit::Span => DWPOS_SPAN,
    }
}

enum StaRequest {
    ProbeMonitors {
        reply: SyncSender<Result<MonitorProbeReport, PlatformError>>,
    },
    SetWallpaper {
        target: WallpaperTarget,
        path: PathBuf,
        fit: WallpaperFit,
        reply: SyncSender<Result<(), PlatformError>>,
    },
    GetWallpaper {
        monitor_id: Option<String>,
        reply: SyncSender<Result<Option<PathBuf>, PlatformError>>,
    },
    Shutdown,
}

/// Thread-safe handle to the dedicated COM STA worker thread owning `IDesktopWallpaper`.
#[derive(Clone)]
pub struct DesktopWallpaperClient {
    tx: Sender<StaRequest>,
}

/// Owning handle that gracefully stops the STA worker thread on drop.
pub struct DesktopWallpaperHost {
    client: DesktopWallpaperClient,
    thread: Option<JoinHandle<()>>,
}

fn spawn_sta_worker() -> Result<(DesktopWallpaperClient, JoinHandle<()>), PlatformError> {
    let (tx, rx) = mpsc::channel();
    let (init_tx, init_rx) = mpsc::sync_channel::<Result<(), PlatformError>>(1);
    let thread = thread::Builder::new()
        .name("walldeck-com-sta".into())
        .spawn(move || sta_thread_main(rx, init_tx))?;
    init_rx.recv().map_err(|_| PlatformError::WorkerStopped)??;
    Ok((DesktopWallpaperClient { tx }, thread))
}

impl DesktopWallpaperHost {
    pub fn spawn() -> Result<Self, PlatformError> {
        let (client, thread) = spawn_sta_worker()?;
        Ok(Self {
            client,
            thread: Some(thread),
        })
    }

    pub fn client(&self) -> DesktopWallpaperClient {
        self.client.clone()
    }
}

impl Drop for DesktopWallpaperHost {
    fn drop(&mut self) {
        let _ = self.client.tx.send(StaRequest::Shutdown);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl DesktopWallpaperClient {
    fn rpc<R>(
        &self,
        make_request: impl FnOnce(SyncSender<Result<R, PlatformError>>) -> StaRequest,
    ) -> Result<R, PlatformError> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.tx
            .send(make_request(reply))
            .map_err(|_| PlatformError::WorkerStopped)?;
        rx.recv().map_err(|_| PlatformError::WorkerStopped)?
    }

    pub fn probe_monitors(&self) -> Result<MonitorProbeReport, PlatformError> {
        self.rpc(|reply| StaRequest::ProbeMonitors { reply })
    }

    pub fn list_active_monitors(&self) -> Result<Vec<MonitorInfo>, PlatformError> {
        Ok(self.probe_monitors()?.active_monitors)
    }

    pub fn set_wallpaper(
        &self,
        target: WallpaperTarget,
        path: &Path,
        fit: WallpaperFit,
    ) -> Result<(), PlatformError> {
        if !path.is_file() {
            return Err(PlatformError::FileNotFound(path.display().to_string()));
        }
        let abs = std::path::absolute(path)?;
        self.rpc(|reply| StaRequest::SetWallpaper {
            target,
            path: abs,
            fit,
            reply,
        })
    }

    pub fn get_wallpaper(
        &self,
        monitor_id: Option<&str>,
    ) -> Result<Option<PathBuf>, PlatformError> {
        let monitor_id = monitor_id.map(str::to_string);
        self.rpc(|reply| StaRequest::GetWallpaper { monitor_id, reply })
    }

    /// Queries Windows fullscreen/presentation state directly on the calling thread so
    /// slow `IDesktopWallpaper` calls on the STA thread do not block auto-rotation checks.
    pub fn is_user_busy_fullscreen(&self) -> Result<bool, PlatformError> {
        // SAFETY: `SHQueryUserNotificationState` is thread-safe and does not require `IDesktopWallpaper`.
        unsafe { SHQueryUserNotificationState() }
            .map(|state| {
                state == QUNS_RUNNING_D3D_FULL_SCREEN
                    || state == QUNS_BUSY
                    || state == QUNS_PRESENTATION_MODE
            })
            .map_err(|e| win32_err("SHQueryUserNotificationState", e))
    }
}

struct EnumRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    is_primary: bool,
}

unsafe extern "system" fn enum_monitor_cb(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _lprc: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    // Note: Release builds use `panic = "abort"`, so `catch_unwind` only guards debug/test builds;
    // in release mode `install_panic_hook()` logs the panic before aborting.
    let ok = catch_unwind(AssertUnwindSafe(|| {
        let mut info = MONITORINFO {
            cbSize: u32::try_from(size_of::<MONITORINFO>()).expect("MONITORINFO fits in u32"),
            ..Default::default()
        };
        // SAFETY: `info` has initialized `cbSize` and `hmonitor` is provided by `EnumDisplayMonitors`.
        if unsafe { GetMonitorInfoW(hmonitor, &mut info).as_bool() } {
            let list_ptr: *mut Vec<EnumRect> =
                std::ptr::with_exposed_provenance_mut(lparam.0.cast_unsigned());
            if list_ptr.is_null() || !list_ptr.is_aligned() {
                tracing::error!("enum_monitor_cb received null or misaligned list pointer");
                return BOOL(0);
            }
            // SAFETY: `collect_enum_monitors` exposes a valid `&mut Vec<EnumRect>` for the synchronous callback.
            let list = unsafe { &mut *list_ptr };
            list.push(EnumRect {
                left: info.rcMonitor.left,
                top: info.rcMonitor.top,
                right: info.rcMonitor.right,
                bottom: info.rcMonitor.bottom,
                is_primary: (info.dwFlags & MONITORINFOF_PRIMARY) != 0,
            });
        }
        TRUE
    }));
    ok.unwrap_or_else(|_| {
        tracing::error!("panic caught inside enum_monitor_cb");
        BOOL(0)
    })
}

fn collect_enum_monitors() -> Vec<EnumRect> {
    let mut list: Vec<EnumRect> = Vec::new();
    let ptr: *mut Vec<EnumRect> = &mut list;
    let lparam_val = ptr.expose_provenance().cast_signed();
    // SAFETY: `EnumDisplayMonitors` invokes `enum_monitor_cb` synchronously before returning, while `list` is live.
    let ok = unsafe { EnumDisplayMonitors(None, None, Some(enum_monitor_cb), LPARAM(lparam_val)) };
    if !ok.as_bool() {
        tracing::debug!("EnumDisplayMonitors returned FALSE");
    }
    list
}

fn probe_monitors_sta(
    dw: &IDesktopWallpaper,
) -> Result<MonitorProbeReport, (&'static str, windows::core::Error)> {
    // SAFETY: `dw` is a valid STA-bound `IDesktopWallpaper` instance on its owning thread.
    let raw_count = unsafe { dw.GetMonitorDevicePathCount() }
        .map_err(|err| ("IDesktopWallpaper::GetMonitorDevicePathCount", err))?;
    let enum_rects = collect_enum_monitors();

    let mut active_monitors = Vec::new();
    let mut filtered_ghost_count = 0u32;
    let mut primary_assigned = false;

    for i in 0..raw_count {
        // SAFETY: `dw` is valid on this STA thread and `i < raw_count`.
        let id_pwstr = match unsafe { dw.GetMonitorDevicePathAt(i) } {
            Ok(p) => PwstrGuard(p),
            Err(err) => {
                tracing::debug!(index = i, error = %err, "skipping unreadable monitor path");
                filtered_ghost_count += 1;
                continue;
            }
        };
        if id_pwstr.0.is_null() {
            filtered_ghost_count += 1;
            continue;
        }
        // SAFETY: `id_pwstr.0` is non-null and points to a NUL-terminated UTF-16 buffer owned by `id_pwstr`.
        let rect = match unsafe { dw.GetMonitorRECT(PCWSTR(id_pwstr.0.as_ptr().cast_const())) } {
            Ok(r) => r,
            Err(err) => {
                // Disconnected / ghost monitor entries fail GetMonitorRECT.
                tracing::debug!(index = i, error = %err, "skipping disconnected monitor entry");
                filtered_ghost_count += 1;
                continue;
            }
        };
        if rect.right <= rect.left || rect.bottom <= rect.top {
            filtered_ghost_count += 1;
            continue;
        }
        let id = id_pwstr.to_string_lossy();
        if id.is_empty() {
            filtered_ghost_count += 1;
            continue;
        }
        let is_primary = !primary_assigned
            && enum_rects.iter().any(|m| {
                m.is_primary
                    && m.left == rect.left
                    && m.top == rect.top
                    && m.right == rect.right
                    && m.bottom == rect.bottom
            });
        if is_primary {
            primary_assigned = true;
        }
        active_monitors.push(MonitorInfo {
            id,
            index: 0,
            width: rect.right.abs_diff(rect.left),
            height: rect.bottom.abs_diff(rect.top),
            left: rect.left,
            top: rect.top,
            is_primary,
        });
    }

    // Fallback primary detection if exact rect match did not trigger.
    if !active_monitors.is_empty() && !active_monitors.iter().any(|m| m.is_primary) {
        if let Some(m) = active_monitors
            .iter_mut()
            .find(|m| m.left == 0 && m.top == 0)
        {
            m.is_primary = true;
        } else {
            active_monitors[0].is_primary = true;
        }
    }

    // Sort primary first, then spatial order.
    active_monitors.sort_by_key(|m| (!m.is_primary, m.left, m.top));
    for (idx, m) in active_monitors.iter_mut().enumerate() {
        m.index = idx + 1;
    }

    Ok(MonitorProbeReport {
        raw_device_path_count: raw_count,
        filtered_ghost_count,
        active_monitors,
    })
}

fn create_desktop_wallpaper() -> windows::core::Result<IDesktopWallpaper> {
    // SAFETY: STA COM is initialized on the worker thread and `ComApartmentGuard` drops after `dw`.
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
}

fn set_wallpaper_once(
    dw: &IDesktopWallpaper,
    target: &WallpaperTarget,
    path: &Path,
    fit: WallpaperFit,
) -> Result<(), (&'static str, windows::core::Error)> {
    let path_w = path_to_wide(path);
    match target {
        WallpaperTarget::All | WallpaperTarget::Span => {
            // SAFETY: `dw` is STA-bound and `path_w` is NUL-terminated.
            unsafe { dw.SetWallpaper(PCWSTR::null(), PCWSTR(path_w.as_ptr())) }
                .map_err(|e| ("IDesktopWallpaper::SetWallpaper", e))?;
        }
        WallpaperTarget::Monitor(id) => {
            let id_w = to_wide(id);
            // SAFETY: `dw` is STA-bound and both `id_w` and `path_w` are NUL-terminated.
            unsafe { dw.SetWallpaper(PCWSTR(id_w.as_ptr()), PCWSTR(path_w.as_ptr())) }
                .map_err(|e| ("IDesktopWallpaper::SetWallpaper", e))?;
        }
    }
    let pos = match target {
        WallpaperTarget::Span => DWPOS_SPAN,
        _ => wallpaper_fit_to_win32(fit),
    };
    // SAFETY: `dw` is a valid STA-bound `IDesktopWallpaper` instance.
    unsafe { dw.SetPosition(pos) }.map_err(|e| ("IDesktopWallpaper::SetPosition", e))
}

fn run_with_reconnect<T>(
    dw: &mut IDesktopWallpaper,
    mut op: impl FnMut(&IDesktopWallpaper) -> Result<T, (&'static str, windows::core::Error)>,
    retry_ctx: Option<&'static str>,
) -> Result<T, PlatformError> {
    match op(dw) {
        Ok(val) => Ok(val),
        Err((_, err)) if is_disconnected_err(&err) => {
            tracing::warn!(
                "IDesktopWallpaper proxy disconnected; reconnecting after Explorer restart"
            );
            *dw = create_desktop_wallpaper()
                .map_err(|e| win32_err("CoCreateInstance(IDesktopWallpaper reconnect)", e))?;
            op(dw).map_err(|(ctx, e)| win32_err(retry_ctx.unwrap_or(ctx), e))
        }
        Err((ctx, err)) => Err(win32_err(ctx, err)),
    }
}

fn sta_thread_main(rx: Receiver<StaRequest>, init_tx: SyncSender<Result<(), PlatformError>>) {
    // Declared strictly before `dw` so `dw` drops before `CoUninitialize()`.
    let _com_guard = match ComApartmentGuard::init_sta("CoInitializeEx(COINIT_APARTMENTTHREADED)") {
        Ok(guard) => guard,
        Err(err) => {
            let _ = init_tx.send(Err(err));
            return;
        }
    };

    let mut dw = match create_desktop_wallpaper() {
        Ok(dw) => dw,
        Err(err) => {
            let _ = init_tx.send(Err(win32_err("CoCreateInstance(IDesktopWallpaper)", err)));
            return;
        }
    };

    let _ = init_tx.send(Ok(()));

    while let Ok(req) = rx.recv() {
        match req {
            StaRequest::ProbeMonitors { reply } => {
                let res = run_with_reconnect(&mut dw, probe_monitors_sta, None);
                let _ = reply.send(res);
            }
            StaRequest::SetWallpaper {
                target,
                path,
                fit,
                reply,
            } => {
                let res = run_with_reconnect(
                    &mut dw,
                    |dw| set_wallpaper_once(dw, &target, &path, fit),
                    None,
                );
                let _ = reply.send(res);
            }
            StaRequest::GetWallpaper { monitor_id, reply } => {
                let get_once = |dw: &IDesktopWallpaper| -> windows::core::Result<Option<PathBuf>> {
                    let id_w = monitor_id.as_deref().map(to_wide);
                    let id_ptr = id_w
                        .as_deref()
                        .map_or(PCWSTR::null(), |buf| PCWSTR(buf.as_ptr()));
                    // SAFETY: `dw` is STA-bound and `id_ptr` is either null or NUL-terminated.
                    let path_pwstr = unsafe { dw.GetWallpaper(id_ptr) }?;
                    let guard = PwstrGuard(path_pwstr);
                    Ok(guard.to_path_buf())
                };
                let res = run_with_reconnect(
                    &mut dw,
                    |dw| get_once(dw).map_err(|e| ("IDesktopWallpaper::GetWallpaper", e)),
                    Some("IDesktopWallpaper::GetWallpaper(retry)"),
                );
                let _ = reply.send(res);
            }
            StaRequest::Shutdown => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallpaper_fit_maps_all_modes_to_win32_positions() {
        assert_eq!(wallpaper_fit_to_win32(WallpaperFit::Fill), DWPOS_FILL);
        assert_eq!(wallpaper_fit_to_win32(WallpaperFit::Fit), DWPOS_FIT);
        assert_eq!(wallpaper_fit_to_win32(WallpaperFit::Center), DWPOS_CENTER);
        assert_eq!(wallpaper_fit_to_win32(WallpaperFit::Span), DWPOS_SPAN);
    }
}
