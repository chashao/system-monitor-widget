//! Commands the UI calls, the widget's right-click menu and the settings window.

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::{AppHandle, Manager, Runtime, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::{update_settings, AppState, Settings, WindowMode, HIDDEN_TICK};
use sysmon_core::Command;

/// Context-menu item ids. Prefixed so they never collide with the tray menu's.
const CTX_SETTINGS: &str = "ctx-settings";
const CTX_ON_TOP: &str = "ctx-on-top";
const CTX_HIDE: &str = "ctx-hide";
const CTX_QUIT: &str = "ctx-quit";

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings()
}

#[tauri::command]
pub fn save_settings<R: Runtime>(
    app: AppHandle<R>,
    settings: Settings,
) -> Result<Settings, String> {
    update_settings(&app, settings)
}

/// Quit the widget process (the card's close button).
#[tauri::command]
pub fn quit_app<R: Runtime>(app: AppHandle<R>) {
    app.exit(0);
}

#[tauri::command]
pub fn open_settings<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    open_settings_window(&app).map_err(|e| e.to_string())
}

/// Pop the native menu at the cursor over the window that asked.
#[tauri::command]
pub fn show_context_menu<R: Runtime>(window: WebviewWindow<R>) -> Result<(), String> {
    let app = window.app_handle();
    let on_top = app.state::<AppState>().settings().window_mode == WindowMode::OnTop;
    let build = || -> tauri::Result<Menu<R>> {
        let settings = MenuItem::with_id(app, CTX_SETTINGS, "Settings…", true, None::<&str>)?;
        let top =
            CheckMenuItem::with_id(app, CTX_ON_TOP, "Always on top", true, on_top, None::<&str>)?;
        let sep = PredefinedMenuItem::separator(app)?;
        let hide = MenuItem::with_id(app, CTX_HIDE, "Hide", true, None::<&str>)?;
        let quit = MenuItem::with_id(app, CTX_QUIT, "Quit", true, None::<&str>)?;
        Menu::with_items(app, &[&settings, &top, &sep, &hide, &quit])
    };
    let menu = build().map_err(|e| e.to_string())?;
    window.popup_menu(&menu).map_err(|e| e.to_string())
}

/// Handles the context menu's items; other ids (the tray's) are ignored here.
pub fn on_context_menu<R: Runtime>(app: &AppHandle<R>, id: &str) {
    match id {
        CTX_SETTINGS => {
            if let Err(e) = open_settings_window(app) {
                tracing::warn!("settings window failed: {e}");
            }
        }
        CTX_ON_TOP => {
            let mut next = app.state::<AppState>().settings();
            next.window_mode = if next.window_mode == WindowMode::OnTop {
                WindowMode::Pinned
            } else {
                WindowMode::OnTop
            };
            if let Err(e) = update_settings(app, next) {
                tracing::warn!("window mode change failed: {e}");
            }
        }
        CTX_HIDE => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.hide();
            }
            app.state::<AppState>()
                .send(Command::SetPeriod(HIDDEN_TICK));
        }
        CTX_QUIT => app.exit(0),
        _ => {}
    }
}

/// Show the settings window, creating it on first use.
pub fn open_settings_window<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window("settings") {
        w.show()?;
        w.unminimize()?;
        return w.set_focus();
    }
    WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
        .title("Widget settings")
        .inner_size(380.0, 640.0)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .center()
        .focused(true)
        .build()?;
    Ok(())
}
