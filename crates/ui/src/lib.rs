//! Components and themes.

mod shell;
pub mod theme;

pub use shell::Shell;

use gpui_kit::App;

/// Prepares the component library and the theme. Call once, before opening a
/// window.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    theme::apply(theme::Tokens::dark(), cx);
}
