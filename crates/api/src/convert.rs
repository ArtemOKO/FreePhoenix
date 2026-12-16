//! Translates twilight types to ours. Returns `None` for what the client does
//! not use.

use freephoenix_model as model;
use twilight_model::{
    channel::{
        Channel, ChannelType, Message,
        message::MessageType,
        permission_overwrite::{PermissionOverwrite, PermissionOverwriteType},
    },
    gateway::{event::Event, payload::incoming::GuildCreate},
    guild::{Guild, Role},
    id::Id,
    user::{CurrentUser, User},
};

// Both sides hold a non-zero 64-bit number, only the types differ.
fn snowflake<T>(id: Id<T>) -> model::Snowflake {
    model::Snowflake::from(id.into_nonzero())
}

pub fn id<T>(id: model::Snowflake) -> Id<T> {
    Id::from(id.into_nonzero())
}

pub fn user(user: &User) -> model::User {
    model::User {
        id: model::UserId(snowflake(user.id)),
        name: user.name.clone(),
        global_name: user.global_name.clone(),
        bot: user.bot,
    }
}

pub fn current_user(user: &CurrentUser) -> model::User {
    model::User {
        id: model::UserId(snowflake(user.id)),
        name: user.name.clone(),
        global_name: user.global_name.clone(),
        bot: user.bot,
    }
}

pub fn message(message: Message) -> model::Message {
    // Forwarded messages and notices about pins refer to others too.
    let reply_to = (message.kind == MessageType::Reply)
        .then(|| message.reference.as_ref()?.message_id)
        .flatten()
        .map(|original| model::Reply {
            message: model::MessageId(snowflake(original)),
            preview: message
                .referenced_message
                .map(|original| reply_preview(*original)),
        });
    model::Message {
        id: model::MessageId(snowflake(message.id)),
        channel: model::ChannelId(snowflake(message.channel_id)),
        author: user(&message.author),
        nick: message.member.and_then(|member| member.nick),
        kind: match message.kind {
            MessageType::Regular
            | MessageType::Reply
            | MessageType::ChatInputCommand
            | MessageType::ContextMenuCommand => model::MessageKind::Regular,
            MessageType::UserJoin => model::MessageKind::Joined,
            MessageType::GuildBoost
            | MessageType::GuildBoostTier1
            | MessageType::GuildBoostTier2
            | MessageType::GuildBoostTier3 => model::MessageKind::Boosted,
            MessageType::ChannelMessagePinned => model::MessageKind::Pinned,
            MessageType::ThreadCreated => model::MessageKind::ThreadCreated,
            _ => model::MessageKind::OtherNotice,
        },
        content: message.content,
        sent_at_ms: message.timestamp.as_micros() / 1000,
        edited: message.edited_timestamp.is_some(),
        attachments: message
            .attachments
            .into_iter()
            .map(|attachment| model::Attachment {
                file_name: attachment.filename,
                size: attachment.size,
            })
            .collect(),
        stickers: message
            .sticker_items
            .into_iter()
            .map(|sticker| sticker.name)
            .collect(),
        embed_count: message.embeds.len(),
        reply_to,
        mentions: message
            .mentions
            .into_iter()
            .map(|mention| model::Mention {
                user: model::UserId(snowflake(mention.id)),
                nick: mention.member.and_then(|member| member.nick),
                user_name: mention.name,
            })
            .collect(),
        mentioned_roles: roles(&message.mention_roles),
        mentions_everyone: message.mention_everyone,
    }
}

fn reply_preview(original: Message) -> model::ReplyPreview {
    let author = user(&original.author);
    model::ReplyPreview {
        author_name: original
            .member
            .and_then(|member| member.nick)
            .unwrap_or_else(|| author.display_name().to_owned()),
        content: original.content,
    }
}

fn channel(channel: Channel, guild: model::GuildId) -> model::Channel {
    model::Channel {
        id: model::ChannelId(snowflake(channel.id)),
        guild,
        kind: match channel.kind {
            ChannelType::GuildText => model::ChannelKind::Text,
            ChannelType::GuildAnnouncement => model::ChannelKind::Announcement,
            ChannelType::GuildCategory => model::ChannelKind::Category,
            ChannelType::GuildVoice | ChannelType::GuildStageVoice => model::ChannelKind::Voice,
            ChannelType::GuildForum | ChannelType::GuildMedia => model::ChannelKind::Forum,
            _ => model::ChannelKind::Other,
        },
        name: channel.name.unwrap_or_default(),
        topic: channel.topic.filter(|topic| !topic.is_empty()),
        position: channel.position.unwrap_or_default(),
        parent: channel.parent_id.map(|id| model::ChannelId(snowflake(id))),
        overwrites: channel
            .permission_overwrites
            .unwrap_or_default()
            .iter()
            .filter_map(overwrite)
            .collect(),
    }
}

fn overwrite(overwrite: &PermissionOverwrite) -> Option<model::Overwrite> {
    let id = snowflake(overwrite.id);
    Some(model::Overwrite {
        target: match overwrite.kind {
            PermissionOverwriteType::Role => model::OverwriteTarget::Role(model::RoleId(id)),
            PermissionOverwriteType::Member => model::OverwriteTarget::User(model::UserId(id)),
            _ => return None,
        },
        allow: model::Permissions(overwrite.allow.bits()),
        deny: model::Permissions(overwrite.deny.bits()),
    })
}

fn role(role: Role) -> model::Role {
    model::Role {
        id: model::RoleId(snowflake(role.id)),
        name: role.name,
        permissions: model::Permissions(role.permissions.bits()),
    }
}

fn roles<T>(ids: &[Id<T>]) -> Vec<model::RoleId> {
    ids.iter().map(|id| model::RoleId(snowflake(*id))).collect()
}

fn guild(guild: Guild, me: model::UserId) -> model::Guild {
    let id = model::GuildId(snowflake(guild.id));
    model::Guild {
        id,
        name: guild.name,
        owner: model::UserId(snowflake(guild.owner_id)),
        roles: guild.roles.into_iter().map(role).collect(),
        channels: guild
            .channels
            .into_iter()
            .map(|it| channel(it, id))
            .collect(),
        my_roles: guild
            .members
            .iter()
            .find(|member| snowflake(member.user.id) == me.0)
            .map(|member| roles(&member.roles))
            .unwrap_or_default(),
    }
}

pub fn event(event: Event, me: model::UserId) -> Option<model::Event> {
    Some(match event {
        Event::Ready(ready) => model::Event::SessionStarted {
            me: current_user(&ready.user),
            guilds: ready
                .guilds
                .iter()
                .map(|guild| model::GuildId(snowflake(guild.id)))
                .collect(),
        },
        Event::GuildCreate(create) => match *create {
            GuildCreate::Available(it) => model::Event::GuildAvailable(Box::new(guild(it, me))),
            GuildCreate::Unavailable(_) => return None,
        },
        Event::GuildUpdate(update) => model::Event::GuildRenamed {
            guild: model::GuildId(snowflake(update.id)),
            name: update.0.name,
            owner: model::UserId(snowflake(update.0.owner_id)),
        },
        // `unavailable` means an outage: the server comes back by itself.
        Event::GuildDelete(delete) if delete.unavailable != Some(true) => {
            model::Event::GuildRemoved(model::GuildId(snowflake(delete.id)))
        }
        Event::MemberUpdate(update) if snowflake(update.user.id) == me.0 => {
            model::Event::MyRolesChanged {
                guild: model::GuildId(snowflake(update.guild_id)),
                roles: roles(&update.roles),
            }
        }
        Event::RoleCreate(create) => model::Event::RoleChanged {
            guild: model::GuildId(snowflake(create.guild_id)),
            role: role(create.role),
        },
        Event::RoleUpdate(update) => model::Event::RoleChanged {
            guild: model::GuildId(snowflake(update.guild_id)),
            role: role(update.role),
        },
        Event::RoleDelete(delete) => model::Event::RoleRemoved {
            guild: model::GuildId(snowflake(delete.guild_id)),
            role: model::RoleId(snowflake(delete.role_id)),
        },
        Event::ChannelCreate(create) => changed_channel(create.0)?,
        Event::ChannelUpdate(update) => changed_channel(update.0)?,
        Event::ChannelDelete(delete) => model::Event::ChannelRemoved {
            guild: model::GuildId(snowflake(delete.guild_id?)),
            channel: model::ChannelId(snowflake(delete.id)),
        },
        Event::MessageCreate(create) => {
            model::Event::MessageCreated(Box::new(message(create.message)))
        }
        Event::MessageUpdate(update) => {
            model::Event::MessageChanged(Box::new(message((*update).0)))
        }
        Event::MessageDelete(delete) => model::Event::MessagesRemoved {
            channel: model::ChannelId(snowflake(delete.channel_id)),
            messages: vec![model::MessageId(snowflake(delete.id))],
        },
        Event::MessageDeleteBulk(delete) => model::Event::MessagesRemoved {
            channel: model::ChannelId(snowflake(delete.channel_id)),
            messages: delete
                .ids
                .iter()
                .map(|id| model::MessageId(snowflake(*id)))
                .collect(),
        },
        _ => return None,
    })
}

fn changed_channel(it: Channel) -> Option<model::Event> {
    let guild = model::GuildId(snowflake(it.guild_id?));
    Some(model::Event::ChannelChanged(channel(it, guild)))
}
