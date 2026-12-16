use serde::{Deserialize, Serialize};

use crate::{ChannelId, GuildId, Permissions, RoleId, UserId};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub id: ChannelId,
    pub guild: GuildId,
    pub kind: ChannelKind,
    pub name: String,
    pub topic: Option<String>,
    pub position: i32,
    /// The category the channel is in.
    pub parent: Option<ChannelId>,
    pub overwrites: Vec<Overwrite>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelKind {
    Text,
    Announcement,
    Category,
    Voice,
    Forum,
    /// Kinds that this version does not know.
    Other,
}

impl ChannelKind {
    /// Whether this version can open the channel and show its messages.
    pub const fn has_timeline(self) -> bool {
        matches!(self, Self::Text | Self::Announcement)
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
