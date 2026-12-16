use crate::{Channel, ChannelId, Guild, GuildId, Message, MessageId, Role, RoleId, User, UserId};

/// Something that changed on Discord's side or in the connection to it.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Connection(Connection),
    /// A new session started. Everything known before may be out of date; the
    /// servers follow one by one as [`Event::GuildAvailable`].
    SessionStarted {
        me: User,
        guilds: Vec<GuildId>,
    },
    GuildAvailable(Box<Guild>),
    GuildChanged {
        guild: GuildId,
        name: String,
        owner: UserId,
        icon: Option<String>,
        upload_limit: u64,
    },
    /// The account is no longer on the server. A server that is only down for
    /// a while is not reported.
    GuildRemoved(GuildId),
    MyRolesChanged {
        guild: GuildId,
        roles: Vec<RoleId>,
    },
    RoleChanged {
        guild: GuildId,
        role: Role,
    },
    RoleRemoved {
        guild: GuildId,
        role: RoleId,
    },
    ChannelChanged(Channel),
    ChannelRemoved {
        guild: GuildId,
        channel: ChannelId,
    },
    MessageCreated(Box<Message>),
    MessageChanged(Box<Message>),
    MessagesRemoved {
        channel: ChannelId,
        messages: Vec<MessageId>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    Connecting,
    Online,
    /// The connection was lost and is being restored automatically.
    Reconnecting,
}
