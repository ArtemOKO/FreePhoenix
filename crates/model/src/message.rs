use serde::{Deserialize, Serialize};

use crate::{
    Attachment, Channel, ChannelId, Embed, Emoji, MessageId, Reaction, RoleId, Sticker, User,
    UserId,
};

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
    pub stickers: Vec<Sticker>,
    /// In the order in which they were added.
    pub reactions: Vec<Reaction>,
    pub embeds: Vec<Embed>,
    pub reply_to: Option<Reply>,
    /// The thread that began with this message.
    pub thread: Option<Box<Channel>>,
    /// The people that the text mentions, with their names.
    pub mentions: Vec<Mention>,
    pub mentioned_roles: Vec<RoleId>,
    /// `@everyone` or `@here` in the text really called everyone.
    pub mentions_everyone: bool,
}

impl Message {
    /// The longest text, in characters, for accounts without Nitro.
    pub const MAX_CHARS: usize = 2000;

    pub fn author_name(&self) -> &str {
        self.nick
            .as_deref()
            .unwrap_or_else(|| self.author.display_name())
    }

    pub fn add_reaction(&mut self, emoji: &Emoji, by_me: bool) {
        match self.reactions.iter_mut().find(|it| it.emoji.is_same(emoji)) {
            // Discord can report the same thing twice after a reconnect.
            Some(reaction) if by_me && reaction.by_me => {}
            Some(reaction) => {
                reaction.count += 1;
                reaction.by_me |= by_me;
            }
            None => self.reactions.push(Reaction {
                emoji: emoji.clone(),
                count: 1,
                by_me,
            }),
        }
    }

    pub fn remove_reaction(&mut self, emoji: &Emoji, by_me: bool) {
        if let Some(reaction) = self.reactions.iter_mut().find(|it| it.emoji.is_same(emoji))
            && (!by_me || reaction.by_me)
        {
            reaction.count = reaction.count.saturating_sub(1);
            reaction.by_me &= !by_me;
        }
        self.reactions.retain(|it| it.count > 0);
    }

    /// Removes one emoji of all people, or all of them.
    pub fn clear_reactions(&mut self, emoji: Option<&Emoji>) {
        self.reactions
            .retain(|it| emoji.is_some_and(|emoji| !it.emoji.is_same(emoji)));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageKind {
    /// Written by a person or a bot.
    Regular,
    Joined,
    Boosted,
    Pinned,
    /// The text is the name of the thread.
    ThreadCreated(Option<ChannelId>),
    /// Repeats the message that a thread began with, as its first one.
    ThreadStarter,
    /// Notices that this version does not know.
    OtherNotice,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mention {
    pub user: UserId,
    /// The name on this server, if Discord sent one.
    pub nick: Option<String>,
    /// Discord does not send the display name here.
    pub user_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub message: MessageId,
    /// `None` when the original was deleted or Discord did not send it.
    pub preview: Option<ReplyPreview>,
}

/// The message that a reply answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyPreview {
    pub author_name: String,
    pub content: String,
}
