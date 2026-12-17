use std::sync::Arc;

use async_channel::{Receiver, Sender};
use freephoenix_auth::SecretToken;
use freephoenix_media::Bitmap;
use freephoenix_model::{
    Channel, ChannelId, Emoji, Event, Guild, GuildId, Member, Message, MessageId, ThreadStart,
    Upload, User,
};
use freephoenix_store::PendingId;

/// What the interface asks for. Sending never blocks.
#[derive(Debug)]
pub enum Command {
    SignIn {
        token: SecretToken,
        /// Keep the token in the system keyring.
        remember: bool,
    },
    /// Forgets the token and everything stored on the disk.
    SignOut,
    LoadNewest(ChannelId),
    LoadOlder {
        channel: ChannelId,
        before: MessageId,
    },
    Send {
        channel: ChannelId,
        pending: PendingId,
        content: String,
        reply_to: Option<MessageId>,
        files: Vec<Upload>,
    },
    Edit {
        channel: ChannelId,
        message: MessageId,
        content: String,
    },
    Delete {
        channel: ChannelId,
        message: MessageId,
    },
    /// Puts the own reaction under a message or takes it away. The change comes
    /// back as an event.
    React {
        channel: ChannelId,
        message: MessageId,
        emoji: Emoji,
        add: bool,
    },
    /// The user is writing.
    Typing(ChannelId),
    /// Archived ones, answered with [`Update::Threads`].
    LoadThreads {
        channel: ChannelId,
        before_ms: Option<i64>,
    },
    CreateThread {
        channel: ChannelId,
        name: String,
        start: ThreadStart,
    },
    /// People to mention, answered with [`Update::Members`].
    FindMembers {
        guild: GuildId,
        name: String,
    },
    /// Answered with [`Update::Picture`].
    LoadPicture(PictureId),
}

/// A picture and the box that it has to fit, in pixels of the screen.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PictureId {
    pub url: Arc<str>,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureError {
    /// There were too many requests. Ask again if the picture is still needed.
    Dropped,
    Failed,
}

/// What the interface has to show. Errors are texts for the user.
#[derive(Debug)]
pub enum Update {
    /// Nobody is signed in, or not any more.
    SignedOut {
        reason: Option<String>,
    },
    /// A saved token was found. The servers are from the last run.
    Restored {
        me: User,
        guilds: Vec<Guild>,
    },
    SignedIn(User),
    /// Something to tell that does not stop the work.
    Notice(String),
    Event(Event),
    /// Messages from the last run, shown until the newest ones are loaded.
    Cached {
        channel: ChannelId,
        messages: Vec<Message>,
    },
    Newest {
        channel: ChannelId,
        result: Result<Page, String>,
    },
    Older {
        channel: ChannelId,
        result: Result<Page, String>,
    },
    Sent {
        channel: ChannelId,
        pending: PendingId,
        result: Result<Box<Message>, String>,
    },
    /// The answer to [`Command::Edit`]. The changed message itself comes as
    /// an event before it.
    Edited {
        message: MessageId,
        result: Result<(), String>,
    },
    Threads {
        channel: ChannelId,
        result: Result<ThreadPage, String>,
    },
    /// The thread itself comes as an event before it.
    ThreadCreated {
        /// Where it was created.
        channel: ChannelId,
        result: Result<ChannelId, String>,
    },
    Members {
        guild: GuildId,
        /// What was searched for.
        name: String,
        members: Vec<Member>,
    },
    Picture {
        id: PictureId,
        result: Result<Bitmap, PictureError>,
    },
}

#[derive(Debug)]
pub struct Page {
    pub messages: Vec<Message>,
    /// There are older messages than these.
    pub has_older: bool,
}

#[derive(Debug)]
pub struct ThreadPage {
    pub threads: Vec<Channel>,
    pub has_more: bool,
}

/// The interface's end of the connection to the rest of the program.
#[derive(Clone, Debug)]
pub struct Bridge {
    pub commands: Sender<Command>,
    pub updates: Receiver<Update>,
}

impl Bridge {
    pub(crate) fn send(&self, command: Command) {
        // The channel is unbounded, and it closes only when the program ends.
        let _ = self.commands.try_send(command);
    }
}
