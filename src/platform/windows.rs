//! Windows platform-specific optimizations and window subclassing.
//!
//! Eliminates modal window drag lag caused by Iced/winit unconditional redraw requests
//! during Win32 SC_MOVE modal loops.

use std::sync::atomic::{AtomicBool, Ordering};
use tracing::info;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SWP_NOMOVE, SWP_NOSIZE, WINDOWPOS, WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, WM_WINDOWPOSCHANGED,
};

static IN_MOVE_LOOP: AtomicBool = AtomicBool::new(false);
const SUBCLASS_ID: usize = 0x4E454150; // 'NEAP'

unsafe extern "system" fn window_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uid_subclass: usize,
    _ref_data: usize,
) -> LRESULT {
    match msg {
        WM_ENTERSIZEMOVE => {
            IN_MOVE_LOOP.store(true, Ordering::SeqCst);
        }
        WM_EXITSIZEMOVE => {
            IN_MOVE_LOOP.store(false, Ordering::SeqCst);
        }
        WM_WINDOWPOSCHANGED if IN_MOVE_LOOP.load(Ordering::SeqCst) && lparam != 0 => {
            let winpos = &mut *(lparam as *mut WINDOWPOS);
            // If the window is being moved (not resized), mask out SWP_NOMOVE to prevent
            // winit from emitting WindowEvent::Moved on every mouse move, which triggers
            // an unconditional full-UI redraw request while DXGI waitable latency is active.
            if (winpos.flags & SWP_NOSIZE) != 0 {
                winpos.flags |= SWP_NOMOVE;
            }
        }
        _ => {}
    }

    DefSubclassProc(hwnd, msg, wparam, lparam)
}

/// Attach window subclass to intercept modal drag events.
pub fn install_window_subclass(hwnd: isize) {
    let hwnd = hwnd as HWND;
    unsafe {
        let res = SetWindowSubclass(hwnd, Some(window_subclass_proc), SUBCLASS_ID, 0);
        if res != 0 {
            info!("Successfully installed Win32 window drag optimization subclass");
        }
    }
}
