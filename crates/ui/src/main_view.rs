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
    feed::{Feed, OpenChannel, StructureChanged},
    format,
    theme::{ActiveTokens, Tokens},
};

/// Servers on the left, then the channels of one of them, then the messages.
pub struct MainView {
    bridge: Bridge,
    feed: Entity<Feed>,
    guild: Option<GuildId>,
    /// The channel to return to on each server.
    last_channels: HashMap<GuildId, ChannelId>,
    notice: Option<SharedString>,
    _events: [Subscription; 2],
}

impl MainView {
    pub fn new(
        bridge: Bridge,
        me: User,
        guilds: Vec<Guild>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let feed = cx.new(|cx| Feed::new(bridge.clone(), me, guilds, window, cx));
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
            feed,
            guild: None,
            last_channels: HashMap::new(),
            notice: None,
            _events: [events, links],
        };
        this.choose_guild_if_needed(window, cx);
        this
    }

    pub fn set_me(&mut self, me: User, cx: &mut Context<Self>) {
        self.feed.update(cx, |feed, cx| feed.set_me(me, cx));
    }

    pub fn apply(&mut self, update: Update, window: &mut Window, cx: &mut Context<Self>) {
        self.feed.update(cx, |feed, cx| match update {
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
            Update::Notice(text) => {
                self.notice = Some(text.into());
                cx.notify();
            }
            // The shell handles these.
            Update::SignedOut { .. } | Update::Restored { .. } | Update::SignedIn(_) => {}
        });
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
        let readable: Vec<ChannelId> = rows
            .iter()
            .filter_map(|row| match row {
                ChannelRow::Channel(channel) if channel.kind.has_timeline() => Some(channel.id),
                _ => None,
            })
            .collect();
        let last = self.last_channels.get(&guild);
        let channel = last
            .filter(|last| readable.contains(last))
            .or_else(|| readable.first());
        match channel.copied() {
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
                            .child(format::initials(&guild.name))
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
            ChannelRow::Channel(channel) => channel,
        };
        let (id, guild) = (channel.id, channel.guild);
        let state = self.feed.read(cx).state();
        let name = div().flex_1().truncate().child(channel.name.clone());
        let symbol = match channel.kind {
            ChannelKind::Voice => "♪",
            _ => "#",
        };
        let line = line(channel).child(symbol).child(name);
        if !channel.kind.has_timeline() {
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

fn unread_mark(tokens: &Tokens) -> Div {
    div()
        .size(tokens.size.unread_mark)
        .flex_none()
        .rounded_full()
        .bg(tokens.colors.accent)
}

impl Render for MainView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        div()
            .size_full()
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
    }
}
