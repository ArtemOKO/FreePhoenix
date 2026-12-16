use gpui_kit::{prelude::*, *};

use crate::theme::ActiveTokens;

/// The content of the main window. For now it only says what this build is:
/// there is nothing to sign in to before stage 1.
pub struct Shell {
    version: SharedString,
}

impl Shell {
    pub fn new(version: impl Into<SharedString>) -> Self {
        Self {
            version: version.into(),
        }
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens();
        div()
            .id("shell")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(tokens.spacing.small)
            .p(tokens.spacing.large)
            .bg(tokens.colors.background)
            .text_color(tokens.colors.text)
            .text_size(tokens.text.body)
            .child(
                div()
                    .text_size(tokens.text.title)
                    .text_color(tokens.colors.accent)
                    .child("FreePhoenix"),
            )
            .child(format!("Version {}", self.version))
            .child(
                div()
                    .text_color(tokens.colors.text_muted)
                    .child("Early development build. Not affiliated with Discord."),
            )
    }
}

#[cfg(test)]
mod tests {
    // No `super::*`: it would bring in `gpui_kit::test`, which shadows the
    // standard `#[test]` that the GPUI macro expands to.
    use gpui_kit::TestAppContext;

    use super::Shell;
    use crate::theme::{ActiveTokens, Tokens};

    #[gpui_kit::test]
    fn renders_with_the_active_tokens(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let window = cx.add_window(|_, _| Shell::new("1.2.3"));
        window
            .update(cx, |shell, window, cx| {
                window.refresh();
                assert_eq!(shell.version, "1.2.3");
                assert_eq!(cx.tokens(), &Tokens::dark());
            })
            .unwrap();
        cx.run_until_parked();
    }
}
