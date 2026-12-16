use std::{error::Error, fs, io, panic, path::Path};

use tracing::{Level, Metadata};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{
    EnvFilter, filter::filter_fn, layer::SubscriberExt, util::SubscriberInitExt,
};

const FILTER_VARIABLE: &str = "FREEPHOENIX_LOG";

/// Our own messages from `info`, libraries from `warn`.
const DEFAULT_FILTER: &str = "warn,freephoenix=info";

/// Crates whose detailed messages have no secrets. The others, such as the HTTP
/// and D-Bus libraries, can print headers and data with the token in them.
const DETAILED: [&str; 4] = ["freephoenix", "gpui", "twilight_gateway", "twilight_http"];

/// Applies on top of any filter that the user sets.
fn is_safe(metadata: &Metadata<'_>) -> bool {
    is_safe_at(metadata.target(), *metadata.level())
}

fn is_safe_at(target: &str, level: Level) -> bool {
    level <= Level::INFO || DETAILED.iter().any(|name| target.starts_with(name))
}

/// Logs to the terminal and to a file that a worker thread writes, so logging
/// never makes the interface wait for the disk.
///
/// The file of the previous run is kept as `freephoenix.old.log`. Returns
/// `None` when the file cannot be created; the terminal still gets messages.
pub fn init(folder: &Path) -> Option<WorkerGuard> {
    let path = folder.join("freephoenix.log");
    // Fails on the first run, when there is nothing to keep yet.
    let _ = fs::rename(&path, folder.join("freephoenix.old.log"));
    let file = fs::File::create(&path);

    let filter =
        EnvFilter::try_from_env(FILTER_VARIABLE).unwrap_or_else(|_| EnvFilter::new(DEFAULT_FILTER));
    let (file_layer, guard, error) = match file {
        Ok(file) => {
            let (writer, guard) = tracing_appender::non_blocking(file);
            let layer = tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(writer);
            (Some(layer), Some(guard), None)
        }
        Err(error) => (None, None, Some(error)),
    };
    tracing_subscriber::registry()
        .with(filter)
        .with(filter_fn(is_safe))
        .with(tracing_subscriber::fmt::layer().with_writer(io::stderr))
        .with(file_layer)
        .init();
    if let Some(error) = error {
        tracing::warn!(%error, "cannot create the log file");
    }

    // Without a console a panic would leave no trace on Windows.
    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        tracing::error!(location = ?info.location(), "panic: {}", info.payload_as_str().unwrap_or("unknown reason"));
        default_hook(info);
    }));
    guard
}

/// Prints an error with its causes, for failures before logging starts.
pub fn print_error(error: &dyn Error) {
    eprintln!("freephoenix: {error}");
    let mut source = error.source();
    while let Some(cause) = source {
        eprintln!("  caused by: {cause}");
        source = cause.source();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details_of_libraries_never_reach_the_log() {
        for target in [
            "hyper::proto::h1",
            "h2::client",
            "rustls",
            "zbus::connection",
        ] {
            assert!(!is_safe_at(target, Level::DEBUG), "{target}");
            assert!(!is_safe_at(target, Level::TRACE), "{target}");
            assert!(is_safe_at(target, Level::WARN), "{target}");
        }
        assert!(is_safe_at("freephoenix_app::core", Level::TRACE));
    }
}
