use freephoenix_model::{
    Channel, ChannelId, ChannelKind, Guild, GuildId, Message, MessageId, MessageKind, Permissions,
    Role, Thread, User, UserId,
};

pub const ME: u64 = 1_000;

pub fn user_id(id: u64) -> UserId {
    UserId::new(id).unwrap()
}

pub fn channel_id(id: u64) -> ChannelId {
    ChannelId::new(id).unwrap()
}

pub fn user(id: u64) -> User {
    User {
        id: user_id(id),
        name: format!("user-{id}"),
        global_name: None,
        bot: false,
        avatar: None,
    }
}

/// Everyone may see, write and read the history.
pub fn guild(id: u64) -> Guild {
    let id = GuildId::new(id).unwrap();
    Guild {
        id,
        name: format!("Server {id}"),
        owner: user_id(9_999),
        icon: None,
        upload_limit: 1024,
        roles: vec![Role {
            id: id.everyone_role(),
            name: "@everyone".to_owned(),
            permissions: Permissions::VIEW_CHANNEL
                | Permissions::SEND_MESSAGES
                | Permissions::READ_MESSAGE_HISTORY,
            mentionable: false,
        }],
        channels: Vec::new(),
        my_roles: Vec::new(),
        emojis: Vec::new(),
    }
}

pub fn channel(guild: u64, id: u64) -> Channel {
    Channel {
        id: channel_id(id),
        guild: GuildId::new(guild).unwrap(),
        kind: ChannelKind::Text,
        name: format!("channel-{id}"),
        topic: None,
        position: 0,
        parent: None,
        overwrites: Vec::new(),
        thread: None,
    }
}

pub fn message(channel: u64, id: u64, text: &str) -> Message {
    Message {
        id: MessageId::new(id).unwrap(),
        channel: channel_id(channel),
        author: user(2),
        nick: None,
        kind: MessageKind::Regular,
        content: text.to_owned(),
        sent_at_ms: id as i64,
        edited: false,
        attachments: Vec::new(),
        stickers: Vec::new(),
        reactions: Vec::new(),
        embeds: Vec::new(),
        reply_to: None,
        thread: None,
        mentions: Vec::new(),
        mentioned_roles: Vec::new(),
        mentions_everyone: false,
    }
}

pub fn thread(guild: u64, id: u64, parent: u64) -> Channel {
    Channel {
        kind: ChannelKind::Thread,
        parent: Some(channel_id(parent)),
        thread: Some(Thread {
            archived: false,
            archived_at_ms: 0,
            locked: false,
            message_count: 0,
            last_message: None,
        }),
        ..channel(guild, id)
    }
}
