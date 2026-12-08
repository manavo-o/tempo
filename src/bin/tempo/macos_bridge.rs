use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, OnceLock};

use futures_channel::mpsc::UnboundedSender;
use gpui::Window;
use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum MacScreen {
    Decks = 0,
    Add = 1,
    Browse = 2,
    Stats = 3,
    Sync = 4,
    Preferences = 5,
}

impl MacScreen {
    fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::Decks),
            1 => Some(Self::Add),
            2 => Some(Self::Browse),
            3 => Some(Self::Stats),
            4 => Some(Self::Sync),
            5 => Some(Self::Preferences),
            _ => None,
        }
    }
}

type WakerFn = Arc<dyn Fn() + Send + Sync>;

struct BridgeContext {
    tx: UnboundedSender<MacScreen>,
    waker: Option<WakerFn>,
}

static GLOBAL_WAKER: OnceLock<Mutex<Option<WakerFn>>> = OnceLock::new();

fn global_waker() -> &'static Mutex<Option<WakerFn>> {
    GLOBAL_WAKER.get_or_init(|| Mutex::new(None))
}

unsafe extern "C" {
    fn tempo_mac_attach_window(
        ns_view_ptr: *mut c_void,
        is_dark: bool,
        active_screen: i32,
        ctx: *mut c_void,
        nav_callback: Option<unsafe extern "C" fn(*mut c_void, i32)>,
        cleanup_callback: Option<unsafe extern "C" fn(*mut c_void)>,
    );

    fn tempo_mac_update_window(ns_view_ptr: *mut c_void, is_dark: bool, active_screen: i32);

    #[allow(dead_code)]
    fn tempo_mac_haptic_alignment();
}

unsafe extern "C" fn on_nav_callback(ctx: *mut c_void, index: i32) {
    if ctx.is_null() {
        return;
    }
    let Some(screen) = MacScreen::from_i32(index) else {
        return;
    };
    let bridge = unsafe { &*(ctx as *const BridgeContext) };
    let _ = bridge.tx.unbounded_send(screen);
    if let Some(waker) = &bridge.waker {
        waker();
    } else if let Ok(guard) = global_waker().lock()
        && let Some(waker) = guard.as_ref()
    {
        waker();
    }
}

unsafe extern "C" fn on_cleanup_callback(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    unsafe {
        drop(Box::from_raw(ctx as *mut BridgeContext));
    }
}

fn ns_view_ptr(window: &Window) -> Option<NonNull<c_void>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(appkit) => Some(appkit.ns_view),
        _ => None,
    }
}

/// Registers a callback invoked immediately when the native macOS navigation bar fires an event.
#[allow(dead_code)]
pub fn set_waker(waker: impl Fn() + Send + Sync + 'static) {
    if let Ok(mut guard) = global_waker().lock() {
        *guard = Some(Arc::new(waker));
    }
}

/// Attaches the native macOS Liquid Glass backdrop and SwiftUI navigation bar to `window`.
pub fn attach_window(
    window: &Window,
    dark: bool,
    active: MacScreen,
    tx: UnboundedSender<MacScreen>,
) {
    attach_window_inner(window, dark, active, tx, None);
}

/// Attaches the native macOS Liquid Glass backdrop and SwiftUI navigation bar with a per-window waker.
#[allow(dead_code)]
pub fn attach_window_with_waker(
    window: &Window,
    dark: bool,
    active: MacScreen,
    tx: UnboundedSender<MacScreen>,
    waker: impl Fn() + Send + Sync + 'static,
) {
    attach_window_inner(window, dark, active, tx, Some(Arc::new(waker)));
}

fn attach_window_inner(
    window: &Window,
    dark: bool,
    active: MacScreen,
    tx: UnboundedSender<MacScreen>,
    waker: Option<WakerFn>,
) {
    let Some(ns_view) = ns_view_ptr(window) else {
        return;
    };
    let ctx = Box::into_raw(Box::new(BridgeContext { tx, waker })) as *mut c_void;
    unsafe {
        tempo_mac_attach_window(
            ns_view.as_ptr(),
            dark,
            active as i32,
            ctx,
            Some(on_nav_callback),
            Some(on_cleanup_callback),
        );
    }
}

/// Synchronizes the native macOS window appearance and active SwiftUI navigation tab.
pub fn sync_window(window: &Window, dark: bool, active: MacScreen) {
    let Some(ns_view) = ns_view_ptr(window) else {
        return;
    };
    unsafe {
        tempo_mac_update_window(ns_view.as_ptr(), dark, active as i32);
    }
}

/// Performs a subtle macOS alignment haptic feedback (e.g., on tab switch or card grade).
#[allow(dead_code)]
pub fn haptic_alignment() {
    unsafe {
        tempo_mac_haptic_alignment();
    }
}
