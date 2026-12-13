//! Tauri app (milestone 3): frameless, transparent widget fed by the core
//! sampler through one `metrics://snapshot` event per tick, a tray icon
//! mirroring the numbers, a native right-click menu and a settings window.

mod commands;
mod logging;
mod settings;
mod tray;
mod window;

use std::sync::Mutex;
use std::time::Duration;

use sysmon_core::collectors::{default_set, CollectorConfig};
use sysmon_core::snapshot::tooltip_text;
use sysmon_core::{Command, Sampler, SNAPSHOT_EVENT};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager, Runtime, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_store::StoreExt;
use tauri_plugin_window_state::StateFlags;
use tokio::sync::mpsc;

pub use settings::{Settings, WindowMode};

/// Normal tick, and the slower tick used while the widget is hidden.
pub const TICK: Duration = Duration::from_secs(1);
pub const HIDDEN_TICK: Duration = Duration::from_secs(5);

/// The running sampler: its command channel and task.
struct SamplerHandle {
    tx: mpsc::UnboundedSender<Command>,
    task: JoinHandle<()>,
}

/// App-wide state: current settings and the running sampler.
pub struct AppState {
    settings: Mutex<Settings>,
    sampler: Mutex<Option<SamplerHandle>>,
}

impl AppState {
    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    /// Send a command to the running sampler (ignored if none is running).
    pub fn send(&self, cmd: Command) {
        if let Some(h) = self.sampler.lock().unwrap().as_ref() {
            let _ = h.tx.send(cmd);
        }
    }
}

/// Start (or restart) the sampler with the collectors `settings` call for.
fn start_sampler<R: Runtime>(app: &AppHandle<R>, settings: &Settings) {
    let state = app.state::<AppState>();
    if let Some(old) = state.sampler.lock().unwrap().take() {
        old.task.abort();
    }
    let cfg = CollectorConfig {
        latency_target: settings.target(),
        ..CollectorConfig::default()
    };
    let (tx, rx) = mpsc::unbounded_channel();
    let handle = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        let sampler = Sampler::new(default_set(&cfg));
        sampler
            .run(TICK, Some(rx), move |snap| {
                if let Err(e) = handle.emit(SNAPSHOT_EVENT, snap) {
                    tracing::debug!("emit failed: {e}");
                }
                let unit = handle.state::<AppState>().settings().rate_unit;
                if let Some(t) = handle.tray_by_id(tray::TRAY_ID) {
                    let _ = t.set_tooltip(Some(tooltip_text(snap, unit)));
                }
            })
            .await;
    });
    // Keep the slow tick if the widget is hidden.
    let hidden = app
        .get_webview_window("main")
        .and_then(|w| w.is_visible().ok())
        .is_some_and(|v| !v);
    if hidden {
        let _ = tx.send(Command::SetPeriod(HIDDEN_TICK));
    }
    *state.sampler.lock().unwrap() = Some(SamplerHandle { tx, task });
}

/// Apply `next` (already validated): window mode, autostart, sampler, and
/// tell every window. `prev` is what was in effect before, if anything.
fn apply_settings<R: Runtime>(app: &AppHandle<R>, prev: Option<&Settings>, next: &Settings) {
    if let Some(w) = app.get_webview_window("main") {
        window::apply_mode(&w, next.window_mode);
    }

    if prev.map(|p| p.start_on_login) != Some(next.start_on_login) {
        let auto = app.autolaunch();
        let current = auto.is_enabled().unwrap_or(false);
        let result = match (next.start_on_login, current) {
            (true, false) => auto.enable(),
            (false, true) => auto.disable(),
            _ => Ok(()),
        };
        if let Err(e) = result {
            tracing::warn!("autostart change failed: {e}");
        }
    }

    if prev.map(|p| p.target()) != Some(next.target()) {
        tracing::info!(target = %next.target(), "starting sampler");
        start_sampler(app, next);
    }
    if prev.is_some() {
        tracing::info!(?next, "settings changed");
    }

    if let Err(e) = app.emit(settings::CHANGED_EVENT, next) {
        tracing::debug!("settings emit failed: {e}");
    }
}

/// Validate, store and apply new settings.
pub fn update_settings<R: Runtime>(app: &AppHandle<R>, next: Settings) -> Result<Settings, String> {
    next.validate()?;
    let store = app.store(settings::STORE_FILE).map_err(|e| e.to_string())?;
    store.set(
        settings::STORE_KEY,
        serde_json::to_value(&next).map_err(|e| e.to_string())?,
    );
    store.save().map_err(|e| e.to_string())?;

    let state = app.state::<AppState>();
    let prev = {
        let mut guard = state.settings.lock().unwrap();
        std::mem::replace(&mut *guard, next.clone())
    };
    apply_settings(app, Some(&prev), &next);
    Ok(next)
}

pub fn run() {
    logging::init();

    tauri::Builder::default()
        .plugin(
            tauri_plugin_window_state::Builder::default()
                // Size is fixed; only the position is remembered.
                .with_state_flags(StateFlags::POSITION)
                .with_denylist(&["settings"])
                .build(),
        )
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                // Registry value name under HKCU\...\Run; the NSIS uninstall
                // hook (windows/hooks.nsh) removes the same name.
                .app_name("SysWidget")
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::save_settings,
            commands::show_context_menu,
            commands::open_settings,
            commands::quit_app,
        ])
        .setup(|app| {
            let stored = app
                .store(settings::STORE_FILE)
                .ok()
                .and_then(|s| s.get(settings::STORE_KEY));
            let initial = Settings::from_stored(stored);
            app.manage(AppState {
                settings: Mutex::new(initial.clone()),
                sampler: Mutex::new(None),
            });

            tray::create(app.handle())?;
            if let Some(main) = app.get_webview_window("main") {
                let handle = app.handle().clone();
                window::watch_volume_changes(&main, move || {
                    tracing::info!("volume added or removed; refreshing disks");
                    handle
                        .state::<AppState>()
                        .send(Command::RefreshNow("disks"));
                });
            }
            // `prev = None` applies everything, including starting the sampler.
            apply_settings(app.handle(), None, &initial);
            Ok(())
        })
        .on_menu_event(|app, event| commands::on_context_menu(app, event.id.as_ref()))
        .on_window_event(|w, event| {
            if w.label() != "main" {
                return;
            }
            if let WindowEvent::Focused(false) = event {
                // Re-assert bottom z-order whenever the pinned widget loses focus.
                let mode = w.app_handle().state::<AppState>().settings().window_mode;
                if mode == WindowMode::Pinned {
                    if let Some(ww) = w.app_handle().get_webview_window("main") {
                        window::pin_to_desktop(&ww);
                    }
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running the widget");
}
