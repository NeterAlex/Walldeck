use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::UI::Shell::{
    DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DesktopWallpaper,
    IDesktopWallpaper, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
    SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows::core::{BOOL, PCWSTR, PWSTR};

pub use app_domain::{MonitorInfo, MonitorProbeReport, WallpaperFit, WallpaperTarget};

use crate::PlatformError;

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
    IsUserBusyFullscreen {
        reply: SyncSender<Result<bool, PlatformError>>,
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

impl DesktopWallpaperHost {
    pub fn spawn() -> Result<Self, PlatformError> {
        let (tx, rx) = mpsc::channel();
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<(), PlatformError>>(1);
        let thread = thread::Builder::new()
            .name("walldeck-com-sta".to_string())
            .spawn(move || sta_thread_main(rx, init_tx))?;
        init_rx.recv().map_err(|_| PlatformError::WorkerStopped)??;
        Ok(Self {
            client: DesktopWallpaperClient { tx },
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
        let (tx, rx) = mpsc::channel();
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<(), PlatformError>>(1);
        thread::Builder::new()
            .name("walldeck-com-sta".to_string())
            .spawn(move || sta_thread_main(rx, init_tx))?;
        init_rx.recv().map_err(|_| PlatformError::WorkerStopped)??;
        Ok(Self { tx })
    }

    pub fn probe_monitors(&self) -> Result<MonitorProbeReport, PlatformError> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.tx
            .send(StaRequest::ProbeMonitors { reply })
            .map_err(|_| PlatformError::WorkerStopped)?;
        rx.recv().map_err(|_| PlatformError::WorkerStopped)?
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
        if !path.exists() {
            return Err(PlatformError::FileNotFound(path.display().to_string()));
        }
        let (reply, rx) = mpsc::sync_channel(1);
        self.tx
            .send(StaRequest::SetWallpaper {
                target,
                path: path.to_path_buf(),
                fit,
                reply,
            })
            .map_err(|_| PlatformError::WorkerStopped)?;
        rx.recv().map_err(|_| PlatformError::WorkerStopped)?
    }

    pub fn get_wallpaper(
        &self,
        monitor_id: Option<&str>,
    ) -> Result<Option<PathBuf>, PlatformError> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.tx
            .send(StaRequest::GetWallpaper {
                monitor_id: monitor_id.map(str::to_string),
                reply,
            })
            .map_err(|_| PlatformError::WorkerStopped)?;
        rx.recv().map_err(|_| PlatformError::WorkerStopped)?
    }

    pub fn is_user_busy_fullscreen(&self) -> Result<bool, PlatformError> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.tx
            .send(StaRequest::IsUserBusyFullscreen { reply })
            .map_err(|_| PlatformError::WorkerStopped)?;
        rx.recv().map_err(|_| PlatformError::WorkerStopped)?
    }
}

struct PwstrGuard(PWSTR);

impl PwstrGuard {
    fn to_string_lossy(&self) -> String {
        if self.0.is_null() {
            return String::new();
        }
        unsafe { self.0.to_string().unwrap_or_default() }
    }
}

impl Drop for PwstrGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CoTaskMemFree(Some(self.0.as_ptr() as *const c_void));
            }
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn win32_err(context: &'static str, err: windows::core::Error) -> PlatformError {
    PlatformError::Win32 {
        context,
        message: err.to_string(),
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
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(hmonitor, &mut info).as_bool() } {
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
}

fn collect_enum_monitors() -> Vec<EnumRect> {
    let mut list: Vec<EnumRect> = Vec::new();
    let ptr = &mut list as *mut Vec<EnumRect>;
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(enum_monitor_cb), LPARAM(ptr as isize));
    }
    list
}

fn probe_monitors_sta(dw: &IDesktopWallpaper) -> Result<MonitorProbeReport, PlatformError> {
    let raw_count = unsafe { dw.GetMonitorDevicePathCount() }
        .map_err(|e| win32_err("IDesktopWallpaper::GetMonitorDevicePathCount", e))?;
    let enum_rects = collect_enum_monitors();

    let mut active_monitors = Vec::new();
    let mut filtered_ghost_count = 0u32;

    for i in 0..raw_count {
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
        let rect = match unsafe { dw.GetMonitorRECT(PCWSTR(id_w.as_ptr())) } {
            Ok(r) => r,
            Err(_) => {
                // Disconnected / ghost monitor entries fail GetMonitorRECT.
                filtered_ghost_count += 1;
                continue;
            }
        };
        if rect.right <= rect.left || rect.bottom <= rect.top {
            filtered_ghost_count += 1;
            continue;
        }
        let is_primary = enum_rects.iter().any(|m| {
            m.is_primary
                && m.left == rect.left
                && m.top == rect.top
                && m.right == rect.right
                && m.bottom == rect.bottom
        });
        active_monitors.push(MonitorInfo {
            id,
            index: 0,
            width: (rect.right - rect.left) as u32,
            height: (rect.bottom - rect.top) as u32,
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

fn sta_thread_main(rx: Receiver<StaRequest>, init_tx: SyncSender<Result<(), PlatformError>>) {
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if hr.is_err() {
        let _ = init_tx.send(Err(PlatformError::Win32 {
            context: "CoInitializeEx(COINIT_APARTMENTTHREADED)",
            message: format!("HRESULT 0x{:08X}", hr.0),
        }));
        return;
    }

    let dw_res: windows::core::Result<IDesktopWallpaper> =
        unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) };
    let dw = match dw_res {
        Ok(dw) => dw,
        Err(err) => {
            unsafe { CoUninitialize() };
            let _ = init_tx.send(Err(win32_err("CoCreateInstance(IDesktopWallpaper)", err)));
            return;
        }
    };

    let _ = init_tx.send(Ok(()));

    while let Ok(req) = rx.recv() {
        match req {
            StaRequest::ProbeMonitors { reply } => {
                let _ = reply.send(probe_monitors_sta(&dw));
            }
            StaRequest::SetWallpaper {
                target,
                path,
                fit,
                reply,
            } => {
                let res = (|| -> Result<(), PlatformError> {
                    let path_str = path.to_string_lossy();
                    let path_w = to_wide(&path_str);
                    let pos = match target {
                        WallpaperTarget::Span => DWPOS_SPAN,
                        _ => wallpaper_fit_to_win32(fit),
                    };
                    unsafe { dw.SetPosition(pos) }
                        .map_err(|e| win32_err("IDesktopWallpaper::SetPosition", e))?;
                    match target {
                        WallpaperTarget::All | WallpaperTarget::Span => {
                            unsafe { dw.SetWallpaper(PCWSTR::null(), PCWSTR(path_w.as_ptr())) }
                                .map_err(|e| {
                                    win32_err("IDesktopWallpaper::SetWallpaper(all)", e)
                                })?;
                        }
                        WallpaperTarget::Monitor(id) => {
                            let id_w = to_wide(&id);
                            unsafe {
                                dw.SetWallpaper(PCWSTR(id_w.as_ptr()), PCWSTR(path_w.as_ptr()))
                            }
                            .map_err(|e| {
                                win32_err("IDesktopWallpaper::SetWallpaper(monitor)", e)
                            })?;
                        }
                    }
                    Ok(())
                })();
                let _ = reply.send(res);
            }
            StaRequest::GetWallpaper { monitor_id, reply } => {
                let res = (|| -> Result<Option<PathBuf>, PlatformError> {
                    let id_w = monitor_id.as_deref().map(to_wide);
                    let id_ptr = id_w
                        .as_deref()
                        .map_or(PCWSTR::null(), |buf| PCWSTR(buf.as_ptr()));
                    let path_pwstr = unsafe { dw.GetWallpaper(id_ptr) }
                        .map_err(|e| win32_err("IDesktopWallpaper::GetWallpaper", e))?;
                    let guard = PwstrGuard(path_pwstr);
                    let s = guard.to_string_lossy();
                    if s.is_empty() {
                        Ok(None)
                    } else {
                        Ok(Some(PathBuf::from(s)))
                    }
                })();
                let _ = reply.send(res);
            }
            StaRequest::IsUserBusyFullscreen { reply } => {
                let res = unsafe { SHQueryUserNotificationState() }
                    .map(|state| {
                        state == QUNS_RUNNING_D3D_FULL_SCREEN
                            || state == QUNS_BUSY
                            || state == QUNS_PRESENTATION_MODE
                    })
                    .map_err(|e| win32_err("SHQueryUserNotificationState", e));
                let _ = reply.send(res);
            }
            StaRequest::Shutdown => break,
        }
    }

    // Ensure COM interface is released strictly before CoUninitialize().
    drop(dw);
    unsafe { CoUninitialize() };
}

#[cfg(test)]
mod tests {
    use app_domain::{aspect_label_for, resolution_badge_for, wallhaven_ratio_for};

    #[test]
    fn classifies_aspects_and_resolution_badges() {
        assert_eq!(aspect_label_for(3840, 2160), "16:9");
        assert_eq!(wallhaven_ratio_for(3840, 2160), "16x9");
        assert_eq!(resolution_badge_for(3840, 2160), "4K");

        assert_eq!(aspect_label_for(3440, 1440), "21:9");
        assert_eq!(wallhaven_ratio_for(3440, 1440), "21x9");
        assert_eq!(resolution_badge_for(3440, 1440), "UWQHD");

        assert_eq!(aspect_label_for(2560, 1600), "16:10");
        assert_eq!(resolution_badge_for(2560, 1440), "2K");
        assert_eq!(resolution_badge_for(1920, 1080), "1080P");
        assert_eq!(aspect_label_for(1080, 1920), "9:16");
    }
}
