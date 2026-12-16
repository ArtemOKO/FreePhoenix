//! Components and themes.
//!
//! The views do no work of their own: they send [`Command`]s through a
//! [`Bridge`] and draw what comes back as [`Update`]s.

mod bridge;
mod feed;
mod format;
mod login;
mod main_view;
mod shell;
pub mod theme;

pub use bridge::{Bridge, Command, Page, Update};
pub use feed::Feed;
pub use shell::Shell;

use gpui_kit::App;

/// Prepares the component library and the theme. Call once, before opening a
/// window.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    theme::apply(theme::Tokens::dark(), cx);
}
