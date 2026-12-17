//! Discord REST and gateway access.
//!
//! The rest of the client talks to the [`Rest`] trait and reads [`Update`]s,
//! so another way to connect can be added without changing it. The only one so
//! far is [`bot::connect`], on top of twilight, which takes care of the rate
//! limits, heartbeats and resuming. This crate must not depend on the UI.

pub mod bot;
mod convert;
mod crypto;
mod error;
mod files;
#[cfg(feature = "mock")]
pub mod mock;

use std::sync::Arc;

use freephoenix_model::{
    Channel, ChannelId, Emoji, Event, GuildId, Member, Message, MessageId, ThreadStart, User,
};
use futures_util::future::BoxFuture;
use tokio::sync::mpsc;

pub use error::ApiError;
pub use files::Files;

/// The most messages that Discord returns at once.
pub const MAX_PAGE: u16 = 100;

/// Requests to Discord.
pub trait Rest: Send + Sync {
    /// Messages sent before the given one, or the newest ones. The oldest
    /// message comes first. At most [`MAX_PAGE`].
    fn messages(
        &self,
        channel: ChannelId,
        before: Option<MessageId>,
        limit: u16,
    ) -> BoxFuture<'_, Result<Vec<Message>, ApiError>>;

    /// Sends a message and returns it as Discord stored it.
    fn send_message(
        &self,
        channel: ChannelId,
        message: NewMessage,
    ) -> BoxFuture<'_, Result<Message, ApiError>>;

    /// Replaces the text of an own message.
    fn edit_message(
        &self,
        channel: ChannelId,
        message: MessageId,
        content: String,
    ) -> BoxFuture<'_, Result<Message, ApiError>>;

    fn delete_message(
        &self,
        channel: ChannelId,
        message: MessageId,
    ) -> BoxFuture<'_, Result<(), ApiError>>;

    /// Puts the own reaction under a message or takes it away.
    fn react(
        &self,
        channel: ChannelId,
        message: MessageId,
        emoji: Emoji,
        add: bool,
    ) -> BoxFuture<'_, Result<(), ApiError>>;

    /// Others see for ten seconds that the account is writing.
    fn start_typing(&self, channel: ChannelId) -> BoxFuture<'_, Result<(), ApiError>>;

    /// Creates a public thread, or a post in a forum.
    fn create_thread(
        &self,
        channel: ChannelId,
        name: String,
        start: ThreadStart,
    ) -> BoxFuture<'_, Result<Channel, ApiError>>;

    /// Public threads that were archived before this time, the newest first.
    fn archived_threads(
        &self,
        channel: ChannelId,
        before_ms: Option<i64>,
    ) -> BoxFuture<'_, Result<ThreadPage, ApiError>>;

    /// People whose names begin with this text.
    fn find_members(
        &self,
        guild: GuildId,
        name: String,
    ) -> BoxFuture<'_, Result<Vec<Member>, ApiError>>;
}

#[derive(Debug)]
pub struct ThreadPage {
    pub threads: Vec<Channel>,
    pub has_more: bool,
}

/// Must have a text or a file.
#[derive(Clone, Default)]
pub struct NewMessage {
    pub content: String,
    /// A message of the same channel.
    pub reply_to: Option<MessageId>,
    pub files: Vec<NewFile>,
}

#[derive(Clone)]
pub struct NewFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// A signed-in account. Dropping it closes the connection.
pub struct Session {
    pub me: User,
    pub rest: Arc<dyn Rest>,
    pub updates: mpsc::Receiver<Update>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    Event(Event),
    /// The bot may not read message texts: the Message Content Intent is off in
    /// the Discord Developer Portal. The connection goes on without it.
    MessageContentDenied,
    /// The connection ended for good. Nothing follows.
    Closed(ApiError),
}

/// Other addresses for Discord, for tests.
#[derive(Clone, Debug, Default)]
pub struct Endpoints {
    /// Host and port of an HTTP server without TLS.
    pub rest: Option<String>,
    /// Full address that starts with `ws://`.
    pub gateway: Option<String>,
    /// Host and port of an HTTP server without TLS that has the files of all
    /// other servers under `/files/{host}/{path}`.
    pub files: Option<String>,
}
