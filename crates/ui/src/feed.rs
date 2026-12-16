use std::{collections::HashMap, ops::Range, time::Duration};

use freephoenix_model::{
    ChannelId, Connection, Event, Guild, GuildId, Message, MessageKind, Permissions, User,
};
use freephoenix_store::{Change, Pending, PendingId, Row, Splice, State, Timeline};
use gpui_kit::{
    component::{
        Sizable,
        button::{Button, ButtonVariants},
        input::{InputEvent, Textarea, TextareaState},
        message_scroller::{MessageScroller, MessageScrollerState},
    },
    prelude::*,
    *,
};
use jiff::{ZonedDateTime, tz::TimeZone};

use crate::{
    Bridge, Command, Page, format,
    theme::{ActiveTokens, Tokens},
};

/// Messages by one person in a row share a header for this long.
const GROUP_TIME: Duration = Duration::from_secs(7 * 60);

/// Older messages are requested when this many rows are left above.
const LOAD_MARGIN: usize = 15;

/// The open channel: its messages and the field to write in. Also owns the
/// [`State`], because most events end up here.
pub struct Feed {
    bridge: Bridge,
    state: State,
    list: Entity<MessageScrollerState>,
    composer: Entity<TextareaState>,
    /// Texts that were typed but not sent, by channel.
    drafts: HashMap<ChannelId, SharedString>,
    load_error: Option<SharedString>,
    older_failed: bool,
    zone: TimeZone,
    _events: Subscription,
}

/// Servers, channels or the connection changed.
pub struct StructureChanged;

impl EventEmitter<StructureChanged> for Feed {}

impl Feed {
    pub fn new(
        bridge: Bridge,
        me: User,
        guilds: Vec<Guild>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .submit_on_enter(true)
        });
        let events = cx.subscribe_in(&composer, window, |this, _, event, window, cx| {
            match event {
                // Shift+Enter starts a new line.
                InputEvent::PressEnter { shift: false, .. } => this.send(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }
        });
        Self {
            bridge,
            state: State::restore(me, guilds),
            list: cx.new(|cx| {
                MessageScrollerState::new(0, cx)
                    .with_alignment(ListAlignment::Bottom)
                    .with_uniform_item_height(cx.tokens().size.message_estimate)
            }),
            composer,
            drafts: HashMap::new(),
            load_error: None,
            older_failed: false,
            zone: TimeZone::system(),
            _events: events,
        }
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn set_me(&mut self, me: User, cx: &mut Context<Self>) {
        self.state.set_me(me);
        cx.emit(StructureChanged);
        cx.notify();
    }

    fn open_timeline(&self) -> Option<&Timeline> {
        self.state.timeline(self.state.open_channel()?)
    }

    /// Shows a channel, or nothing.
    pub fn open(
        &mut self,
        channel: Option<ChannelId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let old = self.state.open_channel();
        if old == channel {
            return;
        }
        if let Some(old) = old {
            let draft = self.composer.read(cx).value();
            self.drafts.insert(old, draft);
        }
        self.state.open(channel);
        self.load_error = None;
        self.older_failed = false;

        if let Some(channel) = channel {
            let placeholder = match self.state.channel(channel) {
                Some(channel) => format!("Message #{}", channel.name),
                None => String::new(),
            };
            let draft = self.drafts.remove(&channel).unwrap_or_default();
            self.composer.update(cx, |composer, cx| {
                composer.set_placeholder(placeholder, window, cx);
                composer.set_value(draft, window, cx);
                composer.focus(window, cx);
            });
        }
        self.reset_list(cx);
        self.load_newest(cx);
        cx.emit(StructureChanged);
        cx.notify();
    }

    fn reset_list(&mut self, cx: &mut Context<Self>) {
        let count = self.open_timeline().map_or(0, Timeline::len);
        self.list.update(cx, |list, cx| list.reset(count, cx));
    }

    fn load_newest(&mut self, cx: &mut Context<Self>) {
        if let Some(channel) = self.state.open_channel()
            && self.state.timeline_mut(channel).start_loading_newest()
        {
            self.load_error = None;
            self.bridge.send(Command::LoadNewest(channel));
            cx.notify();
        }
    }

    fn load_older(&mut self, cx: &mut Context<Self>) {
        if let Some(channel) = self.state.open_channel()
            && let Some(before) = self.state.timeline_mut(channel).start_loading_older()
        {
            self.older_failed = false;
            self.bridge.send(Command::LoadOlder { channel, before });
            self.remeasure(0..1, cx);
        }
    }

    fn remeasure(&mut self, rows: Range<usize>, cx: &mut Context<Self>) {
        self.list.update(cx, |list, cx| {
            let count = list.item_count();
            let rows = rows.start.min(count)..rows.end.min(count);
            if !rows.is_empty() {
                list.remeasure_items(rows, cx);
            }
        });
        cx.notify();
    }

    fn splice(&mut self, channel: ChannelId, splice: Option<Splice>, cx: &mut Context<Self>) {
        let Some(Splice { range, count }) = splice else {
            return;
        };
        if self.state.open_channel() != Some(channel) {
            return;
        }
        let old_len = self.list.read(cx).item_count();
        if range == (0..old_len) {
            self.reset_list(cx);
        } else {
            let end = range.start + count;
            self.list
                .update(cx, |list, cx| list.splice(range, count, cx));
            // The header of the next message depends on the one before it.
            self.remeasure(end..end + 1, cx);
        }
        cx.notify();
    }

    pub fn apply_event(&mut self, event: Event, cx: &mut Context<Self>) {
        let was_open = self.state.open_channel();
        let came_online = event == Event::Connection(Connection::Online);
        match self.state.apply(event) {
            Change::Nothing => {}
            Change::Rows(splice) => {
                if let Some(channel) = was_open {
                    self.splice(channel, splice, cx);
                }
            }
            Change::Session => {
                self.load_newest(cx);
                cx.emit(StructureChanged);
                cx.notify();
            }
            Change::Connection | Change::Structure => {
                if self.state.open_channel() != was_open {
                    self.reset_list(cx);
                }
                // A request may have failed while there was no connection.
                if came_online {
                    self.load_newest(cx);
                }
                cx.emit(StructureChanged);
                cx.notify();
            }
        }
    }

    pub fn cached(&mut self, channel: ChannelId, messages: Vec<Message>, cx: &mut Context<Self>) {
        let splice = self.state.timeline_mut(channel).fill_from_cache(messages);
        self.splice(channel, splice, cx);
    }

    pub fn newest_loaded(
        &mut self,
        channel: ChannelId,
        result: Result<Page, String>,
        cx: &mut Context<Self>,
    ) {
        let timeline = self.state.timeline_mut(channel);
        match result {
            Ok(page) => {
                let splice = timeline.newest_loaded(page.messages, page.has_older);
                self.splice(channel, splice, cx);
                self.remeasure(0..1, cx);
            }
            Err(error) => {
                timeline.newest_failed();
                if self.state.open_channel() == Some(channel) {
                    self.load_error = Some(error.into());
                }
                cx.notify();
            }
        }
    }

    pub fn older_loaded(
        &mut self,
        channel: ChannelId,
        result: Result<Page, String>,
        cx: &mut Context<Self>,
    ) {
        let timeline = self.state.timeline_mut(channel);
        match result {
            Ok(page) => {
                let splice = timeline.older_loaded(page.messages, page.has_older);
                self.splice(channel, splice, cx);
            }
            Err(_) => {
                timeline.older_failed();
                self.older_failed |= self.state.open_channel() == Some(channel);
            }
        }
        self.remeasure(0..1, cx);
    }

    pub fn sent(
        &mut self,
        channel: ChannelId,
        pending: PendingId,
        result: Result<Box<Message>, String>,
        cx: &mut Context<Self>,
    ) {
        let timeline = self.state.timeline_mut(channel);
        let splice = match result {
            Ok(message) => timeline.confirm_pending(pending, *message),
            Err(error) => timeline.fail_pending(pending, error),
        };
        self.splice(channel, splice, cx);
    }

    fn can_send(&self) -> bool {
        self.state.open_channel().is_some_and(|channel| {
            self.state
                .permissions(channel)
                .contains(Permissions::SEND_MESSAGES)
        })
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self.state.open_channel().filter(|_| self.can_send()) else {
            return;
        };
        let content = self.composer.read(cx).value().trim().to_owned();
        if content.is_empty() || content.chars().count() > Message::MAX_CHARS {
            return;
        }
        self.composer
            .update(cx, |composer, cx| composer.set_value("", window, cx));
        let (pending, splice) = self
            .state
            .timeline_mut(channel)
            .add_pending(content.clone());
        self.splice(channel, Some(splice), cx);
        self.list.update(cx, |list, cx| list.scroll_to_end(cx));
        self.bridge.send(Command::Send {
            channel,
            pending,
            content,
        });
    }

    fn retry(&mut self, pending: PendingId, cx: &mut Context<Self>) {
        if let Some(channel) = self.state.open_channel()
            && let Some((content, splice)) = self.state.timeline_mut(channel).retry_pending(pending)
        {
            self.splice(channel, Some(splice), cx);
            self.bridge.send(Command::Send {
                channel,
                pending,
                content,
            });
        }
    }

    fn discard(&mut self, pending: PendingId, cx: &mut Context<Self>) {
        if let Some(channel) = self.state.open_channel() {
            let splice = self.state.timeline_mut(channel).discard_pending(pending);
            self.splice(channel, splice, cx);
        }
    }

    fn render_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = cx.tokens().clone();
        let Some(timeline) = self.open_timeline() else {
            return Empty.into_any_element();
        };
        if index < LOAD_MARGIN && !timeline.is_complete() && !self.older_failed {
            // The list is being laid out now, so the request waits for the end
            // of the frame.
            cx.defer_in(window, |this, _, cx| this.load_older(cx));
        }
        let Some(row) = timeline.row(index) else {
            return Empty.into_any_element();
        };
        let content = match row {
            Row::Message(message) => {
                let previous = index
                    .checked_sub(1)
                    .and_then(|index| timeline.row(index))
                    .and_then(|row| match row {
                        Row::Message(message) => Some(message),
                        Row::Pending(_) => None,
                    });
                self.render_message(message, previous, &tokens)
                    .into_any_element()
            }
            Row::Pending(pending) => self.render_pending(pending, &tokens, cx).into_any_element(),
        };
        div()
            .when(index == 0, |row| row.children(self.render_top(&tokens, cx)))
            .child(content)
            .into_any_element()
    }

    /// What is above the first message.
    fn render_top(&self, tokens: &Tokens, cx: &Context<Self>) -> Option<AnyElement> {
        let timeline = self.open_timeline()?;
        let line = div()
            .flex()
            .justify_center()
            .p(tokens.spacing.medium)
            .text_color(tokens.colors.text_muted);
        if timeline.is_complete() {
            Some(line.child("This is the beginning.").into_any_element())
        } else if self.older_failed {
            let button = Button::new("retry-older")
                .label("Cannot load older messages. Try again")
                .small()
                .on_click(cx.listener(|this, _, _, cx| this.load_older(cx)));
            Some(line.child(button).into_any_element())
        } else if timeline.is_loading_older() {
            Some(line.child("Loading…").into_any_element())
        } else {
            None
        }
    }

    fn render_message(
        &self,
        message: &Message,
        previous: Option<&Message>,
        tokens: &Tokens,
    ) -> Div {
        let time = format::local_time(message.sent_at_ms, &self.zone);
        let new_day = previous.is_none_or(|previous| {
            format::local_time(previous.sent_at_ms, &self.zone).date() != time.date()
        });
        let grouped = !new_day
            && message.kind == MessageKind::Regular
            && message.reply_to.is_none()
            && previous.is_some_and(|previous| {
                previous.kind == MessageKind::Regular
                    && previous.author.id == message.author.id
                    && message.sent_at_ms - previous.sent_at_ms < GROUP_TIME.as_millis() as i64
            });
        let separator = new_day.then(|| {
            let today = ZonedDateTime::now()
                .with_time_zone(self.zone.clone())
                .date();
            let line = || div().flex_1().h(px(1.)).bg(tokens.colors.border);
            div()
                .flex()
                .items_center()
                .gap(tokens.spacing.small)
                .px(tokens.spacing.medium)
                .pt(tokens.spacing.medium)
                .text_size(tokens.text.small)
                .text_color(tokens.colors.text_muted)
                .child(line())
                .child(format::day(time.date(), today))
                .child(line())
        });

        let body = match notice(message) {
            Some(notice) => div()
                .text_color(tokens.colors.text_muted)
                .child(notice.to_owned()),
            None => message_body(message, tokens),
        };
        let body = body.when(message.edited, |body| {
            body.child(small_note("(edited)", tokens))
        });
        div().children(separator).child(message_layout(
            (!grouped).then(|| Header {
                name: message.author_name(),
                is_bot: message.author.bot,
                time: format::clock(&time),
            }),
            body,
            tokens,
        ))
    }

    fn render_pending(&self, pending: &Pending, tokens: &Tokens, cx: &Context<Self>) -> Div {
        let id = pending.id;
        let text = div()
            .text_color(tokens.colors.text_muted)
            .child(pending.content.clone());
        let body = match &pending.error {
            None => text.child(small_note("Sending…", tokens)),
            Some(error) => text.child(
                div()
                    .flex()
                    .items_center()
                    .gap(tokens.spacing.small)
                    .text_size(tokens.text.small)
                    .text_color(tokens.colors.danger)
                    .child(format!("Not sent: {error}"))
                    .child(
                        Button::new("retry")
                            .label("Try again")
                            .xsmall()
                            .on_click(cx.listener(move |this, _, _, cx| this.retry(id, cx))),
                    )
                    .child(
                        Button::new("discard")
                            .label("Delete")
                            .ghost()
                            .xsmall()
                            .on_click(cx.listener(move |this, _, _, cx| this.discard(id, cx))),
                    ),
            ),
        };
        let header = self.state.me().map(|me| Header {
            name: me.display_name(),
            is_bot: me.bot,
            time: String::new(),
        });
        message_layout(header, body, tokens)
    }

    fn render_header(&self, tokens: &Tokens) -> Option<Div> {
        let channel = self.state.channel(self.state.open_channel()?)?;
        Some(
            div()
                .h(tokens.size.header)
                .flex_none()
                .flex()
                .items_center()
                .gap(tokens.spacing.medium)
                .px(tokens.spacing.medium)
                .border_b_1()
                .border_color(tokens.colors.border)
                .child(
                    div()
                        .flex_none()
                        .text_size(tokens.text.heading)
                        .child(format!("# {}", channel.name)),
                )
                .children(channel.topic.as_ref().map(|topic| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(tokens.colors.text_muted)
                        .child(topic.replace('\n', " "))
                })),
        )
    }

    fn render_composer(&self, tokens: &Tokens, cx: &Context<Self>) -> Div {
        let panel = div().flex_none().p(tokens.spacing.medium);
        if !self.can_send() {
            return panel
                .text_color(tokens.colors.text_muted)
                .child("You have no permission to write in this channel.");
        }
        let length = self.composer.read(cx).value().trim().chars().count();
        let left = Message::MAX_CHARS as i64 - length as i64;
        panel
            .child(Textarea::new(&self.composer).aria_label("Message"))
            .when(left < 200, |panel| {
                panel.child(
                    div()
                        .pt(tokens.spacing.tiny)
                        .text_size(tokens.text.small)
                        .text_color(if left < 0 {
                            tokens.colors.danger
                        } else {
                            tokens.colors.text_muted
                        })
                        .child(if left < 0 {
                            format!("Too long by {} characters", -left)
                        } else {
                            format!("{left} characters left")
                        }),
                )
            })
    }

    fn render_list(&self, tokens: &Tokens, cx: &Context<Self>) -> AnyElement {
        let center = || {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(tokens.spacing.small)
                .text_color(tokens.colors.text_muted)
        };
        let Some(timeline) = self.open_timeline() else {
            return center().child("Choose a channel.").into_any_element();
        };
        let error = self.load_error.clone().map(|error| {
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(tokens.spacing.small)
                .p(tokens.spacing.small)
                .text_color(tokens.colors.danger)
                .child(format!("Cannot load messages: {error}."))
                .child(
                    Button::new("retry-newest")
                        .label("Try again")
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| this.load_newest(cx))),
                )
        });
        if timeline.is_empty() {
            return center()
                .map(|center| match error {
                    Some(error) => center.child(error),
                    None if timeline.is_live() => center.child("There are no messages yet."),
                    None => center.child("Loading…"),
                })
                .into_any_element();
        }
        let this = cx.entity();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .children(error)
            .child(
                div().flex_1().min_h_0().child(
                    MessageScroller::new(
                        "messages",
                        self.list.clone(),
                        move |index, window, cx| {
                            this.update(cx, |this, cx| this.render_row(index, window, cx))
                        },
                    )
                    .with_row_style(StyleRefinement::default().p_0()),
                ),
            )
            .into_any_element()
    }
}

impl Render for Feed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(tokens.colors.background)
            .children(self.render_header(&tokens))
            .child(self.render_list(&tokens, cx))
            .when(self.state.open_channel().is_some(), |feed| {
                feed.child(self.render_composer(&tokens, cx))
            })
    }
}

impl Feed {
    /// The server of the open channel.
    pub fn open_guild(&self) -> Option<GuildId> {
        let channel = self.state.channel(self.state.open_channel()?)?;
        Some(channel.guild)
    }
}

struct Header<'a> {
    name: &'a str,
    is_bot: bool,
    time: String,
}

/// An avatar and a name with the text under it, or only the text in line with
/// the one above.
fn message_layout(header: Option<Header<'_>>, body: Div, tokens: &Tokens) -> Div {
    let has_header = header.is_some();
    let left = div().w(tokens.size.avatar).flex_none();
    let left = match &header {
        Some(header) => left.child(
            div()
                .size(tokens.size.avatar)
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(tokens.colors.selected)
                .text_color(tokens.colors.text)
                .child(format::initials(header.name)),
        ),
        None => left,
    };
    div()
        .flex()
        .gap(tokens.spacing.medium)
        .px(tokens.spacing.medium)
        .pt(if has_header {
            tokens.spacing.medium
        } else {
            tokens.spacing.tiny
        })
        .child(left)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .children(header.map(|header| {
                    div()
                        .flex()
                        .items_baseline()
                        .gap(tokens.spacing.small)
                        .child(
                            div()
                                .text_color(tokens.colors.accent)
                                .child(header.name.to_owned()),
                        )
                        .when(header.is_bot, |line| line.child(small_note("BOT", tokens)))
                        .child(small_note(header.time, tokens))
                }))
                .child(body),
        )
}

fn small_note(text: impl Into<SharedString>, tokens: &Tokens) -> Div {
    div()
        .text_size(tokens.text.small)
        .text_color(tokens.colors.text_muted)
        .child(text.into())
}

fn message_body(message: &Message, tokens: &Tokens) -> Div {
    let muted = |text: String| div().text_color(tokens.colors.text_muted).child(text);
    let is_bare = message.content.is_empty()
        && message.attachments.is_empty()
        && message.stickers.is_empty()
        && message.embed_count == 0;
    div()
        .children(message.reply_to.as_ref().map(|reply| {
            div()
                .truncate()
                .text_size(tokens.text.small)
                .text_color(tokens.colors.text_muted)
                .child(format!(
                    "Reply to {}: {}",
                    reply.author_name,
                    reply.content.replace('\n', " ")
                ))
        }))
        .when(!message.content.is_empty(), |body| {
            body.child(message.content.clone())
        })
        .children(message.attachments.iter().map(|file| {
            muted(format!(
                "Attachment: {} ({})",
                file.file_name,
                format::file_size(file.size)
            ))
        }))
        .children(
            message
                .stickers
                .iter()
                .map(|name| muted(format!("Sticker: {name}"))),
        )
        .when(message.embed_count > 0, |body| {
            body.child(muted("Embeds are not shown in this version.".to_owned()))
        })
        .when(is_bare, |body| {
            body.child(muted("No text is available.".to_owned()))
        })
}

fn notice(message: &Message) -> Option<&'static str> {
    match message.kind {
        MessageKind::Regular => None,
        MessageKind::Joined => Some("joined the server."),
        MessageKind::Boosted => Some("boosted the server."),
        MessageKind::Pinned => Some("pinned a message."),
        MessageKind::ThreadCreated => Some("started a thread."),
        MessageKind::OtherNotice => Some("This notice is not shown in this version."),
    }
}
