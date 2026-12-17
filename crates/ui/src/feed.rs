mod attached;
mod mentions;
mod reactions;
mod threads;
mod uploads;

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

use freephoenix_model::{
    ChannelId, ChannelKind, Connection, Emoji, Event, Guild, GuildId, Member, Message, MessageId,
    MessageKind, Permissions, Picture, Reply, ReplyPreview, Upload, User, UserId,
};
use freephoenix_store::{Change, Pending, PendingId, Row, Splice, State, Timeline};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, IconName, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        input::{
            Escape, IndentInline, InputContent, InputEvent, InputState, MoveDown, MoveUp, Textarea,
            TextareaState,
        },
        menu::{ContextMenuExt, PopupMenuItem},
        message_scroller::{MessageScroller, MessageScrollerState},
    },
    prelude::*,
    *,
};
use jiff::{ZonedDateTime, tz::TimeZone};

pub use self::threads::{symbol, unread_mark};
use self::{
    mentions::Choosing,
    reactions::{EmojiUse, Picking, Typist},
    threads::{Archives, Creation},
};
use crate::{
    Bridge, Command, Page,
    emoji_picker::render_emoji,
    format,
    pictures::Pictures,
    rich_text::{Click, ClickListener, Names, RichText, plain_line},
    theme::{ActiveTokens, Tokens},
};

/// Messages by one person in a row share a header for this long.
const GROUP_TIME: Duration = Duration::from_secs(7 * 60);

/// Older messages are requested when this many rows are left above.
const LOAD_MARGIN: usize = 15;

/// How long a message stays marked after jumping to it.
const MARK_TIME: Duration = Duration::from_millis(1500);

/// The open channel: its messages and the field to write in. Also owns the
/// [`State`], because most events end up here.
pub struct Feed {
    bridge: Bridge,
    pictures: Pictures,
    state: State,
    list: Entity<MessageScrollerState>,
    composer: Entity<TextareaState>,
    /// Texts that were typed but not sent, by channel.
    drafts: HashMap<ChannelId, InputContent>,
    /// The title of a new post in a forum.
    title: Entity<InputState>,
    draft_titles: HashMap<ChannelId, SharedString>,
    /// Files for the next message.
    files: Vec<Upload>,
    draft_files: HashMap<ChannelId, Vec<Upload>>,
    /// Why a file was not taken.
    files_note: Option<SharedString>,
    writing: Writing,
    revealed_spoilers: HashSet<(MessageId, u32)>,
    /// Attachments by their position in the message.
    revealed_files: HashSet<(MessageId, usize)>,
    /// The message that the user just jumped to.
    marked: Option<MessageId>,
    load_error: Option<SharedString>,
    older_failed: bool,
    /// The list of emoji, while it is open.
    picking: Option<Picking>,
    /// People, roles or channels to choose from, while one is being written.
    choosing: Option<Choosing>,
    /// People that the server was asked for.
    members: HashMap<GuildId, Vec<Member>>,
    searched: HashSet<(GuildId, String)>,
    /// The ones that the user mentioned, with the names for the field.
    people: HashMap<UserId, String>,
    /// The threads of the channel are shown instead of its messages.
    browsing: bool,
    archives: Archives,
    creation: Creation,
    typists: Vec<Typist>,
    typing_reports: u64,
    /// When the others were last told that the user is writing, and where.
    typing_told: Option<(ChannelId, Instant)>,
    zone: TimeZone,
    _events: [Subscription; 3],
}

/// What the text in the field will become.
#[derive(Debug, PartialEq)]
enum Writing {
    New,
    Reply(Reply),
    /// The name of a new thread that begins with a message.
    Thread(MessageId),
    /// A new text for an old message. The text in the field stays until
    /// Discord accepts it.
    Edit {
        message: MessageId,
        is_saving: bool,
        error: Option<String>,
    },
}

/// The user clicked the name of a channel in a message.
pub struct OpenChannel(pub ChannelId);

impl EventEmitter<OpenChannel> for Feed {}

/// The user wants to see a picture larger.
#[derive(Clone)]
pub struct OpenPicture {
    pub picture: Picture,
    /// Where it came from.
    pub url: String,
    pub name: SharedString,
}

impl EventEmitter<OpenPicture> for Feed {}

/// Servers, channels or the connection changed.
pub struct StructureChanged;

impl EventEmitter<StructureChanged> for Feed {}

impl Feed {
    pub fn new(
        bridge: Bridge,
        pictures: Pictures,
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
                InputEvent::PressEnter { shift: false, .. } => {
                    if !this.choose(window, cx) {
                        this.send(window, cx);
                    }
                }
                InputEvent::Change => {
                    this.report_typing(cx);
                    this.look_for_mention(cx);
                    cx.notify();
                }
                _ => {}
            }
        });
        let cursor = cx.observe(&composer, |this, _, cx| this.cursor_moved(cx));
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Title of a new post"));
        let title_events = cx.subscribe_in(&title, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.focus(window, cx);
            }
        });
        Self {
            bridge,
            pictures,
            state: State::restore(me, guilds),
            list: cx.new(|cx| {
                MessageScrollerState::new(0, cx)
                    .with_alignment(ListAlignment::Bottom)
                    .with_uniform_item_height(cx.tokens().size.message_estimate)
            }),
            composer,
            drafts: HashMap::new(),
            title,
            draft_titles: HashMap::new(),
            files: Vec::new(),
            draft_files: HashMap::new(),
            files_note: None,
            writing: Writing::New,
            revealed_spoilers: HashSet::new(),
            revealed_files: HashSet::new(),
            marked: None,
            load_error: None,
            older_failed: false,
            picking: None,
            choosing: None,
            members: HashMap::new(),
            searched: HashSet::new(),
            people: HashMap::new(),
            browsing: false,
            archives: HashMap::new(),
            creation: Creation::Idle,
            typists: Vec::new(),
            typing_reports: 0,
            typing_told: None,
            zone: TimeZone::system(),
            _events: [events, cursor, title_events],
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
            self.keep_draft(old, cx);
            self.draft_files
                .insert(old, std::mem::take(&mut self.files));
            let title = self.title.read(cx).value();
            if self.in_forum() && !title.is_empty() {
                self.draft_titles.insert(old, title);
            }
        }
        self.files = channel
            .and_then(|channel| self.draft_files.remove(&channel))
            .unwrap_or_default();
        self.files_note = None;
        self.picking = None;
        self.choosing = None;
        self.browsing = false;
        self.creation = Creation::Idle;
        self.writing = Writing::New;
        self.pictures.retry_failed();
        self.state.open(channel);
        self.load_error = None;
        self.older_failed = false;

        if let Some(channel) = channel {
            let placeholder = match self.state.channel(channel) {
                Some(channel) => match channel.kind {
                    ChannelKind::Forum => "Text of a new post".to_owned(),
                    ChannelKind::Thread => format!("Message {}", channel.name),
                    _ => format!("Message #{}", channel.name),
                },
                None => String::new(),
            };
            self.composer.update(cx, |composer, cx| {
                composer.set_placeholder(placeholder, window, cx);
            });
            let title = self.draft_titles.remove(&channel).unwrap_or_default();
            self.set_title(&title, window, cx);
            self.restore_draft(window, cx);
        }
        self.reset_list(cx);
        self.load_newest(cx);
        self.start_loading_threads(cx);
        cx.emit(StructureChanged);
        cx.notify();
    }

    /// Puts the text aside. While a message is being edited its draft is
    /// already there.
    fn keep_draft(&mut self, channel: ChannelId, cx: &App) {
        if !matches!(self.writing, Writing::Edit { .. } | Writing::Thread(_)) {
            let draft = self.composer.read(cx).content();
            self.drafts.insert(channel, draft);
        }
    }

    fn restore_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self
            .state
            .open_channel()
            .and_then(|channel| self.drafts.remove(&channel))
            .unwrap_or_else(|| "".into());
        self.set_text(draft, window, cx);
    }

    /// Fills the field and puts the cursor after the text.
    fn set_text(
        &mut self,
        text: impl Into<InputContent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        self.composer.update(cx, |composer, cx| {
            let end = text.text().len();
            composer.set_value(text, window, cx);
            composer.set_selected_range(end..end, cx);
            composer.focus(window, cx);
        });
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |composer, cx| composer.focus(window, cx));
    }

    fn message(&self, id: MessageId) -> Option<&Message> {
        Some(self.open_timeline()?.find(id)?.1)
    }

    fn start_reply(&mut self, id: MessageId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(message) = self.message(id).filter(|_| self.can_send()) else {
            return;
        };
        let reply = Reply {
            message: id,
            preview: Some(ReplyPreview {
                author_name: message.author_name().to_owned(),
                content: message.content.clone(),
            }),
        };
        if matches!(self.writing, Writing::Edit { .. } | Writing::Thread(_)) {
            self.restore_draft(window, cx);
        }
        self.writing = Writing::Reply(reply);
        self.composer
            .update(cx, |composer, cx| composer.focus(window, cx));
        cx.notify();
    }

    fn start_edit(&mut self, id: MessageId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(message) = self.message(id).filter(|it| self.state.can_edit(it)) else {
            return;
        };
        let text = self.with_names(&message.content, Some(message));
        let channel = message.channel;
        self.keep_draft(channel, cx);
        self.writing = Writing::Edit {
            message: id,
            is_saving: false,
            error: None,
        };
        self.set_text(text, window, cx);
    }

    /// Back to a new message. Says whether there was something to cancel.
    fn cancel_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match std::mem::replace(&mut self.writing, Writing::New) {
            Writing::New => return false,
            Writing::Reply(_) => cx.notify(),
            Writing::Edit { .. } | Writing::Thread(_) => self.restore_draft(window, cx),
        }
        true
    }

    /// Up in an empty field edits the last own message.
    fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.writing != Writing::New || !self.composer.read(cx).value().is_empty() {
            return false;
        }
        let last = self
            .state
            .me()
            .and_then(|me| self.open_timeline()?.last_by(me.id))
            .map(|message| message.id);
        match last {
            Some(id) => self.start_edit(id, window, cx),
            None => return false,
        }
        true
    }

    fn save_edit(&mut self, content: String, window: &mut Window, cx: &mut Context<Self>) {
        let Writing::Edit {
            message: id,
            is_saving: false,
            ..
        } = self.writing
        else {
            return;
        };
        if content.is_empty() {
            self.ask_to_delete(id, window, cx);
            return;
        }
        let Some(message) = self.message(id) else {
            self.writing = Writing::Edit {
                message: id,
                is_saving: false,
                error: Some("this message is gone".to_owned()),
            };
            cx.notify();
            return;
        };
        if message.content == content {
            self.cancel_writing(window, cx);
            return;
        }
        self.bridge.send(Command::Edit {
            channel: message.channel,
            message: id,
            content,
        });
        self.writing = Writing::Edit {
            message: id,
            is_saving: true,
            error: None,
        };
        cx.notify();
    }

    pub fn edited(
        &mut self,
        id: MessageId,
        result: Result<(), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The user may be doing something else by now.
        let Writing::Edit {
            message,
            is_saving,
            error,
        } = &mut self.writing
        else {
            return;
        };
        if *message != id || !*is_saving {
            return;
        }
        match result {
            Ok(()) => {
                self.cancel_writing(window, cx);
            }
            Err(reason) => {
                *is_saving = false;
                *error = Some(reason);
                cx.notify();
            }
        }
    }

    fn ask_to_delete(&mut self, id: MessageId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(message) = self.message(id).filter(|it| self.state.can_delete(it)) else {
            return;
        };
        let channel = message.channel;
        let text = plain_line(&message.content, &self.names(Some(message)));
        let text = if text.is_empty() {
            format!("A message by {}", message.author_name())
        } else {
            format!("{}: {text}", message.author_name())
        };
        let this = cx.weak_entity();
        let delete = move |window: &mut Window, cx: &mut App| {
            // Fails only when the account signed out meanwhile.
            let _ = this.update(cx, |this, cx| this.delete(channel, id, window, cx));
        };
        let delete_focus = cx.focus_handle();
        let cancel_focus = cx.focus_handle();
        let first_focus = delete_focus.clone();
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let tokens = cx.tokens();
            let (on_click, on_enter) = (delete.clone(), delete.clone());
            let is_cancel = cancel_focus.clone();
            alert
                .title("Delete the message?")
                .description(
                    div()
                        .max_h(tokens.size.quote)
                        .overflow_hidden()
                        .child(text.clone()),
                )
                .footer(
                    div()
                        .flex()
                        .justify_end()
                        .gap(tokens.spacing.small)
                        .child(
                            Button::new("cancel")
                                .label("Cancel")
                                .track_focus(&cancel_focus)
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("delete")
                                .label("Delete")
                                .danger()
                                .track_focus(&delete_focus)
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    on_click(window, cx);
                                }),
                        ),
                )
                // The library calls this for Enter, whatever button has the
                // focus.
                .on_ok(move |_, window, cx| {
                    if !is_cancel.is_focused(window) {
                        on_enter(window, cx);
                    }
                    true
                })
        });
        first_focus.focus(window, cx);
    }

    fn delete(
        &mut self,
        channel: ChannelId,
        message: MessageId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.writing, Writing::Edit { message: edited, .. } if edited == message) {
            self.cancel_writing(window, cx);
        }
        self.bridge.send(Command::Delete { channel, message });
    }

    /// Shows the original of a reply, if it is loaded.
    fn jump_to(&mut self, id: MessageId, cx: &mut Context<Self>) {
        let Some((row, _)) = self.open_timeline().and_then(|it| it.find(id)) else {
            return;
        };
        self.marked = Some(id);
        // Two rows above it show where the conversation was.
        self.list.update(cx, |list, cx| {
            list.scroll_to_item(row.saturating_sub(2), cx)
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MARK_TIME).await;
            let _ = this.update(cx, |this, cx| {
                if this.marked == Some(id) {
                    this.marked = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn on_text_click(&mut self, message: Option<MessageId>, click: &Click, cx: &mut Context<Self>) {
        match click {
            // The parser lets only web addresses through.
            Click::Link(url) => cx.open_url(url),
            Click::Channel(channel) => cx.emit(OpenChannel(*channel)),
            Click::Spoiler(number) => {
                if let Some(message) = message {
                    self.revealed_spoilers.insert((message, *number));
                    cx.notify();
                }
            }
        }
    }

    fn names<'a>(&'a self, message: Option<&'a Message>) -> Names<'a> {
        Names {
            state: &self.state,
            message,
            people: &self.people,
            zone: &self.zone,
        }
    }

    fn rich_text(
        &self,
        text: &str,
        message: Option<&Message>,
        first_spoiler: u32,
        tokens: &Tokens,
        cx: &Context<Self>,
    ) -> Div {
        let this = cx.weak_entity();
        let id = message.map(|message| message.id);
        let on_click: ClickListener = Rc::new(move |click, _, cx| {
            let _ = this.update(cx, |this, cx| this.on_text_click(id, click, cx));
        });
        RichText {
            names: self.names(message),
            tokens,
            pictures: &self.pictures,
            mono_font: cx.theme().mono_font_family.clone(),
            revealed: &self.revealed_spoilers,
            first_spoiler,
            on_click,
        }
        .render(text)
    }

    fn reset_list(&mut self, cx: &mut Context<Self>) {
        let count = self.open_timeline().map_or(0, Timeline::len);
        self.list.update(cx, |list, cx| list.reset(count, cx));
    }

    fn load_newest(&mut self, cx: &mut Context<Self>) {
        if let Some(channel) = self.state.open_channel()
            && !self.in_forum()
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
        match &event {
            Event::Typing {
                channel,
                user,
                name,
            } => return self.started_typing(*channel, *user, name.clone(), cx),
            Event::MessageCreated(message) => {
                self.stopped_typing(message.channel, message.author.id);
            }
            _ => {}
        }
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
                self.start_loading_threads(cx);
                cx.emit(StructureChanged);
                cx.notify();
            }
            Change::Connection | Change::Structure => {
                if self.state.open_channel() != was_open {
                    self.reset_list(cx);
                }
                // A request may have failed while there was no connection.
                if came_online {
                    self.pictures.retry_failed();
                    self.load_newest(cx);
                    self.start_loading_threads(cx);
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
        if content.chars().count() > Message::MAX_CHARS {
            return;
        }
        if matches!(self.writing, Writing::Edit { .. }) {
            self.save_edit(content, window, cx);
            return;
        }
        if let Writing::Thread(message) = self.writing {
            self.create_thread(message, content, cx);
            return;
        }
        if self.in_forum() {
            self.create_post(content, window, cx);
            return;
        }
        if content.is_empty() && self.files.is_empty() {
            return;
        }
        let files = std::mem::take(&mut self.files);
        self.files_note = None;
        self.typing_told = None;
        let reply = match std::mem::replace(&mut self.writing, Writing::New) {
            Writing::Reply(reply) => Some(reply),
            _ => None,
        };
        let reply_to = reply.as_ref().map(|reply| reply.message);
        self.composer
            .update(cx, |composer, cx| composer.set_value("", window, cx));
        let (pending, splice) =
            self.state
                .timeline_mut(channel)
                .add_pending(content.clone(), reply, files.clone());
        self.splice(channel, Some(splice), cx);
        self.list.update(cx, |list, cx| list.scroll_to_end(cx));
        self.bridge.send(Command::Send {
            channel,
            pending,
            content,
            reply_to,
            files,
        });
    }

    fn retry(&mut self, pending: PendingId, cx: &mut Context<Self>) {
        if let Some(channel) = self.state.open_channel()
            && let Some((message, splice)) = self.state.timeline_mut(channel).retry_pending(pending)
        {
            self.splice(channel, Some(splice), cx);
            self.bridge.send(Command::Send {
                channel,
                pending,
                content: message.content,
                reply_to: message.reply_to.map(|reply| reply.message),
                files: message.files,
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
                self.render_message(message, previous, &tokens, cx)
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
        cx: &Context<Self>,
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
            Some(notice) => div().text_color(tokens.colors.text_muted).child(notice),
            None => self.message_body(message, tokens, cx),
        };
        let body = body.when(message.edited, |body| {
            body.child(small_note("(edited)", tokens))
        });
        let body = body
            .children(self.render_reactions(message, tokens, cx))
            .children(self.render_thread_link(message, tokens, cx));
        let layout = message_layout(
            (!grouped).then(|| Header {
                avatar: self.pictures.avatar(
                    message.author.avatar.as_deref(),
                    message.author_name(),
                    tokens.size.avatar,
                    tokens,
                ),
                name: message.author_name(),
                is_bot: message.author.bot,
                time: format::clock(&time),
            }),
            body,
            tokens,
        );
        div()
            .children(separator)
            .child(self.with_actions(message, layout, tokens, cx))
    }

    /// Adds the buttons that appear under the pointer and the menu.
    fn with_actions(
        &self,
        message: &Message,
        layout: Div,
        tokens: &Tokens,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = message.id;
        let can_reply = self.can_send() && message.kind == MessageKind::Regular;
        let can_react = self.can_react() && message.kind != MessageKind::ThreadStarter;
        let can_start_thread = self.can_start_thread(message);
        let can_edit = self.state.can_edit(message);
        let can_delete = self.state.can_delete(message);
        let button = |name: &'static str| Button::new(name).label(name).ghost().xsmall();
        let buttons = div()
            .debug_selector(|| format!("actions-{}", id.get()))
            .absolute()
            .top_0()
            .right(tokens.spacing.medium)
            .flex()
            .rounded(tokens.radius.control)
            .border_1()
            .border_color(tokens.colors.border)
            .bg(tokens.colors.surface)
            .invisible()
            .group_hover("message", |buttons| buttons.visible())
            .when(can_reply, |buttons| {
                buttons.child(button("Reply").on_click(
                    cx.listener(move |this, _, window, cx| this.start_reply(id, window, cx)),
                ))
            })
            .when(can_react, |buttons| {
                buttons.child(button("React").on_click(cx.listener(
                    move |this, event: &ClickEvent, window, cx| {
                        this.pick_emoji(EmojiUse::React(id), event.position(), window, cx)
                    },
                )))
            })
            .when(can_start_thread, |buttons| {
                buttons.child(button("Thread").on_click(
                    cx.listener(move |this, _, window, cx| this.start_thread(id, window, cx)),
                ))
            })
            .when(can_edit, |buttons| {
                buttons.child(button("Edit").on_click(
                    cx.listener(move |this, _, window, cx| this.start_edit(id, window, cx)),
                ))
            })
            .when(can_delete, |buttons| {
                buttons.child(button("Delete").on_click(
                    cx.listener(move |this, _, window, cx| this.ask_to_delete(id, window, cx)),
                ))
            });

        let this = cx.weak_entity();
        let content = message.content.clone();
        let item =
            move |label: &'static str,
                  action: fn(&mut Self, MessageId, &mut Window, &mut Context<Self>)| {
                let this = this.clone();
                PopupMenuItem::new(label).on_click(move |_, window, cx| {
                    let _ = this.update(cx, |this, cx| action(this, id, window, cx));
                })
            };
        layout
            .id(("message", id.get()))
            .group("message")
            .relative()
            .map(|row| {
                if self.marked == Some(id) {
                    row.bg(tokens.colors.selected)
                } else if self.state.mentions_me(message) {
                    row.bg(tokens.colors.calls_me)
                } else {
                    row.hover(|row| row.bg(tokens.colors.surface))
                }
            })
            .when(
                can_reply || can_react || can_start_thread || can_edit || can_delete,
                |row| row.child(buttons),
            )
            .context_menu(move |menu, _, _| {
                let content = content.clone();
                menu.when(can_reply, |menu| {
                    menu.item(item("Reply", Self::start_reply))
                })
                .when(can_start_thread, |menu| {
                    menu.item(item("Create thread", Self::start_thread))
                })
                .when(can_edit, |menu| menu.item(item("Edit", Self::start_edit)))
                .when(!content.is_empty(), |menu| {
                    menu.item(PopupMenuItem::new("Copy text").on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(content.clone()));
                    }))
                })
                .when(can_delete, |menu| {
                    menu.separator()
                        .item(item("Delete", Self::ask_to_delete).danger())
                })
            })
    }

    fn message_body(&self, message: &Message, tokens: &Tokens, cx: &Context<Self>) -> Div {
        let muted = |text: String| div().text_color(tokens.colors.text_muted).child(text);
        let is_bare = message.content.is_empty()
            && message.attachments.is_empty()
            && message.stickers.is_empty()
            && message.embeds.is_empty();
        // The address of a picture says nothing when the picture is there.
        let is_only_address = message
            .embeds
            .iter()
            .any(|embed| embed.is_picture && embed.url.as_deref() == Some(message.content.trim()));
        div()
            .children(
                message
                    .reply_to
                    .as_ref()
                    .map(|reply| self.render_reply(reply, tokens, cx)),
            )
            .when(!message.content.is_empty() && !is_only_address, |body| {
                body.child(self.rich_text(&message.content, Some(message), 0, tokens, cx))
            })
            .children(self.render_attachments(message, tokens, cx))
            .children(
                message
                    .stickers
                    .iter()
                    .enumerate()
                    .map(|(index, sticker)| self.render_sticker(index, sticker, tokens)),
            )
            .children(self.render_embeds(message, tokens, cx))
            .when(is_bare, |body| {
                body.child(muted("No text is available.".to_owned()))
            })
    }

    /// The line above a reply. A click shows the original.
    fn render_reply(&self, reply: &Reply, tokens: &Tokens, cx: &Context<Self>) -> Stateful<Div> {
        let id = reply.message;
        let original = self.message(id);
        let text = match &reply.preview {
            Some(preview) => format!(
                "Reply to {}: {}",
                preview.author_name,
                plain_line(&preview.content, &self.names(original))
            ),
            None => "Reply to a message that is not available".to_owned(),
        };
        div()
            .id("reply")
            .truncate()
            .text_size(tokens.text.small)
            .text_color(tokens.colors.text_muted)
            .child(text)
            .when(original.is_some(), |line| {
                line.cursor_pointer()
                    .hover(|line| line.text_color(tokens.colors.text))
                    .on_click(cx.listener(move |this, _, _, cx| this.jump_to(id, cx)))
            })
    }

    fn render_pending(&self, pending: &Pending, tokens: &Tokens, cx: &Context<Self>) -> Div {
        let id = pending.id;
        let text = div()
            .id(("pending", id.get()))
            .text_color(tokens.colors.text_muted)
            .children(
                pending
                    .reply_to
                    .as_ref()
                    .map(|reply| self.render_reply(reply, tokens, cx)),
            )
            .child(self.rich_text(&pending.content, None, 0, tokens, cx))
            .children(
                pending
                    .files
                    .iter()
                    .map(|file| format!("{} ({})", file.name, format::file_size(file.size))),
            );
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
            avatar: self.pictures.avatar(
                me.avatar.as_deref(),
                me.display_name(),
                tokens.size.avatar,
                tokens,
            ),
            name: me.display_name(),
            is_bot: me.bot,
            time: String::new(),
        });
        message_layout(header, div().child(body), tokens)
    }

    fn render_header(&self, tokens: &Tokens, cx: &Context<Self>) -> Option<Div> {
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
                .child(self.render_channel_name(channel, tokens, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(tokens.colors.text_muted)
                        .children(channel.topic.as_ref().map(|topic| topic.replace('\n', " "))),
                )
                .children(self.render_browse_button(channel, cx)),
        )
    }

    fn render_composer(&self, tokens: &Tokens, cx: &Context<Self>) -> Div {
        let panel = div()
            .relative()
            .flex_none()
            .p(tokens.spacing.medium)
            .children(self.typing_text().map(|text| {
                // In the empty space, so that nothing moves, and a little
                // higher than the ring around the field.
                div()
                    .debug_selector(|| "typing".to_owned())
                    .absolute()
                    .top(-tokens.spacing.tiny)
                    .left(tokens.spacing.medium)
                    .right(tokens.spacing.medium)
                    .truncate()
                    .text_size(tokens.text.small)
                    .line_height(tokens.spacing.medium)
                    .text_color(tokens.colors.text_muted)
                    .child(text)
            }));
        if !self.can_send() {
            return panel
                .text_color(tokens.colors.text_muted)
                .child(match self.in_forum() {
                    true => "You have no permission to create posts here.",
                    false => "You have no permission to write in this channel.",
                });
        }
        let this = cx.weak_entity();
        let length = self.composer.read(cx).value().trim().chars().count();
        let left = Message::MAX_CHARS as i64 - length as i64;
        let is_saving = matches!(
            self.writing,
            Writing::Edit {
                is_saving: true,
                ..
            }
        ) || self.creation == Creation::Running;
        panel
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.close_choices(cx) || this.cancel_writing(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                if this.move_choice(false, cx) || this.edit_last(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                if this.move_choice(true, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
                if this.choose(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .children(self.render_choices(tokens, cx))
            .children(self.render_writing(tokens, cx))
            .children(self.render_title(tokens))
            .children(self.render_uploads(tokens, cx))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(tokens.spacing.small)
                    .when(self.can_attach(), |line| {
                        line.child(
                            Button::new("attach")
                                .icon(IconName::Plus)
                                .tooltip("Attach files")
                                .on_click(cx.listener(|this, _, _, cx| this.choose_files(cx))),
                        )
                    })
                    .child(
                        div().flex_1().min_w_0().child(
                            Textarea::new(&self.composer)
                                .readonly(is_saving)
                                .aria_label("Message")
                                .on_paste(move |item, _, cx| {
                                    this.update(cx, |this, cx| this.paste(item, cx))
                                        .unwrap_or(false)
                                }),
                        ),
                    )
                    .child(
                        Button::new("emoji")
                            .child(render_emoji(
                                &Emoji::Unicode("🙂".to_owned()),
                                tokens.size.icon,
                                &self.pictures,
                                tokens,
                            ))
                            .accessibility_label("Emoji")
                            .tooltip("Emoji")
                            .disabled(is_saving)
                            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                                this.pick_emoji(EmojiUse::Write, event.position(), window, cx)
                            })),
                    ),
            )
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

    /// Says what the text is for when it is not a new message.
    fn render_writing(&self, tokens: &Tokens, cx: &Context<Self>) -> Option<Div> {
        let (text, color) = match &self.writing {
            Writing::New | Writing::Thread(_) if self.creation != Creation::Idle => {
                match &self.creation {
                    Creation::Failed(error) => {
                        (format!("Not created: {error}."), tokens.colors.danger)
                    }
                    _ => ("Creating…".to_owned(), tokens.colors.text_muted),
                }
            }
            Writing::New => return None,
            Writing::Thread(_) => {
                let text = "The name of the new thread. Enter creates it, Escape cancels.";
                (text.to_owned(), tokens.colors.text_muted)
            }
            Writing::Reply(reply) => {
                let name = reply.preview.as_ref().map(|it| it.author_name.as_str());
                let text = format!("Replying to {}", name.unwrap_or("a message"));
                (text, tokens.colors.text_muted)
            }
            Writing::Edit {
                error: Some(error), ..
            } => (format!("Not changed: {error}."), tokens.colors.danger),
            Writing::Edit {
                is_saving: true, ..
            } => ("Saving…".to_owned(), tokens.colors.text_muted),
            Writing::Edit { .. } => {
                let text = "Editing a message. Enter saves, Escape cancels.";
                (text.to_owned(), tokens.colors.text_muted)
            }
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap(tokens.spacing.small)
                .pb(tokens.spacing.tiny)
                .text_size(tokens.text.small)
                .text_color(color)
                .child(div().flex_1().min_w_0().truncate().child(text))
                .child(
                    Button::new("cancel-writing")
                        .label("Cancel")
                        .ghost()
                        .xsmall()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.cancel_writing(window, cx);
                        })),
                ),
        )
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
            .when(self.can_attach(), |feed| {
                feed.drag_over::<ExternalPaths>({
                    let color = tokens.colors.surface;
                    move |style, _, _, _| style.bg(color)
                })
                .on_drop(cx.listener(|this, dropped: &ExternalPaths, _, cx| {
                    this.attach_paths(dropped.paths().to_vec(), cx);
                }))
            })
            .children(self.render_header(&tokens, cx))
            .child(match self.shows_threads() {
                true => self.render_threads(&tokens, cx),
                false => self.render_list(&tokens, cx),
            })
            .when(
                self.state.open_channel().is_some() && !self.browsing,
                |feed| feed.child(self.render_composer(&tokens, cx)),
            )
            .children(self.render_picking(&tokens))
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
    avatar: Div,
    name: &'a str,
    is_bot: bool,
    time: String,
}

/// An avatar and a name with the text under it, or only the text in line with
/// the one above.
fn message_layout(header: Option<Header<'_>>, body: Div, tokens: &Tokens) -> Div {
    let has_header = header.is_some();
    let left = div().w(tokens.size.avatar).flex_none();
    let (left, header) = match header {
        Some(header) => {
            let line = div()
                .flex()
                .items_baseline()
                .gap(tokens.spacing.small)
                .child(
                    div()
                        .text_color(tokens.colors.accent)
                        .child(header.name.to_owned()),
                )
                .when(header.is_bot, |line| line.child(small_note("BOT", tokens)))
                .child(small_note(header.time, tokens));
            (left.child(header.avatar), Some(line))
        }
        None => (left, None),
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
        .child(div().flex_1().min_w_0().children(header).child(body))
}

fn small_note(text: impl Into<SharedString>, tokens: &Tokens) -> Div {
    div()
        .text_size(tokens.text.small)
        .text_color(tokens.colors.text_muted)
        .child(text.into())
}

fn notice(message: &Message) -> Option<SharedString> {
    let text = match message.kind {
        MessageKind::Regular | MessageKind::ThreadStarter => return None,
        MessageKind::Joined => "joined the server.",
        MessageKind::Boosted => "boosted the server.",
        MessageKind::Pinned => "pinned a message.",
        MessageKind::ThreadCreated(_) => {
            return Some(format!("started a thread: {}", message.content).into());
        }
        MessageKind::OtherNotice => "This notice is not shown in this version.",
    };
    Some(text.into())
}
