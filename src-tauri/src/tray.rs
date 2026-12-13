//! Tray icon with Show / Hide / Quit. The tooltip is updated by the sampler
//! loop on every snapshot.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Runtime};

use crate::{window, SamplerControl, HIDDEN_TICK, TICK};
use sysmon_core::Command;

pub const TRAY_ID: &str = "main";

fn set_period<R: Runtime>(app: &AppHandle<R>, period: std::time::Duration) {
    if let Some(ctl) = app.try_state::<SamplerControl>() {
        let _ = ctl.0.send(Command::SetPeriod(period));
    }
}

pub fn create<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show", true, None::<&str>)?;
    let hide = MenuItem::with_id(app, "hide", "Hide", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &hide, &sep, &quit])?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("System monitor: starting…")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    window::pin_to_desktop(&w);
                }
                set_period(app, TICK);
            }
            "hide" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
                // Keep feeding the tooltip, but more slowly.
                set_period(app, HIDDEN_TICK);
            }
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}
