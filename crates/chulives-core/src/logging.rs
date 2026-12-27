//! Structured logging setup with rotating log files in `%LOCALAPPDATA%\CHULIVES\logs\`
//! and credential redaction helpers.

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

use crate::config::local_data_dir;

/// Holds the non-blocking log file worker guard; drop only at clean process exit.
pub struct LogGuard {
    _file_guard: Option<WorkerGuard>,
}

/// Initializes structured tracing to stderr (dev) and daily rotating JSON logs on disk.
pub fn init_logging() -> LogGuard {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,chulives=debug,webrtc=warn,ice=warn,dtls=warn"));

    let file_guard = match local_data_dir() {
        Ok(base) => {
            let log_dir = base.join("logs");
            let _ = std::fs::create_dir_all(&log_dir);
            let appender = tracing_appender::rolling::daily(&log_dir, "chulives.log");
            let (non_blocking, guard) = tracing_appender::non_blocking(appender);

            let _ = tracing_subscriber::registry()
                .with(filter)
                .with(
                    fmt::layer()
                        .with_target(true)
                        .with_thread_names(true)
                        .compact(),
                )
                .with(
                    fmt::layer()
                        .json()
                        .with_ansi(false)
                        .with_writer(non_blocking),
                )
                .try_init();
            Some(guard)
        }
        Err(_) => {
            let _ = tracing_subscriber::registry()
                .with(filter)
                .with(fmt::layer().compact())
                .try_init();
            None
        }
    };

    LogGuard {
        _file_guard: file_guard,
    }
}

/// Redacts a secret token/PIN for safe structured logging (keeps length hint only).
pub fn redact_token(value: &str) -> String {
    if value.is_empty() {
        "<empty>".into()
    } else {
        format!("[REDACTED:{}B]", value.len())
    }
}
