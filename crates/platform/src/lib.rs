//! Operating system differences: folders today, later the tray,
//! notifications, autostart and screen capture.

mod console;
mod exit;
mod paths;

pub use console::attach_parent_console;
pub use exit::exit_without_handlers;
pub use paths::{AppPaths, PathsError, StorageMode};
