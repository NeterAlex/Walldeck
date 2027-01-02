use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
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
use windows::core::{PCWSTR, w};

use crate::PlatformError;
use crate::instance::{TRAY_WINDOW_CLASS_NAME, registered_wake_message};
use crate::util::{hwnd_from_raw, win32_err};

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
    const {
        assert!(GLOBAL_HOTKEYS.len() <= u8::BITS as usize);
    }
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
    alive: Arc<Mutex<bool>>,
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
        let alive = Arc::new(Mutex::new(false));
        let alive_clone = alive.clone();
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<isize, PlatformError>>(1);
        let on_event: Box<dyn Fn(TrayEvent) + Send> = Box::new(on_event);

        let thread = thread::Builder::new()
            .name("walldeck-tray".into())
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
            let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let hk = guard.hotkeys_enabled != new_state.hotkeys_enabled;
            let tip = guard.tooltip != new_state.tooltip;
            *guard = new_state;
            (hk, tip)
        };
        let alive_guard = self.alive.lock().unwrap_or_else(PoisonError::into_inner);
        if !*alive_guard {
            return;
        }
        let hwnd = hwnd_from_raw(self.hwnd_raw);
        // SAFETY: `alive_guard` prevents `WM_TRAY_SHUTDOWN` / `WM_DESTROY` from tearing down
        // `hwnd` concurrently, and posting custom `WM_APP` messages is asynchronous and thread-safe.
        unsafe {
            if tip_changed
                && let Err(err) = PostMessageW(Some(hwnd), WM_TRAY_UPDATE_TIP, WPARAM(0), LPARAM(0))
            {
                tracing::warn!(error = %err, "failed to post WM_TRAY_UPDATE_TIP");
            }
            if hotkeys_changed
                && let Err(err) =
                    PostMessageW(Some(hwnd), WM_TRAY_UPDATE_HOTKEYS, WPARAM(0), LPARAM(0))
            {
                tracing::warn!(error = %err, "failed to post WM_TRAY_UPDATE_HOTKEYS");
            }
        }
    }
}

impl Drop for TrayHandle {
    fn drop(&mut self) {
        let posted = {
            let alive_guard = self.alive.lock().unwrap_or_else(PoisonError::into_inner);
            if *alive_guard {
                let hwnd = hwnd_from_raw(self.hwnd_raw);
                // SAFETY: `alive_guard` ensures `hwnd` teardown has not started yet;
                // posting `WM_TRAY_SHUTDOWN` is asynchronous and thread-safe.
                match unsafe { PostMessageW(Some(hwnd), WM_TRAY_SHUTDOWN, WPARAM(0), LPARAM(0)) } {
                    Ok(()) => true,
                    Err(err) => {
                        tracing::warn!(error = %err, "failed to post WM_TRAY_SHUTDOWN; skipping blocking join");
                        false
                    }
                }
            } else {
                false
            }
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
    icon_added: Cell<bool>,
    v4_enabled: Cell<bool>,
    destroyed: Cell<bool>,
    alive: Arc<Mutex<bool>>,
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
        .unwrap_or_else(PoisonError::into_inner)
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

fn base_notify_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: u32::try_from(size_of::<NOTIFYICONDATAW>()).expect("NOTIFYICONDATAW fits in u32"),
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

fn add_tray_icon(ctx: &TrayContext) {
    let hwnd = ctx.hwnd.get();
    let mut nid = base_notify_data(hwnd);
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    nid.uCallbackMessage = WM_TRAY_CALLBACK;
    nid.hIcon = ctx.icon.icon;
    {
        let guard = ctx.state.lock().unwrap_or_else(PoisonError::into_inner);
        copy_tip(&mut nid.szTip, &guard.tooltip);
    }
    // SAFETY: `nid` is fully initialized with accurate `cbSize`, valid `hwnd`, and NUL-terminated `szTip`.
    let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
    if !ok.as_bool() {
        ctx.icon_added.set(false);
        ctx.v4_enabled.set(false);
        tracing::warn!("Shell_NotifyIconW(NIM_ADD) failed");
        return;
    }
    ctx.icon_added.set(true);

    let mut ver_nid = base_notify_data(hwnd);
    ver_nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    // SAFETY: `ver_nid` specifies `cbSize`, `hWnd`, `uID`, and `Anonymous.uVersion` per `NIM_SETVERSION` contract.
    let ver_ok = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &ver_nid) };
    ctx.v4_enabled.set(ver_ok.as_bool());
    if !ver_ok.as_bool() {
        tracing::warn!("Shell_NotifyIconW(NIM_SETVERSION) failed; using legacy callback mode");
    }
}

fn update_tray_tip(ctx: &TrayContext) {
    if !ctx.icon_added.get() {
        return;
    }
    let mut nid = base_notify_data(ctx.hwnd.get());
    nid.uFlags = NIF_TIP | NIF_SHOWTIP;
    {
        let guard = ctx.state.lock().unwrap_or_else(PoisonError::into_inner);
        copy_tip(&mut nid.szTip, &guard.tooltip);
    }
    // SAFETY: `nid` is initialized with accurate `cbSize` and NUL-terminated `szTip`.
    let ok = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
    if !ok.as_bool() {
        tracing::warn!("Shell_NotifyIconW(NIM_MODIFY) failed while updating tooltip");
    }
}

fn remove_tray_icon(ctx: &TrayContext) {
    if !ctx.icon_added.replace(false) {
        return;
    }
    let nid = base_notify_data(ctx.hwnd.get());
    // SAFETY: `nid` identifies the icon previously registered on `ctx.hwnd`.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

enum MenuEntry {
    Separator,
    Item {
        id: u32,
        label: PCWSTR,
        enabled: bool,
        event: TrayEvent,
    },
}

fn show_context_menu(ctx: &TrayContext) {
    let (paused, current_favorited, has_prev, has_current) = {
        let s = ctx.state.lock().unwrap_or_else(PoisonError::into_inner);
        (s.paused, s.current_favorited, s.has_prev, s.has_current)
    };
    // SAFETY: Creates a popup menu owned by `hmenu_guard`.
    let Ok(hmenu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };
    let hmenu_guard = HmenuGuard(hmenu);

    let entries = [
        MenuEntry::Item {
            id: CMD_OPEN_WINDOW,
            label: w!("打开主窗口"),
            enabled: true,
            event: TrayEvent::ShowWindow,
        },
        MenuEntry::Separator,
        MenuEntry::Item {
            id: CMD_NEXT_WALLPAPER,
            label: w!("下一张壁纸"),
            enabled: true,
            event: TrayEvent::NextWallpaper,
        },
        MenuEntry::Item {
            id: CMD_PREV_WALLPAPER,
            label: w!("上一张壁纸"),
            enabled: has_prev,
            event: TrayEvent::PrevWallpaper,
        },
        MenuEntry::Item {
            id: CMD_TOGGLE_FAVORITE,
            label: if current_favorited {
                w!("取消收藏当前壁纸")
            } else {
                w!("收藏当前壁纸")
            },
            enabled: has_current,
            event: TrayEvent::ToggleFavorite,
        },
        MenuEntry::Item {
            id: CMD_SET_LOCK_SCREEN,
            label: w!("将当前壁纸设为锁屏"),
            enabled: has_current,
            event: TrayEvent::SetCurrentAsLockScreen,
        },
        MenuEntry::Item {
            id: CMD_BLACKLIST_NEXT,
            label: w!("拉黑并换下一张"),
            enabled: has_current,
            event: TrayEvent::BlacklistAndNext,
        },
        MenuEntry::Item {
            id: CMD_TOGGLE_PAUSE,
            label: if paused {
                w!("恢复自动轮换")
            } else {
                w!("暂停自动轮换")
            },
            enabled: true,
            event: TrayEvent::TogglePause,
        },
        MenuEntry::Separator,
        MenuEntry::Item {
            id: CMD_QUIT,
            label: w!("退出程序"),
            enabled: true,
            event: TrayEvent::Quit,
        },
    ];

    for entry in &entries {
        match entry {
            MenuEntry::Separator => {
                // SAFETY: `hmenu_guard.0` is valid and separator items ignore the text pointer.
                if let Err(err) =
                    unsafe { AppendMenuW(hmenu_guard.0, MF_SEPARATOR, 0, PCWSTR::null()) }
                {
                    tracing::warn!(error = %err, "AppendMenuW(separator) failed");
                }
            }
            MenuEntry::Item {
                id, label, enabled, ..
            } => {
                let flags = if *enabled {
                    MF_STRING
                } else {
                    MF_STRING | MF_GRAYED
                };
                // SAFETY: `hmenu_guard.0` is valid and `label` is a static NUL-terminated wide literal.
                if let Err(err) = unsafe { AppendMenuW(hmenu_guard.0, flags, *id as usize, *label) }
                {
                    tracing::warn!(id = *id, error = %err, "AppendMenuW(item) failed");
                }
            }
        }
    }

    let hwnd = ctx.hwnd.get();
    let mut pt = POINT::default();
    // SAFETY: `pt` is writable for `GetCursorPos`.
    if let Err(err) = unsafe { GetCursorPos(&mut pt) } {
        tracing::warn!(error = %err, "GetCursorPos failed when opening tray menu");
    }
    // SAFETY: `hwnd` is the tray window owned by this thread.
    if !unsafe { SetForegroundWindow(hwnd) }.as_bool() {
        tracing::debug!("SetForegroundWindow returned false before TrackPopupMenu");
    }
    // SAFETY: `hwnd` and `hmenu_guard.0` are valid on the tray UI thread.
    let selected = unsafe {
        TrackPopupMenu(
            hmenu_guard.0,
            TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_NONOTIFY | TPM_RETURNCMD,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        )
    };
    // Required per MSDN so dismissing the menu on outside click behaves reliably.
    // SAFETY: Posting `WM_NULL` to the tray thread's own `hwnd` is safe.
    if let Err(err) = unsafe { PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)) } {
        tracing::debug!(error = %err, "failed to post WM_NULL after TrackPopupMenu");
    }
    let event = u32::try_from(selected.0).ok().and_then(|sel| {
        entries.iter().find_map(|entry| match entry {
            MenuEntry::Item { id, event, .. } if *id == sel => Some(*event),
            _ => None,
        })
    });
    drop(hmenu_guard);
    let is_alive = *ctx.alive.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(ev) = event
        && is_alive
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
            let cs_ptr: *const CREATESTRUCTW =
                std::ptr::with_exposed_provenance(lparam.0.cast_unsigned());
            if !cs_ptr.is_null() && cs_ptr.is_aligned() {
                // SAFETY: For `WM_NCCREATE`, Win32 passes a valid `CREATESTRUCTW` pointer in `lparam`,
                // and we checked non-null and alignment. Only initialize `GWLP_USERDATA` once.
                unsafe {
                    if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 0 {
                        let cs = &*cs_ptr;
                        SetWindowLongPtrW(
                            hwnd,
                            GWLP_USERDATA,
                            cs.lpCreateParams.addr().cast_signed(),
                        );
                    }
                }
            } else {
                tracing::error!("WM_NCCREATE received null or misaligned CREATESTRUCTW pointer");
            }
            // SAFETY: Forwards unhandled window creation message to default procedure.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }

        // SAFETY: Reads the `TrayContext` pointer stored during `WM_NCCREATE` (or 0 after teardown).
        let ctx_raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
        let ctx_ptr: *const TrayContext =
            std::ptr::with_exposed_provenance(ctx_raw.cast_unsigned());
        if ctx_ptr.is_null() || !ctx_ptr.is_aligned() {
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
                let Ok(notify_msg) = u32::try_from(lparam.0 & 0xFFFF) else {
                    return LRESULT(0);
                };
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
                if let Ok(id) = i32::try_from(wparam.0)
                    && let Some((_, _, _, ev)) =
                        GLOBAL_HOTKEYS.iter().find(|(hid, _, _, _)| *hid == id)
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
                // Drop `alive` lock before `DestroyWindow` synchronously dispatches `WM_DESTROY`.
                {
                    let mut alive = ctx.alive.lock().unwrap_or_else(PoisonError::into_inner);
                    *alive = false;
                }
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
                ctx.destroyed.set(true);
                {
                    let mut alive = ctx.alive.lock().unwrap_or_else(PoisonError::into_inner);
                    *alive = false;
                }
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
        if msg == WM_DESTROY {
            // SAFETY: Ensure `GWLP_USERDATA` is cleared and the message loop exits even if `WM_DESTROY` panicked.
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                PostQuitMessage(0);
            }
            return LRESULT(0);
        }
        // SAFETY: Best-effort fallback to default procedure after catching a panic in debug/test builds.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    })
}

fn load_tray_icon(icon_bytes: Option<&[u8]>) -> OwnedIcon {
    if let Some(bytes) = icon_bytes {
        // SAFETY: Queries standard small-icon dimensions for the current DPI.
        let (cx, cy) = unsafe {
            let w = GetSystemMetrics(SM_CXSMICON);
            let h = GetSystemMetrics(SM_CYSMICON);
            (if w > 0 { w } else { 32 }, if h > 0 { h } else { 32 })
        };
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
    alive: Arc<Mutex<bool>>,
    on_event: Box<dyn Fn(TrayEvent) + Send>,
    init_tx: mpsc::SyncSender<Result<isize, PlatformError>>,
) {
    // SAFETY: Returns the current process module handle without incrementing refcount.
    let hinstance = unsafe { GetModuleHandleW(None) }.unwrap_or_default();

    let wc = WNDCLASSEXW {
        cbSize: u32::try_from(size_of::<WNDCLASSEXW>()).expect("WNDCLASSEXW fits in u32"),
        lpfnWndProc: Some(tray_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: TRAY_WINDOW_CLASS_NAME,
        ..Default::default()
    };
    // SAFETY: `wc` is properly initialized and `TRAY_WINDOW_CLASS_NAME` is a static wide literal.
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

    // SAFETY: `"TaskbarCreated"` is a static NUL-terminated wide literal.
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    if taskbar_created_msg == 0 {
        tracing::warn!("RegisterWindowMessageW(TaskbarCreated) returned 0");
    }
    let wake_msg = registered_wake_message();
    if wake_msg == 0 {
        tracing::warn!("registered_wake_message() returned 0");
    }

    let icon = load_tray_icon(icon_bytes.as_deref());
    let ctx_ptr = Box::into_raw(Box::new(TrayContext {
        hwnd: Cell::new(HWND::default()),
        icon,
        taskbar_created_msg,
        wake_msg,
        hotkeys_mask: Cell::new(0),
        hotkeys_attempted: Cell::new(false),
        icon_added: Cell::new(false),
        v4_enabled: Cell::new(false),
        destroyed: Cell::new(false),
        alive: alive.clone(),
        state,
        on_event,
    }));
    let _ = ctx_ptr.expose_provenance();

    // Use a hidden 0x0 top-level WS_POPUP window (NOT HWND_MESSAGE) so explorer.exe
    // broadcasts like `TaskbarCreated` are delivered reliably.
    // SAFETY: Class and title are static NUL-terminated wide literals, and `ctx_ptr` stays alive until after the message loop exits.
    let hwnd = match unsafe {
        CreateWindowExW(
            Default::default(),
            TRAY_WINDOW_CLASS_NAME,
            w!("WalldeckTray"),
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
    {
        let mut alive_guard = alive.lock().unwrap_or_else(PoisonError::into_inner);
        *alive_guard = true;
    }
    add_tray_icon(ctx);
    sync_global_hotkeys(ctx);

    if init_tx.send(Ok(hwnd.0.addr().cast_signed())).is_err() {
        tracing::warn!("tray init receiver dropped before handshake completed; tearing down");
        {
            let mut alive_guard = alive.lock().unwrap_or_else(PoisonError::into_inner);
            *alive_guard = false;
        }
        unregister_global_hotkeys(ctx);
        remove_tray_icon(ctx);
        if !hwnd.is_invalid() {
            // SAFETY: Clears `GWLP_USERDATA` before destroying `hwnd` so teardown cannot access `ctx_ptr`.
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(hwnd);
            }
        }
        // SAFETY: `GWLP_USERDATA` is cleared and window destroyed; no handler can access `ctx_ptr`.
        unsafe {
            drop(Box::from_raw(ctx_ptr));
        }
        return;
    }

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

    {
        let mut alive_guard = alive.lock().unwrap_or_else(PoisonError::into_inner);
        *alive_guard = false;
    }
    unregister_global_hotkeys(ctx);
    remove_tray_icon(ctx);
    if !ctx.destroyed.get() {
        let hwnd = ctx.hwnd.get();
        if !hwnd.is_invalid() {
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
