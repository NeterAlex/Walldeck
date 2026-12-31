use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{LPARAM, RECT, RPC_E_DISCONNECTED, TRUE};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::UI::Shell::{
    DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DesktopWallpaper,
    IDesktopWallpaper, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
    SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows::core::{BOOL, PCWSTR};

pub use app_domain::{MonitorInfo, MonitorProbeReport, WallpaperFit, WallpaperTarget};

use crate::PlatformError;
use crate::util::{ComApartmentGuard, PwstrGuard, path_to_wide, to_wide, win32_err};

// `windows 0.101.0` exposes `RPC_NT_SERVER_UNAVAILABLE`, not Win32 `RPC_S_SERVER_UNAVAILABLE` (1722).
const HRESULT_RPC_S_SERVER_UNAVAILABLE: i32 = 0x8007_06BAu32 as i32;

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
        .name("walldeck-com-sta".to_string())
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
    /// Spawns a standalone STA worker thread and returns a cloneable client.
    pub fn spawn() -> Result<Self, PlatformError> {
        let (client, _thread) = spawn_sta_worker()?;
        Ok(client)
    }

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
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` has initialized `cbSize` and `hmonitor` is provided by `EnumDisplayMonitors`.
        if unsafe { GetMonitorInfoW(hmonitor, &mut info).as_bool() } {
            // SAFETY: `collect_enum_monitors` passes a valid `&mut Vec<EnumRect>` for the synchronous callback.
            let list = unsafe { &mut *(lparam.0 as *mut Vec<EnumRect>) };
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
    ok.unwrap_or(BOOL(0))
}

fn collect_enum_monitors() -> Vec<EnumRect> {
    let mut list: Vec<EnumRect> = Vec::new();
    let ptr = &mut list as *mut Vec<EnumRect>;
    // SAFETY: `EnumDisplayMonitors` invokes `enum_monitor_cb` synchronously before returning, while `list` is live.
    let ok =
        unsafe { EnumDisplayMonitors(None, None, Some(enum_monitor_cb), LPARAM(ptr as isize)) };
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
        let id = id_pwstr.to_string_lossy();
        if id.is_empty() {
            filtered_ghost_count += 1;
            continue;
        }
        let id_w = to_wide(&id);
        // SAFETY: `id_w` is NUL-terminated and valid for the duration of the call.
        let rect = match unsafe { dw.GetMonitorRECT(PCWSTR(id_w.as_ptr())) } {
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
) -> windows::core::Result<()> {
    let path_w = path_to_wide(path);
    match target {
        WallpaperTarget::All | WallpaperTarget::Span => {
            // SAFETY: `dw` is STA-bound and `path_w` is NUL-terminated.
            unsafe { dw.SetWallpaper(PCWSTR::null(), PCWSTR(path_w.as_ptr())) }?;
        }
        WallpaperTarget::Monitor(id) => {
            let id_w = to_wide(id);
            // SAFETY: `dw` is STA-bound and both `id_w` and `path_w` are NUL-terminated.
            unsafe { dw.SetWallpaper(PCWSTR(id_w.as_ptr()), PCWSTR(path_w.as_ptr())) }?;
        }
    }
    let pos = match target {
        WallpaperTarget::Span => DWPOS_SPAN,
        _ => wallpaper_fit_to_win32(fit),
    };
    // SAFETY: `dw` is a valid STA-bound `IDesktopWallpaper` instance.
    unsafe { dw.SetPosition(pos) }
}

fn sta_thread_main(rx: Receiver<StaRequest>, init_tx: SyncSender<Result<(), PlatformError>>) {
    // SAFETY: Initializes STA COM on this dedicated worker thread.
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if hr.is_err() {
        let _ = init_tx.send(Err(PlatformError::Win32 {
            context: "CoInitializeEx(COINIT_APARTMENTTHREADED)",
            message: format!("HRESULT 0x{:08X}", hr.0),
        }));
        return;
    }
    // Declared strictly before `dw` so `dw` drops before `CoUninitialize()`.
    let _com_guard = ComApartmentGuard;

    let mut dw = match create_desktop_wallpaper() {
        Ok(dw) => dw,
        Err(err) => {
            let _ = init_tx.send(Err(win32_err("CoCreateInstance(IDesktopWallpaper)", err)));
            return;
        }
    };

    let _ = init_tx.send(Ok(()));

    let reconnect = |dw: &mut IDesktopWallpaper| -> Result<(), PlatformError> {
        tracing::warn!("IDesktopWallpaper proxy disconnected; reconnecting after Explorer restart");
        *dw = create_desktop_wallpaper()
            .map_err(|e| win32_err("CoCreateInstance(IDesktopWallpaper reconnect)", e))?;
        Ok(())
    };

    while let Ok(req) = rx.recv() {
        match req {
            StaRequest::ProbeMonitors { reply } => {
                let res = match probe_monitors_sta(&dw) {
                    Ok(report) => Ok(report),
                    Err((_, err)) if is_disconnected_err(&err) => {
                        reconnect(&mut dw).and_then(|()| {
                            probe_monitors_sta(&dw).map_err(|(ctx, e)| win32_err(ctx, e))
                        })
                    }
                    Err((ctx, err)) => Err(win32_err(ctx, err)),
                };
                let _ = reply.send(res);
            }
            StaRequest::SetWallpaper {
                target,
                path,
                fit,
                reply,
            } => {
                let res = match set_wallpaper_once(&dw, &target, &path, fit) {
                    Ok(()) => Ok(()),
                    Err(err) if is_disconnected_err(&err) => reconnect(&mut dw).and_then(|()| {
                        set_wallpaper_once(&dw, &target, &path, fit)
                            .map_err(|e| win32_err("IDesktopWallpaper::SetWallpaper(retry)", e))
                    }),
                    Err(err) => Err(win32_err("IDesktopWallpaper::SetWallpaper", err)),
                };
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
                    let s = guard.to_string_lossy();
                    Ok((!s.is_empty()).then(|| PathBuf::from(s)))
                };
                let res = match get_once(&dw) {
                    Ok(path) => Ok(path),
                    Err(err) if is_disconnected_err(&err) => reconnect(&mut dw).and_then(|()| {
                        get_once(&dw)
                            .map_err(|e| win32_err("IDesktopWallpaper::GetWallpaper(retry)", e))
                    }),
                    Err(err) => Err(win32_err("IDesktopWallpaper::GetWallpaper", err)),
                };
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
