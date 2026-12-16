use freephoenix_auth::SecretToken;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::{Input, InputEvent, InputState},
    },
    prelude::*,
    *,
};

use crate::{Bridge, Command, theme::ActiveTokens};

const DEVELOPER_PORTAL: &str = "https://discord.com/developers/applications";

/// Asks for a bot token.
pub struct Login {
    bridge: Bridge,
    version: SharedString,
    token: Entity<InputState>,
    remember: bool,
    busy: bool,
    error: Option<SharedString>,
    _events: Subscription,
}

impl Login {
    pub fn new(
        bridge: Bridge,
        version: SharedString,
        error: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let token = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Bot token")
        });
        token.update(cx, |token, cx| token.focus(window, cx));
        let events = cx.subscribe_in(&token, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.submit(window, cx);
            }
        });
        Self {
            bridge,
            version,
            token,
            remember: true,
            busy: false,
            error: error.map(Into::into),
            _events: events,
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let typed = self.token.read(cx).value().to_string();
        match SecretToken::new(typed) {
            Some(token) => {
                self.busy = true;
                self.error = None;
                // The field must not keep a copy.
                self.token
                    .update(cx, |input, cx| input.set_value("", window, cx));
                self.bridge.send(Command::SignIn {
                    token,
                    remember: self.remember,
                });
            }
            None => self.error = Some("This does not look like a token.".into()),
        }
        cx.notify();
    }
}

impl Render for Login {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let muted = tokens.colors.text_muted;
        div()
            .id("login")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(tokens.spacing.medium)
            .child(
                div()
                    .text_size(tokens.text.title)
                    .text_color(tokens.colors.accent)
                    .child("FreePhoenix"),
            )
            .child(
                div()
                    .w(tokens.size.login_form)
                    .flex()
                    .flex_col()
                    .gap(tokens.spacing.medium)
                    .p(tokens.spacing.large)
                    .bg(tokens.colors.surface)
                    .border_1()
                    .border_color(tokens.colors.border)
                    .rounded(tokens.radius.panel)
                    .child(
                        div()
                            .text_size(tokens.text.heading)
                            .child("Sign in with a bot token"),
                    )
                    .child(div().text_color(muted).child(
                        "Use the token of a bot that you made in the Discord Developer \
                         Portal, with the Message Content Intent turned on. The token \
                         of a personal account does not work here.",
                    ))
                    .child(
                        Input::new(&self.token)
                            .mask_toggle()
                            .disabled(self.busy)
                            .aria_label("Bot token"),
                    )
                    .child(
                        Checkbox::new("remember")
                            .label("Keep me signed in (uses the system keyring)")
                            .checked(self.remember)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.remember = *checked;
                                cx.notify();
                            })),
                    )
                    .children(self.error.clone().map(|error| {
                        div()
                            .id("login-error")
                            .text_color(tokens.colors.danger)
                            .child(error)
                    }))
                    .child(
                        Button::new("sign-in")
                            .primary()
                            .label(if self.busy {
                                "Signing in…"
                            } else {
                                "Sign in"
                            })
                            .loading(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit(window, cx);
                            })),
                    )
                    .child(
                        Button::new("portal")
                            .link()
                            .label("Open the Developer Portal")
                            .on_click(|_, _, cx| cx.open_url(DEVELOPER_PORTAL)),
                    ),
            )
            .child(
                div()
                    .text_size(tokens.text.small)
                    .text_color(muted)
                    .child(format!(
                        "Version {}. Unofficial client, not affiliated with Discord.",
                        self.version
                    )),
            )
    }
}
