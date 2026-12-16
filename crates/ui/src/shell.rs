use gpui_kit::{prelude::*, *};

use crate::{Bridge, Update, login::Login, main_view::MainView, theme::ActiveTokens};

/// The content of the main window: signing in, or everything else.
pub struct Shell {
    bridge: Bridge,
    version: SharedString,
    page: Page,
    _updates: Task<()>,
}

enum Page {
    /// The system keyring is being read. It can take long when the system asks
    /// the user to unlock it.
    Starting,
    Login(Entity<Login>),
    Main(Entity<MainView>),
}

impl Shell {
    pub fn new(
        bridge: Bridge,
        version: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let updates = bridge.updates.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(update) = updates.recv().await {
                let result = this.update_in(cx, |this, window, cx| {
                    this.apply(update, window, cx);
                    // Everything that is waiting goes into the same frame.
                    while let Ok(update) = updates.try_recv() {
                        this.apply(update, window, cx);
                    }
                });
                if result.is_err() {
                    return;
                }
            }
        });
        Self {
            bridge,
            version: version.into(),
            page: Page::Starting,
            _updates: task,
        }
    }

    fn apply(&mut self, update: Update, window: &mut Window, cx: &mut Context<Self>) {
        match update {
            Update::SignedOut { reason } => {
                let (bridge, version) = (self.bridge.clone(), self.version.clone());
                let login = cx.new(|cx| Login::new(bridge, version, reason, window, cx));
                self.page = Page::Login(login);
                cx.notify();
            }
            Update::Restored { me, guilds } => self.show_main(me, guilds, window, cx),
            Update::SignedIn(me) => match &self.page {
                Page::Main(view) => view.update(cx, |view, cx| view.set_me(me, cx)),
                _ => self.show_main(me, Vec::new(), window, cx),
            },
            update => {
                if let Page::Main(view) = &self.page {
                    view.update(cx, |view, cx| view.apply(update, window, cx));
                }
            }
        }
    }

    fn show_main(
        &mut self,
        me: freephoenix_model::User,
        guilds: Vec<freephoenix_model::Guild>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bridge = self.bridge.clone();
        let view = cx.new(|cx| MainView::new(bridge, me, guilds, window, cx));
        self.page = Page::Main(view);
        cx.notify();
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens();
        div()
            .id("shell")
            .size_full()
            .bg(tokens.colors.background)
            .text_color(tokens.colors.text)
            .text_size(tokens.text.body)
            .child(match &self.page {
                Page::Starting => div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(tokens.colors.text_muted)
                    .child("Looking for a saved sign-in…")
                    .into_any_element(),
                Page::Login(login) => login.clone().into_any_element(),
                Page::Main(view) => view.clone().into_any_element(),
            })
    }
}
