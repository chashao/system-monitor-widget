//! Logging: daily-rotated files in `%LOCALAPPDATA%\SysWidget\logs` (7 kept)
//! plus stderr for development. `RUST_LOG` overrides the default levels.

use std::path::PathBuf;
use std::sync::OnceLock;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{fmt, EnvFilter, Layer};

/// Days of log files kept.
pub const KEEP_FILES: usize = 7;

/// Keeps the background log writer alive (and flushes it) for the whole run.
static GUARD: OnceLock<WorkerGuard> = OnceLock::new();

/// The log folder: `%LOCALAPPDATA%\SysWidget\logs` on Windows,
/// `$XDG_STATE_HOME`/`~/.local/state` `/syswidget/logs` elsewhere.
pub fn log_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("SysWidget").join("logs"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
            .map(|d| d.join("syswidget").join("logs"))
    }
}

fn file_appender(dir: &PathBuf) -> Result<RollingFileAppender, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("syswidget")
        .filename_suffix("log")
        .max_log_files(KEEP_FILES)
        .build(dir)
        .map_err(|e| e.to_string())
}

/// Set up logging. If the log folder can't be created, logs go to stderr only
/// (the reason is logged once).
pub fn init() {
    let filter = || {
        EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| EnvFilter::new("info,tao=warn,wry=warn,tauri=warn"))
    };
    let stderr = fmt::layer()
        .with_writer(std::io::stderr)
        .with_filter(filter());

    let mut problem = None;
    let file = match log_dir().ok_or_else(|| "no local app data folder".to_string()) {
        Ok(dir) => match file_appender(&dir) {
            Ok(appender) => {
                let (writer, guard) = tracing_appender::non_blocking(appender);
                let _ = GUARD.set(guard);
                Some(
                    fmt::layer()
                        .with_writer(writer)
                        .with_ansi(false)
                        .with_filter(filter()),
                )
            }
            Err(e) => {
                problem = Some(format!("{}: {e}", dir.display()));
                None
            }
        },
        Err(e) => {
            problem = Some(e);
            None
        }
    };

    let _ = tracing_subscriber::registry()
        .with(stderr)
        .with(file)
        .try_init();
    match problem {
        Some(p) => tracing::warn!("file logging off ({p}); logging to stderr only"),
        None => tracing::info!(
            version = env!("CARGO_PKG_VERSION"),
            dir = %log_dir().map(|d| d.display().to_string()).unwrap_or_default(),
            "SysWidget starting"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolling_files_land_in_the_given_folder() {
        let dir = std::env::temp_dir().join(format!("syswidget-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut appender = file_appender(&dir).expect("appender");
        use std::io::Write;
        writeln!(appender, "hello").unwrap();
        appender.flush().unwrap();
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 1, "{names:?}");
        assert!(
            names[0].starts_with("syswidget.") && names[0].ends_with(".log"),
            "{names:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn log_dir_is_named_for_the_app() {
        if let Some(d) = log_dir() {
            let s = d.to_string_lossy().to_lowercase();
            assert!(s.contains("syswidget") && s.ends_with("logs"), "{s}");
        }
    }
}
