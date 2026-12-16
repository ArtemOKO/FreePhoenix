//! Client state, permission calculation and the SQLite cache.
//!
//! [`State`] lives on the interface thread and never blocks. [`Cache`] reads
//! and writes a file, so it belongs on another thread. This crate must not
//! depend on the UI.

mod cache;
mod permissions;
mod state;
mod timeline;

pub use cache::{Cache, CacheError, Snapshot};
pub use permissions::channel_permissions;
pub use state::{Change, ChannelRow, State};
pub use timeline::{Pending, PendingId, Row, Splice, Timeline};

#[cfg(test)]
mod fixtures;
