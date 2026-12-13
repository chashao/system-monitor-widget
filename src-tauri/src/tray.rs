//! Tray icon with Show / Hide / Settings / Quit. The tooltip is updated by the sampler
//! loop on every snapshot.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Runtime};

use crate::{commands, window, AppState, HIDDEN_TICK, TICK};
use sysmon_core::Command;

pub const TRAY_ID: &str = "main";

fn set_period<R: Runtime>(app: &AppHandle<R>, period: std::time::Duration) {
    if let Some(state) = app.try_state::<AppState>() {
        state.send(Command::SetPeriod(period));
    }
}

pub fn create<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show", true, None::<&str>)?;
    let hide = MenuItem::with_id(app, "hide", "Hide", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &hide, &settings, &sep, &quit])?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("System monitor: starting…")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    if let Some(state) = app.try_state::<AppState>() {
                        window::apply_mode(&w, state.settings().window_mode);
                    }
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
            "settings" => {
                if let Err(e) = commands::open_settings_window(app) {
                    tracing::warn!("settings window failed: {e}");
                }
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
