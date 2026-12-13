//! Native window behaviour: desktop pinning (keep the widget at the bottom of
//! the z-order so it sits under normal windows but stays visible on the
//! desktop) and drive arrival/removal notifications.

use tauri::{Runtime, WebviewWindow};

use crate::WindowMode;

/// Put the widget in `mode`: pinned under other windows, always on top, or normal.
pub fn apply_mode<R: Runtime>(w: &WebviewWindow<R>, mode: WindowMode) {
    if let Err(e) = w.set_always_on_top(mode == WindowMode::OnTop) {
        tracing::warn!("set_always_on_top failed: {e}");
    }
    if mode == WindowMode::Pinned {
        pin_to_desktop(w);
    }
}

#[cfg(windows)]
pub fn pin_to_desktop<R: Runtime>(w: &WebviewWindow<R>) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    };
    match w.hwnd() {
        Ok(hwnd) => {
            // SAFETY: `hwnd` is this process's live top-level window handle.
            let r = unsafe {
                SetWindowPos(
                    hwnd,
                    Some(HWND_BOTTOM),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
            if let Err(e) = r {
                tracing::warn!("SetWindowPos(HWND_BOTTOM) failed: {e}");
            }
        }
        Err(e) => tracing::warn!("no HWND for widget window: {e}"),
    }
}

#[cfg(not(windows))]
pub fn pin_to_desktop<R: Runtime>(w: &WebviewWindow<R>) {
    // Non-Windows builds are for development only; approximate with "always below".
    let _ = w.set_always_on_bottom(true);
}

/// Call `on_change` whenever Windows reports a volume arriving or being
/// removed (USB drive plugged in, card ejected). Windows broadcasts
/// WM_DEVICECHANGE with DBT_DEVTYP_VOLUME to every top-level window, so the
/// widget's own window is subclassed to see it. Must run on the main thread.
#[cfg(windows)]
pub fn watch_volume_changes<R: Runtime>(
    w: &WebviewWindow<R>,
    on_change: impl Fn() + Send + Sync + 'static,
) {
    use std::sync::OnceLock;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::WM_DEVICECHANGE;

    const DBT_DEVICEARRIVAL: usize = 0x8000;
    const DBT_DEVICEREMOVECOMPLETE: usize = 0x8004;
    const DBT_DEVTYP_VOLUME: u32 = 2;
    const SUBCLASS_ID: usize = 0x5359_5357; // "SYSW"

    static ON_CHANGE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

    unsafe extern "system" fn proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        if msg == WM_DEVICECHANGE
            && matches!(wparam.0, DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE)
            && lparam.0 != 0
        {
            // SAFETY: for these events lparam points to a DEV_BROADCAST_HDR, whose
            // second u32 (offset 4) is dbch_devicetype.
            let devtype = unsafe { *(lparam.0 as *const u32).add(1) };
            if devtype == DBT_DEVTYP_VOLUME {
                if let Some(f) = ON_CHANGE.get() {
                    f();
                }
            }
        }
        // SAFETY: forwarding the message unchanged to the next window procedure.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    if ON_CHANGE.set(Box::new(on_change)).is_err() {
        return; // already watching
    }
    match w.hwnd() {
        Ok(hwnd) => {
            // SAFETY: `hwnd` is this process's live window, and setup runs on the
            // thread that owns it. The subclass lives as long as the window.
            let ok = unsafe { SetWindowSubclass(hwnd, Some(proc), SUBCLASS_ID, 0) };
            if !ok.as_bool() {
                tracing::warn!("SetWindowSubclass failed; disks refresh every 30 s only");
            }
        }
        Err(e) => tracing::warn!("no HWND for drive notifications: {e}"),
    }
}

#[cfg(not(windows))]
pub fn watch_volume_changes<R: Runtime>(
    _w: &WebviewWindow<R>,
    _on_change: impl Fn() + Send + Sync + 'static,
) {
    // Development builds elsewhere rely on the 30 s disk refresh.
}
