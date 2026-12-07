use std::ffi::c_void;
use std::ptr::NonNull;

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

unsafe extern "C" {
    fn tempo_mac_attach_window(
        ns_view_ptr: *mut c_void,
        is_dark: bool,
        active_screen: i32,
        ctx: *mut c_void,
        nav_callback: Option<unsafe extern "C" fn(*mut c_void, i32)>,
    );

    fn tempo_mac_update_window(ns_view_ptr: *mut c_void, is_dark: bool, active_screen: i32);
}

unsafe extern "C" fn on_nav_callback(ctx: *mut c_void, index: i32) {
    if ctx.is_null() {
        return;
    }
    let Some(screen) = MacScreen::from_i32(index) else {
        return;
    };
    let tx = unsafe { &*(ctx as *const UnboundedSender<MacScreen>) };
    let _ = tx.unbounded_send(screen);
}

fn ns_view_ptr(window: &Window) -> Option<NonNull<c_void>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(appkit) => Some(appkit.ns_view),
        _ => None,
    }
}

/// Attaches the native macOS Liquid Glass backdrop and SwiftUI navigation bar to `window`.
pub fn attach_window(
    window: &Window,
    dark: bool,
    active: MacScreen,
    tx: UnboundedSender<MacScreen>,
) {
    let Some(ns_view) = ns_view_ptr(window) else {
        return;
    };
    let ctx = Box::into_raw(Box::new(tx)) as *mut c_void;
    unsafe {
        tempo_mac_attach_window(
            ns_view.as_ptr(),
            dark,
            active as i32,
            ctx,
            Some(on_nav_callback),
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
