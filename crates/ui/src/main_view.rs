use std::collections::HashMap;

use freephoenix_model::{Channel, ChannelId, ChannelKind, Connection, Guild, GuildId, User};
use freephoenix_store::ChannelRow;
use gpui_kit::{
    component::{
        Sizable,
        button::{Button, ButtonVariants},
        tooltip::Tooltip,
    },
    prelude::*,
    *,
};

use crate::{
    Bridge, Command, Update,
    feed::{Feed, OpenChannel, OpenPicture, StructureChanged, symbol, unread_mark},
    format,
    pictures::{Look, Pictures},
    theme::{ActiveTokens, Tokens},
};

/// Servers on the left, then the channels of one of them, then the messages.
pub struct MainView {
    bridge: Bridge,
    pictures: Pictures,
    feed: Entity<Feed>,
    /// The picture that covers everything else.
    opened: Option<OpenPicture>,
    viewer_focus: FocusHandle,
    guild: Option<GuildId>,
    /// The channel to return to on each server.
    last_channels: HashMap<GuildId, ChannelId>,
    notice: Option<SharedString>,
    _events: [Subscription; 4],
}

impl MainView {
    pub fn new(
        bridge: Bridge,
        me: User,
        guilds: Vec<Guild>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let pictures = Pictures::new(bridge.clone(), window.scale_factor());
        let feed = {
            let (bridge, pictures) = (bridge.clone(), pictures.clone());
            cx.new(|cx| Feed::new(bridge, pictures, me, guilds, window, cx))
        };
        let open = cx.subscribe_in(&feed, window, |this, _, event: &OpenPicture, window, cx| {
            this.opened = Some(event.clone());
            this.viewer_focus.focus(window, cx);
            cx.notify();
        });
        let release = cx.on_release(|this, cx| this.pictures.clear(cx));
        let events = cx.subscribe_in(
            &feed,
            window,
            |this, _, _: &StructureChanged, window, cx| {
                this.choose_guild_if_needed(window, cx);
                cx.notify();
            },
        );
        let links = cx.subscribe_in(&feed, window, |this, feed, event, window, cx| {
            let OpenChannel(channel) = *event;
            let guild = feed.read(cx).state().channel(channel).map(|it| it.guild);
            if let Some(guild) = guild {
                this.guild = Some(guild);
                this.open_channel(guild, channel, window, cx);
            }
        });
        let mut this = Self {
            bridge,
            pictures,
            feed,
            opened: None,
            viewer_focus: cx.focus_handle(),
            guild: None,
            last_channels: HashMap::new(),
            notice: None,
            _events: [events, links, open, release],
        };
        this.choose_guild_if_needed(window, cx);
        this
    }

    pub fn set_me(&mut self, me: User, cx: &mut Context<Self>) {
        self.feed.update(cx, |feed, cx| feed.set_me(me, cx));
    }

    pub fn apply(&mut self, update: Update, window: &mut Window, cx: &mut Context<Self>) {
        let notice = self.feed.update(cx, |feed, cx| {
            match update {
                Update::Event(event) => feed.apply_event(event, cx),
                Update::Cached { channel, messages } => feed.cached(channel, messages, cx),
                Update::Newest { channel, result } => feed.newest_loaded(channel, result, cx),
                Update::Older { channel, result } => feed.older_loaded(channel, result, cx),
                Update::Sent {
                    channel,
                    pending,
                    result,
                } => feed.sent(channel, pending, result, cx),
                Update::Edited { message, result } => feed.edited(message, result, window, cx),
                Update::Picture { id, result } => self.pictures.loaded(&id, result, window, cx),
                Update::Threads { channel, result } => feed.threads_loaded(channel, result, cx),
                Update::ThreadCreated { channel, result } => {
                    return feed.thread_created(channel, result, window, cx);
                }
                Update::Members {
                    guild,
                    name,
                    members,
                } => feed.members_found(guild, name, members, cx),
                Update::Notice(text) => return Some(text),
                // The shell handles these.
                Update::SignedOut { .. } | Update::Restored { .. } | Update::SignedIn(_) => {}
            }
            None
        });
        if let Some(notice) = notice {
            self.notice = Some(notice.into());
        }
        cx.notify();
    }

    /// Opens something at the start and after the open server or channel
    /// disappeared.
    fn choose_guild_if_needed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let feed = self.feed.read(cx);
        let state = feed.state();
        let current = self.guild.filter(|guild| state.guild(*guild).is_some());
        let next = current.or_else(|| state.guilds().first().map(|guild| guild.id));
        if next != self.guild || (next.is_some() && feed.open_guild() != next) {
            self.guild = next;
            if let Some(guild) = next {
                self.open_guild(guild, window, cx);
            }
        }
    }

    fn open_guild(&mut self, guild: GuildId, window: &mut Window, cx: &mut Context<Self>) {
        self.guild = Some(guild);
        let rows = self.feed.read(cx).state().channel_rows(guild);
        let readable: Vec<&Channel> = rows
            .iter()
            .filter_map(|row| match row {
                ChannelRow::Channel(it) | ChannelRow::Thread(it) => Some(*it),
                ChannelRow::Category(_) => None,
            })
            .filter(|channel| channel.kind.can_open())
            .collect();
        let last = self.last_channels.get(&guild);
        let channel = last
            .filter(|last| readable.iter().any(|it| it.id == **last))
            .copied()
            .or_else(|| {
                let with_messages = readable.iter().find(|it| it.kind.has_timeline());
                Some(with_messages.or(readable.first())?.id)
            });
        match channel {
            Some(channel) => self.open_channel(guild, channel, window, cx),
            None => self.feed.update(cx, |feed, cx| feed.open(None, window, cx)),
        }
        cx.notify();
    }

    fn open_channel(
        &mut self,
        guild: GuildId,
        channel: ChannelId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.last_channels.insert(guild, channel);
        self.feed
            .update(cx, |feed, cx| feed.open(Some(channel), window, cx));
        cx.notify();
    }

    fn render_servers(&self, tokens: &Tokens, cx: &Context<Self>) -> impl IntoElement {
        let state = self.feed.read(cx).state();
        div()
            .id("servers")
            .w(tokens.size.server_bar)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap(tokens.spacing.small)
            .py(tokens.spacing.small)
            .overflow_y_scroll()
            .bg(tokens.colors.sidebar)
            .children(state.guilds().iter().map(|guild| {
                let id = guild.id;
                let name = SharedString::from(guild.name.clone());
                let selected = self.guild == Some(id);
                let side = tokens.size.server_button;
                let icon = guild.icon.as_ref();
                let icon = icon.map(|url| self.pictures.get(url, size(side, side)));
                let unread = !selected && state.is_guild_unread(guild);
                div()
                    .relative()
                    .flex_none()
                    .child(
                        div()
                            .id(("server", id.get()))
                            .size(tokens.size.server_button)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .rounded(tokens.radius.panel)
                            .map(|button| match selected {
                                true => button
                                    .bg(tokens.colors.accent)
                                    .text_color(tokens.colors.on_accent),
                                false => button
                                    .bg(tokens.colors.surface)
                                    .hover(|style| style.bg(tokens.colors.hover)),
                            })
                            .child(match icon {
                                Some(Look::Ready(image)) => img(image)
                                    .size_full()
                                    .rounded(tokens.radius.panel)
                                    .into_any_element(),
                                _ => format::initials(&guild.name).into_any_element(),
                            })
                            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_guild(id, window, cx);
                            })),
                    )
                    .when(unread, |item| {
                        item.child(unread_mark(tokens).absolute().top_0().right_0())
                    })
            }))
    }

    fn render_channels(&self, tokens: &Tokens, cx: &Context<Self>) -> impl IntoElement {
        let feed = self.feed.read(cx);
        let state = feed.state();
        let guild = self.guild.and_then(|guild| state.guild(guild));
        let rows = guild.map(|guild| state.channel_rows(guild.id));
        div()
            .w(tokens.size.channel_list)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(tokens.colors.surface)
            .child(
                div()
                    .h(tokens.size.header)
                    .flex_none()
                    .flex()
                    .items_center()
                    .px(tokens.spacing.medium)
                    .border_b_1()
                    .border_color(tokens.colors.border)
                    .text_size(tokens.text.heading)
                    .child(div().truncate().child(match guild {
                        Some(guild) => guild.name.clone(),
                        None => "No servers".to_owned(),
                    })),
            )
            .child(
                div()
                    .id("channels")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(tokens.spacing.small)
                    .children(
                        rows.into_iter()
                            .flatten()
                            .map(|row| self.render_channel_row(row, tokens, cx)),
                    ),
            )
            .child(self.render_account(tokens, cx))
    }

    fn render_channel_row(
        &self,
        row: ChannelRow<'_>,
        tokens: &Tokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let line = |channel: &Channel| {
            div()
                .id(("channel", channel.id.get()))
                .h(tokens.size.channel_row)
                .flex()
                .items_center()
                .gap(tokens.spacing.small)
                .px(tokens.spacing.small)
                .rounded(tokens.radius.control)
                .text_color(tokens.colors.text_muted)
        };
        let channel = match row {
            ChannelRow::Category(category) => {
                return line(category)
                    .mt(tokens.spacing.small)
                    .text_size(tokens.text.small)
                    .child(div().truncate().child(category.name.clone()))
                    .into_any_element();
            }
            ChannelRow::Channel(channel) | ChannelRow::Thread(channel) => channel,
        };
        let (id, guild) = (channel.id, channel.guild);
        let state = self.feed.read(cx).state();
        let name = div().flex_1().truncate().child(channel.name.clone());
        let line = line(channel)
            .when(channel.kind == ChannelKind::Thread, |line| {
                line.pl(tokens.spacing.large)
            })
            .child(symbol(channel.kind))
            .child(name);
        if !channel.kind.can_open() {
            return line
                .opacity(0.5)
                .tooltip(|window, cx| {
                    Tooltip::new("This kind of channel is not supported yet").build(window, cx)
                })
                .into_any_element();
        }
        let unread = state.is_unread(id);
        line.cursor_pointer()
            .hover(|style| style.bg(tokens.colors.hover))
            .when(unread, |line| {
                line.text_color(tokens.colors.text)
                    .child(unread_mark(tokens))
            })
            .when(state.open_channel() == Some(id), |line| {
                line.bg(tokens.colors.selected)
                    .text_color(tokens.colors.text)
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_channel(guild, id, window, cx);
            }))
            .into_any_element()
    }

    fn render_account(&self, tokens: &Tokens, cx: &Context<Self>) -> impl IntoElement {
        let state = self.feed.read(cx).state();
        let name = state.me().map(|me| me.display_name().to_owned());
        let status = match state.connection() {
            Some(Connection::Online) => "Online",
            Some(Connection::Reconnecting) => "Reconnecting…",
            Some(Connection::Connecting) | None => "Connecting…",
        };
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(tokens.spacing.small)
            .p(tokens.spacing.small)
            .border_t_1()
            .border_color(tokens.colors.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(name.unwrap_or_default()))
                    .child(
                        div()
                            .text_size(tokens.text.small)
                            .text_color(tokens.colors.text_muted)
                            .child(status),
                    ),
            )
            .child(
                Button::new("sign-out")
                    .label("Sign out")
                    .ghost()
                    .small()
                    .on_click(cx.listener(|this, _, _, _| this.bridge.send(Command::SignOut))),
            )
    }

    fn render_notice(&self, tokens: &Tokens, cx: &Context<Self>) -> Option<Div> {
        let notice = self.notice.clone()?;
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(tokens.spacing.medium)
                .px(tokens.spacing.medium)
                .py(tokens.spacing.small)
                .bg(tokens.colors.selected)
                .child(div().flex_1().min_w_0().child(notice))
                .child(
                    Button::new("close-notice")
                        .label("Close")
                        .ghost()
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.notice = None;
                            cx.notify();
                        })),
                ),
        )
    }
}

impl MainView {
    fn close_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.opened = None;
        self.feed.update(cx, |feed, cx| feed.focus(window, cx));
        cx.notify();
    }

    /// The opened picture over everything else.
    fn render_viewer(
        &self,
        tokens: &Tokens,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        let opened = self.opened.as_ref()?;
        let picture = &opened.picture;
        let space = window.viewport_size();
        // The line with the buttons is under the picture.
        let (width, height) = picture.fit(
            (space.width - tokens.spacing.large * 2.).into(),
            (space.height - tokens.spacing.large * 4.).into(),
        );
        // Changing the size of the window must not ask for a new picture every
        // time.
        let wanted = |side: f32, whole: u32| px((side / 256.).ceil() * 256.).min(px(whole as f32));
        let look = self.pictures.get(
            &picture.url,
            size(wanted(width, picture.width), wanted(height, picture.height)),
        );
        let place = div()
            .w(px(width))
            .h(px(height))
            .flex()
            .items_center()
            .justify_center();
        let url = opened.url.clone();
        Some(
            div()
                .id("viewer")
                .absolute()
                .inset_0()
                .occlude()
                .track_focus(&self.viewer_focus)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(tokens.spacing.medium)
                .bg(tokens.colors.backdrop)
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        this.close_picture(window, cx);
                    }
                }))
                .on_click(cx.listener(|this, _, window, cx| this.close_picture(window, cx)))
                .child(match look {
                    Look::Ready(image) => {
                        place.child(img(image).size_full().object_fit(ObjectFit::Contain))
                    }
                    Look::Loading => place.child("Loading…"),
                    Look::Failed => place.child("The picture cannot be loaded."),
                })
                .child(
                    div()
                        .max_w_full()
                        .px(tokens.spacing.large)
                        .flex()
                        .items_center()
                        .gap(tokens.spacing.small)
                        .child(div().min_w_0().truncate().child(opened.name.clone()))
                        .child(
                            Button::new("open-in-browser")
                                .label("Open in browser")
                                .small()
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    cx.open_url(&url);
                                }),
                        )
                        .child(
                            Button::new("close-picture")
                                .label("Close")
                                .small()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.close_picture(window, cx);
                                })),
                        ),
                ),
        )
    }
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        self.pictures.start_frame(window.scale_factor());
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .children(self.render_notice(&tokens, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.render_servers(&tokens, cx))
                    .child(self.render_channels(&tokens, cx))
                    .child(div().flex_1().min_w_0().h_full().child(self.feed.clone())),
            )
            .children(self.render_viewer(&tokens, window, cx))
    }
}
