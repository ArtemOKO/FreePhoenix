use std::fmt;

use serde::{Deserialize, Serialize};

use crate::EmojiId;

/// The picture is the same one in texts, reactions and the list of a server.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Emoji {
    /// One of the emoji that fonts have.
    Unicode(String),
    /// Made by a server.
    Custom {
        id: EmojiId,
        name: String,
        animated: bool,
    },
}

impl Emoji {
    /// Still, also for the animated ones.
    pub fn picture_url(id: EmojiId) -> String {
        format!("https://cdn.discordapp.com/emojis/{id}.webp")
    }

    /// A server can rename its emoji, so only the identifier counts.
    pub fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Custom { id, .. }, Self::Custom { id: other, .. }) => id == other,
            _ => self == other,
        }
    }
}

/// The way an emoji is written in a message.
impl fmt::Display for Emoji {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unicode(text) => formatter.write_str(text),
            Self::Custom { id, name, animated } => {
                write!(
                    formatter,
                    "<{}:{name}:{id}>",
                    if *animated { "a" } else { "" }
                )
            }
        }
    }
}

/// The same emoji of one or several people under a message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: Emoji,
    pub count: u64,
    /// The signed-in account is among them.
    pub by_me: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sticker {
    pub name: String,
    /// Missing for animations in a format that this version cannot draw.
    pub picture: Option<String>,
}
