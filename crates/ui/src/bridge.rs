use async_channel::{Receiver, Sender};
use freephoenix_auth::SecretToken;
use freephoenix_model::{ChannelId, Event, Guild, Message, MessageId, User};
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
}

#[derive(Debug)]
pub struct Page {
    pub messages: Vec<Message>,
    /// There are older messages than these.
    pub has_older: bool,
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
