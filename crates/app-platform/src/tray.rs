use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetCursorPos, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, HICON, HMENU, IDI_APPLICATION,
    LR_DEFAULTCOLOR, LoadIconW, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON,
    SetForegroundWindow, SetWindowLongPtrW, TPM_BOTTOMALIGN, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_CONTEXTMENU,
    WM_DESTROY, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NCCREATE, WM_NULL, WM_RBUTTONUP,
    WNDCLASSEXW, WS_POPUP,
};
use windows::core::PCWSTR;

use crate::PlatformError;
use crate::instance::{TRAY_WINDOW_CLASS_NAME, registered_wake_message};
use crate::util::{to_wide, win32_err};

const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
const WM_TRAY_UPDATE_TIP: u32 = WM_APP + 2;
const WM_TRAY_UPDATE_HOTKEYS: u32 = WM_APP + 3;
const WM_TRAY_SHUTDOWN: u32 = WM_APP + 4;

const CMD_OPEN_WINDOW: u32 = 1001;
const CMD_NEXT_WALLPAPER: u32 = 1002;
const CMD_PREV_WALLPAPER: u32 = 1003;
const CMD_TOGGLE_FAVORITE: u32 = 1004;
const CMD_BLACKLIST_NEXT: u32 = 1005;
const CMD_TOGGLE_PAUSE: u32 = 1006;
const CMD_QUIT: u32 = 1007;
const CMD_SET_LOCK_SCREEN: u32 = 1008;

const HOTKEY_NEXT: i32 = 1;
const HOTKEY_PREV: i32 = 2;
const HOTKEY_LOCK_SCREEN: i32 = 3;
const HOTKEY_FAVORITE: i32 = 4;

const GLOBAL_HOTKEYS: &[(i32, u32, &str, TrayEvent)] = &[
    (
        HOTKEY_NEXT,
        b'N' as u32,
        "Ctrl+Alt+Shift+N",
        TrayEvent::NextWallpaper,
    ),
    (
        HOTKEY_PREV,
        b'P' as u32,
        "Ctrl+Alt+Shift+P",
        TrayEvent::PrevWallpaper,
    ),
    (
        HOTKEY_LOCK_SCREEN,
        b'L' as u32,
        "Ctrl+Alt+Shift+L",
        TrayEvent::SetCurrentAsLockScreen,
    ),
    (
        HOTKEY_FAVORITE,
        b'F' as u32,
        "Ctrl+Alt+Shift+F",
        TrayEvent::ToggleFavorite,
    ),
];

/// Returns human-readable labels for the hotkeys whose bit is set in `mask`.
pub fn hotkey_conflict_labels(mask: u8) -> Vec<&'static str> {
    GLOBAL_HOTKEYS
        .iter()
        .enumerate()
        .filter_map(|(idx, (_, _, label, _))| ((mask & (1u8 << idx)) != 0).then_some(*label))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    ShowWindow,
    NextWallpaper,
    PrevWallpaper,
    ToggleFavorite,
    SetCurrentAsLockScreen,
    BlacklistAndNext,
    TogglePause,
    HotkeyConflicts(u8),
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuState {
    pub paused: bool,
    pub current_favorited: bool,
    pub has_prev: bool,
    pub has_current: bool,
    pub hotkeys_enabled: bool,
    pub tooltip: String,
}

impl Default for TrayMenuState {
    fn default() -> Self {
        Self {
            paused: false,
            current_favorited: false,
            has_prev: false,
            has_current: false,
            hotkeys_enabled: false,
            tooltip: "Walldeck".to_string(),
        }
    }
}

pub struct TrayHandle {
    hwnd_raw: isize,
    alive: Arc<AtomicBool>,
    state: Arc<Mutex<TrayMenuState>>,
    thread: Option<JoinHandle<()>>,
}

impl TrayHandle {
    /// Spawns a dedicated Win32 tray message-loop thread with a hidden top-level
    /// (`WS_POPUP`) window so `TaskbarCreated` broadcasts re-register the icon
    /// if `explorer.exe` restarts.
    pub fn spawn(
        icon_bytes: Option<Vec<u8>>,
        on_event: impl Fn(TrayEvent) + Send + 'static,
    ) -> Result<Self, PlatformError> {
        let state = Arc::new(Mutex::new(TrayMenuState::default()));
        let state_clone = state.clone();
        let alive = Arc::new(AtomicBool::new(false));
        let alive_clone = alive.clone();
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<isize, PlatformError>>(1);
        let on_event: Box<dyn Fn(TrayEvent) + Send> = Box::new(on_event);

        let thread = thread::Builder::new()
            .name("walldeck-tray".to_string())
            .spawn(move || {
                tray_thread_main(icon_bytes, state_clone, alive_clone, on_event, init_tx);
            })?;

        let hwnd_raw = init_rx.recv().map_err(|_| PlatformError::WorkerStopped)??;
        Ok(Self {
            hwnd_raw,
            alive,
            state,
            thread: Some(thread),
        })
    }

    pub fn update_state(&self, new_state: TrayMenuState) {
        let (hotkeys_changed, tip_changed) = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let hk = guard.hotkeys_enabled != new_state.hotkeys_enabled;
            let tip = guard.tooltip != new_state.tooltip;
            *guard = new_state;
            (hk, tip)
        };
        if !self.alive.load(Ordering::Acquire) {
            return;
        }
        let hwnd = HWND(self.hwnd_raw as *mut _);
        // SAFETY: Posting custom `WM_APP` messages to a live HWND is thread-safe.
        unsafe {
            if tip_changed {
                let _ = PostMessageW(Some(hwnd), WM_TRAY_UPDATE_TIP, WPARAM(0), LPARAM(0));
            }
            if hotkeys_changed {
                let _ = PostMessageW(Some(hwnd), WM_TRAY_UPDATE_HOTKEYS, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for TrayHandle {
    fn drop(&mut self) {
        let posted = if self.alive.load(Ordering::Acquire) {
            let hwnd = HWND(self.hwnd_raw as *mut _);
            // SAFETY: Posting `WM_TRAY_SHUTDOWN` to the tray thread's HWND is thread-safe.
            match unsafe { PostMessageW(Some(hwnd), WM_TRAY_SHUTDOWN, WPARAM(0), LPARAM(0)) } {
                Ok(()) => true,
                Err(err) => {
                    tracing::warn!(error = %err, "failed to post WM_TRAY_SHUTDOWN; skipping blocking join");
                    false
                }
            }
        } else {
            false
        };
        if posted
            && let Some(handle) = self.thread.take()
            && handle.thread().id() != thread::current().id()
        {
            let _ = handle.join();
        }
    }
}

struct OwnedIcon {
    icon: HICON,
    owned: bool,
}

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: `self.icon` was created via `CreateIconFromResourceEx` and is destroyed once.
            unsafe {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

struct HmenuGuard(HMENU);

impl Drop for HmenuGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` is a popup menu owned by this guard and destroyed once on drop.
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

struct TrayContext {
    hwnd: Cell<HWND>,
    icon: OwnedIcon,
    taskbar_created_msg: u32,
    wake_msg: u32,
    hotkeys_mask: Cell<u8>,
    hotkeys_attempted: Cell<bool>,
    v4_enabled: Cell<bool>,
    destroyed: Cell<bool>,
    alive: Arc<AtomicBool>,
    state: Arc<Mutex<TrayMenuState>>,
    on_event: Box<dyn Fn(TrayEvent) + Send>,
}

fn unregister_global_hotkeys(ctx: &TrayContext) {
    let mask = ctx.hotkeys_mask.replace(0);
    ctx.hotkeys_attempted.set(false);
    let hwnd = ctx.hwnd.get();
    for (idx, (id, _, _, _)) in GLOBAL_HOTKEYS.iter().enumerate() {
        if (mask & (1u8 << idx)) != 0 {
            // SAFETY: `hwnd` is the tray window that registered hotkey `*id`.
            unsafe {
                let _ = UnregisterHotKey(Some(hwnd), *id);
            }
        }
    }
}

fn sync_global_hotkeys(ctx: &TrayContext) {
    let want = ctx
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .hotkeys_enabled;
    if want == ctx.hotkeys_attempted.get() {
        return;
    }
    if want {
        let hwnd = ctx.hwnd.get();
        let mods = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
        let mut registered_mask = 0u8;
        let mut conflict_mask = 0u8;
        for (idx, (id, vk, label, _)) in GLOBAL_HOTKEYS.iter().enumerate() {
            // SAFETY: Registers a hotkey associated with the live tray window `hwnd`.
            if let Err(err) = unsafe { RegisterHotKey(Some(hwnd), *id, mods, *vk) } {
                tracing::warn!(hotkey = label, error = %err, "failed to register global hotkey");
                conflict_mask |= 1u8 << idx;
            } else {
                registered_mask |= 1u8 << idx;
            }
        }
        ctx.hotkeys_mask.set(registered_mask);
        ctx.hotkeys_attempted.set(true);
        if conflict_mask != 0 {
            (ctx.on_event)(TrayEvent::HotkeyConflicts(conflict_mask));
        }
    } else {
        unregister_global_hotkeys(ctx);
    }
}

fn copy_tip(dst: &mut [u16; 128], tip: &str) {
    dst.fill(0);
    let mut pos = 0usize;
    let mut buf = [0u16; 2];
    for ch in tip.chars() {
        let needed = ch.len_utf16();
        if pos + needed > 127 {
            break;
        }
        let encoded = ch.encode_utf16(&mut buf);
        dst[pos..pos + encoded.len()].copy_from_slice(encoded);
        pos += encoded.len();
    }
}

fn build_notify_data(
    hwnd: HWND,
    icon: HICON,
    tip: &str,
    flags: windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS,
) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: flags,
        uCallbackMessage: WM_TRAY_CALLBACK,
        hIcon: icon,
        ..Default::default()
    };
    copy_tip(&mut nid.szTip, tip);
    nid
}

fn add_tray_icon(ctx: &TrayContext) {
    let tip = ctx
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .tooltip
        .clone();
    let nid = build_notify_data(
        ctx.hwnd.get(),
        ctx.icon.icon,
        &tip,
        NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
    );
    // SAFETY: `nid` is fully initialized with accurate `cbSize`, valid `hwnd`, and NUL-terminated `szTip`.
    let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
    if !ok.as_bool() {
        ctx.v4_enabled.set(false);
        tracing::warn!("Shell_NotifyIconW(NIM_ADD) failed");
        return;
    }

    let mut ver_nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: ctx.hwnd.get(),
        uID: 1,
        ..Default::default()
    };
    ver_nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    // SAFETY: `ver_nid` specifies `cbSize`, `hWnd`, `uID`, and `Anonymous.uVersion` per `NIM_SETVERSION` contract.
    let ver_ok = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &ver_nid) };
    ctx.v4_enabled.set(ver_ok.as_bool());
    if !ver_ok.as_bool() {
        tracing::warn!("Shell_NotifyIconW(NIM_SETVERSION) failed; using legacy callback mode");
    }
}

fn update_tray_tip(ctx: &TrayContext) {
    let tip = ctx
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .tooltip
        .clone();
    let nid = build_notify_data(ctx.hwnd.get(), ctx.icon.icon, &tip, NIF_TIP | NIF_SHOWTIP);
    // SAFETY: `nid` is initialized with accurate `cbSize` and NUL-terminated `szTip`.
    let ok = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
    if !ok.as_bool() {
        tracing::warn!("Shell_NotifyIconW(NIM_MODIFY) failed while updating tooltip");
    }
}

fn remove_tray_icon(ctx: &TrayContext) {
    let nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: ctx.hwnd.get(),
        uID: 1,
        ..Default::default()
    };
    // SAFETY: `nid` identifies the icon previously registered on `ctx.hwnd`.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

fn show_context_menu(ctx: &TrayContext) {
    let snapshot = ctx.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
    // SAFETY: Creates a popup menu owned by `hmenu_guard`.
    let Ok(hmenu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };
    let hmenu_guard = HmenuGuard(hmenu);

    let append = |id: u32, label: &str, enabled: bool| {
        let text = to_wide(label);
        let flags = if enabled {
            MF_STRING
        } else {
            MF_STRING | MF_GRAYED
        };
        // SAFETY: `hmenu_guard.0` is valid and `text` is a NUL-terminated UTF-16 string.
        unsafe {
            let _ = AppendMenuW(hmenu_guard.0, flags, id as usize, PCWSTR(text.as_ptr()));
        }
    };
    let sep = || {
        // SAFETY: `hmenu_guard.0` is valid and separator items ignore the text pointer.
        unsafe {
            let _ = AppendMenuW(hmenu_guard.0, MF_SEPARATOR, 0, PCWSTR::null());
        }
    };

    append(CMD_OPEN_WINDOW, "打开主窗口", true);
    sep();
    append(CMD_NEXT_WALLPAPER, "下一张壁纸", true);
    append(CMD_PREV_WALLPAPER, "上一张壁纸", snapshot.has_prev);
    append(
        CMD_TOGGLE_FAVORITE,
        if snapshot.current_favorited {
            "取消收藏当前壁纸"
        } else {
            "收藏当前壁纸"
        },
        snapshot.has_current,
    );
    append(
        CMD_SET_LOCK_SCREEN,
        "将当前壁纸设为锁屏",
        snapshot.has_current,
    );
    append(CMD_BLACKLIST_NEXT, "拉黑并换下一张", snapshot.has_current);
    append(
        CMD_TOGGLE_PAUSE,
        if snapshot.paused {
            "恢复自动轮换"
        } else {
            "暂停自动轮换"
        },
        true,
    );
    sep();
    append(CMD_QUIT, "退出程序", true);

    let hwnd = ctx.hwnd.get();
    let mut pt = POINT::default();
    // SAFETY: `pt` is writable and `hwnd`/`hmenu_guard.0` are valid on the tray UI thread.
    let event = unsafe {
        if let Err(err) = GetCursorPos(&mut pt) {
            tracing::warn!(error = %err, "GetCursorPos failed when opening tray menu");
        }
        if !SetForegroundWindow(hwnd).as_bool() {
            tracing::debug!("SetForegroundWindow returned false before TrackPopupMenu");
        }
        let selected = TrackPopupMenu(
            hmenu_guard.0,
            TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_NONOTIFY | TPM_RETURNCMD,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        );
        // Required per MSDN so dismissing the menu on outside click behaves reliably.
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));

        match selected.0 as u32 {
            CMD_OPEN_WINDOW => Some(TrayEvent::ShowWindow),
            CMD_NEXT_WALLPAPER => Some(TrayEvent::NextWallpaper),
            CMD_PREV_WALLPAPER => Some(TrayEvent::PrevWallpaper),
            CMD_TOGGLE_FAVORITE => Some(TrayEvent::ToggleFavorite),
            CMD_SET_LOCK_SCREEN => Some(TrayEvent::SetCurrentAsLockScreen),
            CMD_BLACKLIST_NEXT => Some(TrayEvent::BlacklistAndNext),
            CMD_TOGGLE_PAUSE => Some(TrayEvent::TogglePause),
            CMD_QUIT => Some(TrayEvent::Quit),
            _ => None,
        }
    };
    drop(hmenu_guard);
    if let Some(ev) = event
        && ctx.alive.load(Ordering::Acquire)
    {
        (ctx.on_event)(ev);
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Note: Release builds use `panic = "abort"`, so `catch_unwind` only guards debug/test builds;
    // in release mode `install_panic_hook()` logs the panic before aborting.
    let result = catch_unwind(AssertUnwindSafe(|| {
        if msg == WM_NCCREATE {
            // SAFETY: For `WM_NCCREATE`, Win32 passes a valid `CREATESTRUCTW` pointer in `lparam`.
            let cs = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
            // SAFETY: Stores the `TrayContext` raw pointer created in `tray_thread_main`.
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            }
            // SAFETY: Forwards unhandled window creation message to default procedure.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }

        // SAFETY: Reads the `TrayContext` pointer stored during `WM_NCCREATE` (or 0 after teardown).
        let ctx_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const TrayContext;
        if ctx_ptr.is_null() {
            // SAFETY: Forwards message to default window procedure when no context is attached.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        // SAFETY: `ctx_ptr` remains valid until `tray_thread_main` drops the `Box` after the loop exits.
        let ctx = unsafe { &*ctx_ptr };

        if msg == ctx.taskbar_created_msg && ctx.taskbar_created_msg != 0 {
            add_tray_icon(ctx);
            return LRESULT(0);
        }
        if msg == ctx.wake_msg && ctx.wake_msg != 0 {
            (ctx.on_event)(TrayEvent::ShowWindow);
            return LRESULT(0);
        }

        match msg {
            WM_TRAY_CALLBACK => {
                let notify_msg = (lparam.0 as u32) & 0xFFFF;
                match notify_msg {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                        (ctx.on_event)(TrayEvent::ShowWindow);
                    }
                    WM_CONTEXTMENU if ctx.v4_enabled.get() => {
                        show_context_menu(ctx);
                    }
                    WM_RBUTTONUP if !ctx.v4_enabled.get() => {
                        show_context_menu(ctx);
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_TRAY_UPDATE_TIP => {
                update_tray_tip(ctx);
                LRESULT(0)
            }
            WM_TRAY_UPDATE_HOTKEYS => {
                sync_global_hotkeys(ctx);
                LRESULT(0)
            }
            WM_HOTKEY => {
                let id = wparam.0 as i32;
                if let Some((_, _, _, ev)) = GLOBAL_HOTKEYS.iter().find(|(hid, _, _, _)| *hid == id)
                {
                    (ctx.on_event)(*ev);
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                // External WM_CLOSE (e.g. taskkill without /f) requests graceful app exit
                // instead of silently tearing down the tray thread.
                (ctx.on_event)(TrayEvent::Quit);
                LRESULT(0)
            }
            WM_TRAY_SHUTDOWN => {
                ctx.alive.store(false, Ordering::Release);
                unregister_global_hotkeys(ctx);
                remove_tray_icon(ctx);
                // Keep `GWLP_USERDATA` intact so the synchronous `WM_DESTROY` dispatched
                // by `DestroyWindow` reaches our handler and posts `WM_QUIT`.
                // SAFETY: `hwnd` is owned by this thread and `ctx_ptr` outlives `DestroyWindow`.
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                ctx.alive.store(false, Ordering::Release);
                ctx.destroyed.set(true);
                // SAFETY: Clears `GWLP_USERDATA` on any destruction path and terminates the message loop.
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    PostQuitMessage(0);
                }
                LRESULT(0)
            }
            // SAFETY: Forwards unhandled messages to the default window procedure.
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }));
    result.unwrap_or_else(|_| {
        tracing::error!(msg, "panic caught inside tray_wnd_proc");
        // SAFETY: Best-effort fallback to default procedure after catching a panic in debug/test builds.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    })
}

fn load_tray_icon(icon_bytes: Option<&[u8]>) -> OwnedIcon {
    // SAFETY: Queries standard small-icon dimensions for the current DPI.
    let (cx, cy) = unsafe {
        let w = GetSystemMetrics(SM_CXSMICON);
        let h = GetSystemMetrics(SM_CYSMICON);
        (if w > 0 { w } else { 32 }, if h > 0 { h } else { 32 })
    };
    if let Some(bytes) = icon_bytes {
        // SAFETY: `bytes` is a live slice passed as read-only icon resource data.
        let icon =
            unsafe { CreateIconFromResourceEx(bytes, true, 0x0003_0000, cx, cy, LR_DEFAULTCOLOR) };
        if let Ok(hicon) = icon
            && !hicon.is_invalid()
        {
            return OwnedIcon {
                icon: hicon,
                owned: true,
            };
        }
    }
    if icon_bytes.is_some() {
        tracing::warn!("failed to decode custom tray icon; falling back to default icon");
    }
    // SAFETY: Loads the built-in shared application icon (must not be destroyed).
    let fallback = unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default();
    OwnedIcon {
        icon: fallback,
        owned: false,
    }
}

fn tray_thread_main(
    icon_bytes: Option<Vec<u8>>,
    state: Arc<Mutex<TrayMenuState>>,
    alive: Arc<AtomicBool>,
    on_event: Box<dyn Fn(TrayEvent) + Send>,
    init_tx: mpsc::SyncSender<Result<isize, PlatformError>>,
) {
    let class_w = to_wide(TRAY_WINDOW_CLASS_NAME);
    let title_w = to_wide("WalldeckTray");
    // SAFETY: Returns the current process module handle without incrementing refcount.
    let hinstance = unsafe { GetModuleHandleW(None) }.unwrap_or_default();

    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(tray_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: PCWSTR(class_w.as_ptr()),
        ..Default::default()
    };
    // SAFETY: `wc` is properly initialized and `class_w` outlives the registration call.
    if unsafe { RegisterClassExW(&wc) } == 0 {
        // SAFETY: Reads last error immediately after `RegisterClassExW`.
        let err = unsafe { GetLastError() };
        if err != ERROR_CLASS_ALREADY_EXISTS {
            tracing::warn!(
                error = %err.to_hresult().message(),
                "RegisterClassExW(tray) failed"
            );
        }
    }

    let taskbar_created_w = to_wide("TaskbarCreated");
    // SAFETY: `taskbar_created_w` is a NUL-terminated UTF-16 string.
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(PCWSTR(taskbar_created_w.as_ptr())) };
    if taskbar_created_msg == 0 {
        tracing::warn!("RegisterWindowMessageW(TaskbarCreated) returned 0");
    }
    let wake_msg = registered_wake_message();

    let icon = load_tray_icon(icon_bytes.as_deref());
    let ctx_ptr = Box::into_raw(Box::new(TrayContext {
        hwnd: Cell::new(HWND::default()),
        icon,
        taskbar_created_msg,
        wake_msg,
        hotkeys_mask: Cell::new(0),
        hotkeys_attempted: Cell::new(false),
        v4_enabled: Cell::new(false),
        destroyed: Cell::new(false),
        alive: alive.clone(),
        state,
        on_event,
    }));

    // Use a hidden 0x0 top-level WS_POPUP window (NOT HWND_MESSAGE) so explorer.exe
    // broadcasts like `TaskbarCreated` are delivered reliably.
    // SAFETY: Class and title buffers are NUL-terminated, and `ctx_ptr` stays alive until after the message loop exits.
    let hwnd = match unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance.into()),
            Some(ctx_ptr.cast()),
        )
    } {
        Ok(hwnd) => hwnd,
        Err(err) => {
            // SAFETY: Window creation failed so `tray_wnd_proc` no longer retains `ctx_ptr`.
            unsafe {
                drop(Box::from_raw(ctx_ptr));
            }
            let _ = init_tx.send(Err(win32_err("CreateWindowExW(tray)", err)));
            return;
        }
    };

    // Access exclusively via shared reference derived from `ctx_ptr` so Stacked/Tree
    // Borrows provenance stored in GWLP_USERDATA stays valid for the window's lifetime.
    // SAFETY: `ctx_ptr` was allocated with `Box::into_raw` and is only dropped after `GetMessageW` exits.
    let ctx = unsafe { &*ctx_ptr };
    ctx.hwnd.set(hwnd);
    alive.store(true, Ordering::Release);
    add_tray_icon(ctx);
    sync_global_hotkeys(ctx);

    let _ = init_tx.send(Ok(hwnd.0 as isize));

    let mut msg = MSG::default();
    loop {
        // SAFETY: Reads messages for this thread into an initialized `MSG` struct.
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) }.0;
        if ret <= 0 {
            if ret < 0 {
                tracing::error!(
                    error = ?std::io::Error::last_os_error(),
                    "GetMessageW failed on tray thread"
                );
            }
            break;
        }
        // SAFETY: Dispatches the message retrieved by `GetMessageW` on the owning thread.
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    alive.store(false, Ordering::Release);
    unregister_global_hotkeys(ctx);
    remove_tray_icon(ctx);
    if !ctx.destroyed.get() {
        let hwnd = ctx.hwnd.get();
        if !hwnd.0.is_null() {
            // SAFETY: Abnormal loop exit (e.g. `GetMessageW` error or external `WM_QUIT`)
            // left `hwnd` alive; detach `GWLP_USERDATA` and destroy it before freeing `ctx_ptr`.
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(hwnd);
            }
        }
    }
    // SAFETY: Message loop exited and `GWLP_USERDATA` is cleared, so no window procedure
    // can access `ctx_ptr` again.
    unsafe {
        drop(Box::from_raw(ctx_ptr));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_conflict_labels_decodes_bitmask_in_order() {
        assert!(hotkey_conflict_labels(0).is_empty());
        assert_eq!(hotkey_conflict_labels(0b0001), vec!["Ctrl+Alt+Shift+N"]);
        assert_eq!(
            hotkey_conflict_labels(0b1010),
            vec!["Ctrl+Alt+Shift+P", "Ctrl+Alt+Shift+F"]
        );
        assert_eq!(
            hotkey_conflict_labels(0b1111),
            vec![
                "Ctrl+Alt+Shift+N",
                "Ctrl+Alt+Shift+P",
                "Ctrl+Alt+Shift+L",
                "Ctrl+Alt+Shift+F",
            ]
        );
        assert_eq!(hotkey_conflict_labels(0b1111_0000), Vec::<&str>::new());
    }

    #[test]
    fn copy_tip_truncates_on_utf16_boundary_and_nul_terminates() {
        let mut buf = [0u16; 128];
        // 126 ASCII chars + 1 emoji (2 UTF-16 code units) would exceed 127 units,
        // so the surrogate pair must be dropped intact rather than splitting it.
        let mut tip = "a".repeat(126);
        tip.push('🌄');
        tip.push('z');
        copy_tip(&mut buf, &tip);
        assert_eq!(buf[126], 0);
        assert_eq!(buf[127], 0);
        let decoded = String::from_utf16(&buf[..126]).unwrap();
        assert_eq!(decoded, "a".repeat(126));

        // 125 ASCII chars + 1 emoji (2 UTF-16 code units) = 127 units fits cleanly.
        let mut exact = "b".repeat(125);
        exact.push('🌄');
        copy_tip(&mut buf, &exact);
        assert_eq!(buf[127], 0);
        let decoded_exact = String::from_utf16(&buf[..127]).unwrap();
        assert_eq!(decoded_exact, exact);
    }
}
