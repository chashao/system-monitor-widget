//! Tauri shell (milestone 2): frameless, transparent widget pinned to the
//! desktop, fed by the core sampler through one `metrics://snapshot` event per
//! tick, plus a tray icon mirroring the numbers in its tooltip.

mod tray;
mod window;

use std::time::Duration;

use sysmon_core::collectors::{default_set, CollectorConfig};
use sysmon_core::snapshot::tooltip_text;
use sysmon_core::units::RateUnit;
use sysmon_core::{Command, Sampler, SNAPSHOT_EVENT};
use tauri::{Emitter, Manager, WindowEvent};
use tauri_plugin_window_state::StateFlags;
use tokio::sync::mpsc;

/// Normal tick, and the slower tick used while the widget is hidden.
pub const TICK: Duration = Duration::from_secs(1);
pub const HIDDEN_TICK: Duration = Duration::from_secs(5);

/// Handle for sending commands to the running sampler.
pub struct SamplerControl(pub mpsc::UnboundedSender<Command>);

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .init();

    tauri::Builder::default()
        .plugin(
            tauri_plugin_window_state::Builder::default()
                // Size is fixed; only the position is remembered.
                .with_state_flags(StateFlags::POSITION)
                .build(),
        )
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .setup(|app| {
            let (tx, rx) = mpsc::unbounded_channel();
            app.manage(SamplerControl(tx));

            tray::create(app.handle())?;

            if let Some(w) = app.get_webview_window("main") {
                window::pin_to_desktop(&w);
            }

            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let sampler = Sampler::new(default_set(&CollectorConfig::default()));
                sampler
                    .run(TICK, Some(rx), move |snap| {
                        if let Err(e) = handle.emit(SNAPSHOT_EVENT, snap) {
                            tracing::debug!("emit failed: {e}");
                        }
                        if let Some(t) = handle.tray_by_id(tray::TRAY_ID) {
                            let _ = t.set_tooltip(Some(tooltip_text(snap, RateUnit::Bits)));
                        }
                    })
                    .await;
            });
            Ok(())
        })
        .on_window_event(|w, event| {
            if let WindowEvent::Focused(false) = event {
                // Re-assert bottom z-order whenever the widget loses focus.
                if let Some(ww) = w.app_handle().get_webview_window(w.label()) {
                    window::pin_to_desktop(&ww);
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running the widget");
}
