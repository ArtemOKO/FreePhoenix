//! The parts of the `freephoenix` binary. They are a library only so that the
//! tests and the `demo` example can run them against a fake Discord.

pub mod core;
pub mod window;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
