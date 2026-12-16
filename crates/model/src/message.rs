use serde::{Deserialize, Serialize};

use crate::{ChannelId, MessageId, User};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: MessageId,
    pub channel: ChannelId,
    pub author: User,
    /// The name of the author on this server. Discord sends it with new
    /// messages but not with the history.
    pub nick: Option<String>,
    pub kind: MessageKind,
    /// The text as it was written, with markdown.
    pub content: String,
    /// Milliseconds since the Unix epoch.
    pub sent_at_ms: i64,
    pub edited: bool,
    pub attachments: Vec<Attachment>,
    /// Names of the stickers.
    pub stickers: Vec<String>,
    pub embed_count: usize,
    pub reply_to: Option<ReplyPreview>,
}

impl Message {
    /// The longest text, in characters, for accounts without Nitro.
    pub const MAX_CHARS: usize = 2000;

    pub fn author_name(&self) -> &str {
        self.nick
            .as_deref()
            .unwrap_or_else(|| self.author.display_name())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageKind {
    /// Written by a person or a bot.
    Regular,
    Joined,
    Boosted,
    Pinned,
    ThreadCreated,
    /// Notices that this version does not know.
    OtherNotice,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub file_name: String,
    pub size: u64,
}

/// The message that a reply answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyPreview {
    pub author_name: String,
    pub content: String,
}
