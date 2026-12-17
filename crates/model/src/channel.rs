use serde::{Deserialize, Serialize};

use crate::{ChannelId, GuildId, MessageId, Permissions, RoleId, UserId};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub id: ChannelId,
    pub guild: GuildId,
    pub kind: ChannelKind,
    pub name: String,
    pub topic: Option<String>,
    pub position: i32,
    /// The category the channel is in, or the channel of a thread.
    pub parent: Option<ChannelId>,
    /// Empty for a thread: it has the ones of its channel.
    pub overwrites: Vec<Overwrite>,
    /// Only for threads, which are also the posts of a forum.
    pub thread: Option<Thread>,
}

impl Channel {
    /// Closed threads are kept out of the way until somebody writes in them.
    pub fn is_archived(&self) -> bool {
        self.thread.as_ref().is_some_and(|thread| thread.archived)
    }

    /// The longest name of a thread.
    pub const MAX_NAME_CHARS: usize = 100;

    /// When it got its last message, or appeared. Milliseconds since the Unix
    /// epoch.
    pub fn last_activity_ms(&self) -> i64 {
        const DISCORD_EPOCH_MS: u64 = 1_420_070_400_000;
        ((self.last_activity() >> 22) + DISCORD_EPOCH_MS) as i64
    }

    /// The newer, the later. Identifiers grow with time.
    pub fn last_activity(&self) -> u64 {
        let last = self.thread.as_ref().and_then(|it| it.last_message);
        last.map_or(0, MessageId::get).max(self.id.get())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub archived: bool,
    /// Milliseconds since the Unix epoch.
    pub archived_at_ms: i64,
    /// Only moderators can write in it or open it again.
    pub locked: bool,
    pub message_count: u32,
    pub last_message: Option<MessageId>,
}

/// What a new thread begins with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThreadStart {
    /// A message of the channel.
    Message(MessageId),
    /// The text of a new post in a forum.
    Post(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelKind {
    Text,
    Announcement,
    Category,
    Voice,
    /// Has posts instead of messages. Each of them is a thread.
    Forum,
    Thread,
    /// Kinds that this version does not know.
    Other,
}

impl ChannelKind {
    /// Whether this version can open the channel and show its messages.
    pub const fn has_timeline(self) -> bool {
        matches!(self, Self::Text | Self::Announcement | Self::Thread)
    }

    pub const fn can_open(self) -> bool {
        self.has_timeline() || matches!(self, Self::Forum)
    }

    pub const fn has_threads(self) -> bool {
        matches!(self, Self::Text | Self::Announcement | Self::Forum)
    }
}

/// Permissions changed in one channel for a role or a person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overwrite {
    pub target: OverwriteTarget,
    pub allow: Permissions,
    pub deny: Permissions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverwriteTarget {
    Role(RoleId),
    User(UserId),
}
