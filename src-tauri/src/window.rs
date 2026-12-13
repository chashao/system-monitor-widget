//! Desktop pinning: keep the widget at the bottom of the z-order so it sits
//! under normal windows but stays visible on the desktop.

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
