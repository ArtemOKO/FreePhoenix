//! Threads of a channel, posts of a forum and creating them.

use std::{collections::HashMap, ops::Range};

use freephoenix_model::{
    Channel, ChannelId, ChannelKind, Event, Message, MessageId, MessageKind, Permissions,
    ThreadStart,
};
use gpui_kit::{
    component::{
        Sizable,
        button::{Button, ButtonVariants},
        input::Input,
    },
    prelude::*,
    *,
};

use super::{Feed, OpenChannel, StructureChanged, Writing};
use crate::{
    Command, ThreadPage, format,
    rich_text::plain_line,
    theme::{ActiveTokens, Tokens},
};

/// Letters of a message that a new thread is named after.
const SUGGESTED_NAME: usize = 40;

/// The request for a new thread or post.
#[derive(Debug, Default, PartialEq)]
pub(super) enum Creation {
    #[default]
    Idle,
    Running,
    Failed(String),
}

/// The archived threads that were loaded for a channel.
#[derive(Default)]
pub(super) struct Archive {
    before_ms: Option<i64>,
    status: ArchiveStatus,
}

#[derive(Default, PartialEq)]
enum ArchiveStatus {
    #[default]
    Partial,
    Loading,
    Complete,
    Failed(String),
}

pub(super) type Archives = HashMap<ChannelId, Archive>;

impl Feed {
    fn open_kind(&self) -> Option<ChannelKind> {
        Some(self.state.channel(self.state.open_channel()?)?.kind)
    }

    pub(super) fn in_forum(&self) -> bool {
        self.open_kind() == Some(ChannelKind::Forum)
    }

    /// The list of threads is shown instead of messages.
    pub(super) fn shows_threads(&self) -> bool {
        self.browsing || self.in_forum()
    }

    pub(super) fn browse(&mut self, browse: bool, cx: &mut Context<Self>) {
        self.browsing = browse;
        self.start_loading_threads(cx);
        cx.notify();
    }

    /// Asks for archived threads if the list is open and there are none yet.
    pub(super) fn start_loading_threads(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.state.open_channel().filter(|_| self.shows_threads()) else {
            return;
        };
        let archive = self.archives.get(&channel);
        if archive.is_none_or(|it| matches!(it.status, ArchiveStatus::Failed(_))) {
            self.load_threads(cx);
        }
    }

    fn load_threads(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.state.open_channel() else {
            return;
        };
        let archive = self.archives.entry(channel).or_default();
        if matches!(
            archive.status,
            ArchiveStatus::Partial | ArchiveStatus::Failed(_)
        ) {
            archive.status = ArchiveStatus::Loading;
            self.bridge.send(Command::LoadThreads {
                channel,
                before_ms: archive.before_ms,
            });
            cx.notify();
        }
    }

    pub fn threads_loaded(
        &mut self,
        channel: ChannelId,
        result: Result<ThreadPage, String>,
        cx: &mut Context<Self>,
    ) {
        let archive = self.archives.entry(channel).or_default();
        match result {
            Ok(page) => {
                let last = page.threads.last().and_then(|it| it.thread.as_ref());
                archive.before_ms = last.map(|it| it.archived_at_ms).or(archive.before_ms);
                archive.status = match page.has_more && !page.threads.is_empty() {
                    true => ArchiveStatus::Partial,
                    false => ArchiveStatus::Complete,
                };
                for thread in page.threads {
                    self.state.apply(Event::ChannelChanged(thread));
                }
                cx.emit(StructureChanged);
            }
            Err(error) => archive.status = ArchiveStatus::Failed(error),
        }
        cx.notify();
    }

    /// The thread that a message began, or tells about.
    fn thread_of<'a>(&'a self, message: &'a Message) -> Option<&'a Channel> {
        let id = match message.kind {
            MessageKind::ThreadCreated(thread) => thread?,
            // The same identifier, but not inside of the thread itself.
            _ => ChannelId(message.id.0),
        };
        if id == message.channel {
            return None;
        }
        self.state.channel(id).or(message.thread.as_deref())
    }

    /// The button under a message that opens its thread.
    pub(super) fn render_thread_link(
        &self,
        message: &Message,
        tokens: &Tokens,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let thread = self.thread_of(message)?.clone();
        let count = thread.thread.as_ref().map_or(0, |it| it.message_count);
        Some(
            div().flex().py(tokens.spacing.tiny).child(
                div()
                    .id("thread")
                    .debug_selector(|| format!("thread-{}", thread.id))
                    .max_w_full()
                    .flex()
                    .items_center()
                    .gap(tokens.spacing.small)
                    .px(tokens.spacing.small)
                    .py(tokens.spacing.tiny)
                    .rounded(tokens.radius.control)
                    .bg(tokens.colors.surface)
                    .hover(|link| link.bg(tokens.colors.selected))
                    .cursor_pointer()
                    .child(div().min_w_0().truncate().child(thread.name.clone()))
                    .child(
                        div()
                            .flex_none()
                            .text_size(tokens.text.small)
                            .text_color(tokens.colors.text_muted)
                            .child(format::count(count, "message")),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let id = thread.id;
                        if this.state.channel(id).is_none() {
                            this.state.apply(Event::ChannelChanged(thread.clone()));
                        }
                        cx.emit(OpenChannel(id));
                    })),
            ),
        )
    }

    pub(super) fn can_start_thread(&self, message: &Message) -> bool {
        message.kind == MessageKind::Regular
            && self.thread_of(message).is_none()
            && matches!(
                self.open_kind(),
                Some(ChannelKind::Text | ChannelKind::Announcement)
            )
            && self
                .state
                .permissions(message.channel)
                .contains(Permissions::CREATE_PUBLIC_THREADS)
    }

    /// The field takes the name of the thread.
    pub(super) fn start_thread(
        &mut self,
        id: MessageId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(message) = self.message(id).filter(|it| self.can_start_thread(it)) else {
            return;
        };
        let text = plain_line(&message.content, &self.names(Some(message)));
        let name: String = text.chars().take(SUGGESTED_NAME).collect();
        self.keep_draft(message.channel, cx);
        self.writing = Writing::Thread(id);
        self.creation = Creation::Idle;
        self.set_text(name.trim().to_owned(), window, cx);
        let all = 0..self.composer.read(cx).value().len();
        self.composer
            .update(cx, |composer, cx| composer.set_selected_range(all, cx));
    }

    pub(super) fn create_thread(
        &mut self,
        message: MessageId,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let name = name.replace('\n', " ");
        self.create(name, ThreadStart::Message(message), cx);
    }

    /// Sends what is in the title and in the field.
    pub(super) fn create_post(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = self.title.read(cx).value().trim().to_owned();
        if title.is_empty() {
            self.title.update(cx, |title, cx| title.focus(window, cx));
            return;
        }
        if text.is_empty() {
            self.focus(window, cx);
            return;
        }
        self.create(title, ThreadStart::Post(text), cx);
    }

    fn create(&mut self, name: String, start: ThreadStart, cx: &mut Context<Self>) {
        let Some(channel) = self.state.open_channel() else {
            return;
        };
        if self.creation == Creation::Running || name.is_empty() {
            return;
        }
        if name.chars().count() > Channel::MAX_NAME_CHARS {
            let most = Channel::MAX_NAME_CHARS;
            self.creation = Creation::Failed(format!("the name is longer than {most} characters"));
        } else {
            self.creation = Creation::Running;
            self.bridge.send(Command::CreateThread {
                channel,
                name,
                start,
            });
        }
        cx.notify();
    }

    /// Returns what the user has to know when the form is not there any more.
    pub fn thread_created(
        &mut self,
        channel: ChannelId,
        result: Result<ChannelId, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let is_waiting =
            self.state.open_channel() == Some(channel) && self.creation == Creation::Running;
        cx.notify();
        match result {
            Ok(thread) if is_waiting => {
                self.creation = Creation::Idle;
                if self.in_forum() {
                    self.set_title("", window, cx);
                    self.set_text("", window, cx);
                } else {
                    self.cancel_writing(window, cx);
                }
                cx.emit(OpenChannel(thread));
                None
            }
            Ok(_) => {
                let is_forum = |it: &Channel| it.kind == ChannelKind::Forum;
                if self.state.open_channel() != Some(channel)
                    && self.state.channel(channel).is_some_and(is_forum)
                {
                    self.drafts.remove(&channel);
                    self.draft_titles.remove(&channel);
                }
                None
            }
            Err(error) if is_waiting => {
                self.creation = Creation::Failed(error);
                None
            }
            Err(error) => Some(format!("The thread was not created: {error}.")),
        }
    }

    pub(super) fn set_title(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.title
            .update(cx, |title, cx| title.set_value(text, window, cx));
    }

    /// The field above the text of a new post.
    pub(super) fn render_title(&self, tokens: &Tokens) -> Option<Div> {
        self.in_forum().then(|| {
            div().pb(tokens.spacing.small).child(
                Input::new(&self.title)
                    .aria_label("Title of the new post")
                    .readonly(self.creation == Creation::Running),
            )
        })
    }

    pub(super) fn render_threads(&self, tokens: &Tokens, cx: &Context<Self>) -> AnyElement {
        let Some(channel) = self
            .state
            .open_channel()
            .and_then(|id| self.state.channel(id))
        else {
            return Empty.into_any_element();
        };
        let ids: Vec<_> = self.state.threads(channel).iter().map(|it| it.id).collect();
        let line = || {
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(tokens.spacing.small)
                .p(tokens.spacing.small)
                .text_color(tokens.colors.text_muted)
        };
        let more = |label: &'static str| {
            Button::new("more-threads")
                .label(label)
                .small()
                .on_click(cx.listener(|this, _, _, cx| this.load_threads(cx)))
        };
        let status = self.archives.get(&channel.id).map(|it| &it.status);
        let status = match status {
            Some(ArchiveStatus::Loading) | None => Some(line().child("Loading…")),
            Some(ArchiveStatus::Failed(error)) => Some(
                line()
                    .text_color(tokens.colors.danger)
                    .child(format!("Cannot load older ones: {error}."))
                    .child(more("Try again")),
            ),
            Some(ArchiveStatus::Partial) => Some(line().child(more("Show older"))),
            Some(ArchiveStatus::Complete) if ids.is_empty() => {
                Some(line().child(match channel.kind {
                    ChannelKind::Forum => "There are no posts yet.",
                    _ => "There are no threads yet.",
                }))
            }
            Some(ArchiveStatus::Complete) => None,
        };
        let count = ids.len();
        let rows = cx.processor(move |this, range: Range<usize>, _, cx| {
            let tokens = cx.tokens().clone();
            range
                .filter_map(|index| this.state.channel(*ids.get(index)?))
                .map(|thread| this.render_thread_row(thread, &tokens, cx))
                .collect::<Vec<_>>()
        });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                uniform_list("threads", count, rows)
                    .flex_1()
                    .min_h_0()
                    .p(tokens.spacing.small),
            )
            .children(status)
            .into_any_element()
    }

    fn render_thread_row(
        &self,
        thread: &Channel,
        tokens: &Tokens,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = thread.id;
        let data = thread.thread.as_ref();
        let mut notes = vec![
            format::count(data.map_or(0, |it| it.message_count), "message"),
            format::ago(thread.last_activity_ms()),
        ];
        if data.is_some_and(|it| it.locked) {
            notes.push("locked".to_owned());
        }
        if thread.is_archived() {
            notes.push("archived".to_owned());
        }
        let is_unread = self.state.is_unread(id);
        div()
            .id(("thread-row", id.get()))
            .debug_selector(|| format!("thread-row-{id}"))
            .h(tokens.size.thread_row)
            .w_full()
            .flex()
            .items_center()
            .gap(tokens.spacing.small)
            .px(tokens.spacing.small)
            .rounded(tokens.radius.control)
            .cursor_pointer()
            .hover(|row| row.bg(tokens.colors.surface))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .when(thread.is_archived(), |name| {
                                name.text_color(tokens.colors.text_muted)
                            })
                            .child(thread.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(tokens.text.small)
                            .text_color(tokens.colors.text_muted)
                            .child(notes.join(" · ")),
                    ),
            )
            .when(is_unread, |row| row.child(unread_mark(tokens)))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(OpenChannel(id))))
    }

    /// The name of the open channel, for a thread after the one it is in.
    pub(super) fn render_channel_name(
        &self,
        channel: &Channel,
        tokens: &Tokens,
        cx: &Context<Self>,
    ) -> Div {
        let parent = channel
            .parent
            .filter(|_| channel.kind == ChannelKind::Thread)
            .and_then(|parent| self.state.channel(parent));
        let name = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(tokens.spacing.small)
            .text_size(tokens.text.heading);
        let Some(parent) = parent else {
            let name = name.flex_none();
            return name.child(format!("{} {}", symbol(channel.kind), channel.name));
        };
        let id = parent.id;
        name.child(
            Button::new("parent")
                .label(format!("{} {}", symbol(parent.kind), parent.name))
                .ghost()
                .small()
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(OpenChannel(id)))),
        )
        .child("›")
        .child(div().min_w_0().truncate().child(channel.name.clone()))
    }

    /// Switches between messages and threads.
    pub(super) fn render_browse_button(
        &self,
        channel: &Channel,
        cx: &Context<Self>,
    ) -> Option<Button> {
        let browsing = self.browsing;
        (channel.kind.has_timeline() && channel.kind.has_threads()).then(|| {
            Button::new("browse-threads")
                .label(if browsing {
                    "Back to messages"
                } else {
                    "Threads"
                })
                .tooltip(if browsing {
                    "Show the messages of the channel"
                } else {
                    "Separate conversations inside this channel"
                })
                .ghost()
                .small()
                .on_click(cx.listener(move |this, _, _, cx| this.browse(!browsing, cx)))
        })
    }
}

/// Stands before the name of a channel.
pub fn symbol(kind: ChannelKind) -> &'static str {
    match kind {
        ChannelKind::Voice => "♪",
        ChannelKind::Forum => "≡",
        ChannelKind::Thread => "›",
        _ => "#",
    }
}

pub fn unread_mark(tokens: &Tokens) -> Div {
    div()
        .size(tokens.size.unread_mark)
        .flex_none()
        .rounded_full()
        .bg(tokens.colors.accent)
}
