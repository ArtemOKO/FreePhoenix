//! Translates twilight types to ours. Returns `None` for what the client does
//! not use.

use freephoenix_model as model;
use model::{Picture, PictureKind};
use twilight_model::{
    channel::{
        Attachment, AttachmentFlags, Channel, ChannelType, Message,
        message::{
            Embed, EmojiReactionType, MessageType,
            sticker::{MessageSticker, StickerFormatType},
        },
        permission_overwrite::{PermissionOverwrite, PermissionOverwriteType},
    },
    gateway::{event::Event, payload::incoming::GuildCreate},
    guild::{Emoji, Guild, Member, PremiumTier, Role},
    id::Id,
    user::{CurrentUser, User},
    util::ImageHash,
};

use crate::files::is_discord_file;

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
        avatar: user.avatar.map(|hash| avatar(user.id, hash)),
    }
}

pub fn current_user(user: &CurrentUser) -> model::User {
    model::User {
        id: model::UserId(snowflake(user.id)),
        name: user.name.clone(),
        global_name: user.global_name.clone(),
        bot: user.bot,
        avatar: user.avatar.map(|hash| avatar(user.id, hash)),
    }
}

pub fn message(message: Message) -> model::Message {
    let is_starter = message.kind == MessageType::ThreadStarterMessage;
    if is_starter && let Some(original) = message.referenced_message {
        return model::Message {
            id: model::MessageId(snowflake(message.id)),
            channel: model::ChannelId(snowflake(message.channel_id)),
            kind: model::MessageKind::ThreadStarter,
            // Those stay with the original.
            reactions: Vec::new(),
            thread: None,
            ..self::message(*original)
        };
    }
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
            MessageType::ThreadCreated => model::MessageKind::ThreadCreated(
                message
                    .reference
                    .as_ref()
                    .and_then(|it| it.channel_id)
                    .map(|id| model::ChannelId(snowflake(id))),
            ),
            _ => model::MessageKind::OtherNotice,
        },
        content: message.content,
        sent_at_ms: message.timestamp.as_micros() / 1000,
        edited: message.edited_timestamp.is_some(),
        attachments: message.attachments.into_iter().map(attachment).collect(),
        stickers: message.sticker_items.into_iter().map(sticker).collect(),
        reactions: message
            .reactions
            .into_iter()
            .map(|reaction| model::Reaction {
                emoji: reaction_emoji(reaction.emoji),
                count: reaction.count,
                by_me: reaction.me,
            })
            .collect(),
        embeds: message.embeds.into_iter().map(embed).collect(),
        thread: message.thread.and_then(thread).map(Box::new),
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

fn avatar<T>(user: Id<T>, hash: ImageHash) -> String {
    format!("https://cdn.discordapp.com/avatars/{user}/{hash}.webp")
}

fn guild_icon<T>(guild: Id<T>, hash: ImageHash) -> String {
    format!("https://cdn.discordapp.com/icons/{guild}/{hash}.webp")
}

/// The biggest file for accounts without Nitro.
fn upload_limit(tier: PremiumTier) -> u64 {
    let megabytes = match tier {
        PremiumTier::Tier2 => 50,
        PremiumTier::Tier3 => 100,
        _ => 10,
    };
    megabytes * 1024 * 1024
}

fn attachment(attachment: Attachment) -> model::Attachment {
    let kind = match attachment.content_type.as_deref() {
        Some("image/gif") => Some(PictureKind::Animated),
        Some(kind) if kind.starts_with("image/svg") => None,
        Some(kind) if kind.starts_with("image/") => Some(PictureKind::Still),
        Some(kind) if kind.starts_with("video/") => Some(PictureKind::Video),
        _ => None,
    };
    // Discord replaces other than Latin letters in the name and keeps the
    // original one in the title.
    let file_name = match attachment.title.filter(|title| !title.is_empty()) {
        Some(title) => match attachment.filename.rsplit_once('.') {
            Some((_, extension)) => format!("{title}.{extension}"),
            None => title,
        },
        None => attachment.filename.clone(),
    };
    model::Attachment {
        file_name,
        size: attachment.size,
        description: attachment.description.filter(|it| !it.is_empty()),
        picture: kind
            .zip(attachment.width.zip(attachment.height))
            .filter(|_| is_discord_file(&attachment.proxy_url))
            .map(|(kind, (width, height))| Picture {
                url: attachment.proxy_url,
                width: width.try_into().unwrap_or(u32::MAX),
                height: height.try_into().unwrap_or(u32::MAX),
                kind,
            }),
        url: attachment.url,
        spoiler: attachment.filename.starts_with("SPOILER_")
            || attachment
                .flags
                .is_some_and(|flags| flags.contains(AttachmentFlags::IS_SPOILER)),
    }
}

fn sticker(sticker: MessageSticker) -> model::Sticker {
    let id = sticker.id;
    model::Sticker {
        name: sticker.name,
        picture: match sticker.format_type {
            StickerFormatType::Png | StickerFormatType::Apng => {
                Some(format!("https://cdn.discordapp.com/stickers/{id}.png"))
            }
            StickerFormatType::Gif => {
                Some(format!("https://media.discordapp.net/stickers/{id}.gif"))
            }
            _ => None,
        },
    }
}

fn reaction_emoji(emoji: EmojiReactionType) -> model::Emoji {
    match emoji {
        EmojiReactionType::Custom { animated, id, name } => model::Emoji::Custom {
            id: model::EmojiId(snowflake(id)),
            name: name.unwrap_or_else(|| "deleted".to_owned()),
            animated,
        },
        EmojiReactionType::Unicode { name } => model::Emoji::Unicode(name),
    }
}

/// Emoji that the server lost with its boosts cannot be used, and the ones for
/// some roles only are left out.
fn emojis(emojis: Vec<Emoji>) -> Vec<model::Emoji> {
    emojis
        .into_iter()
        .filter(|emoji| emoji.available && emoji.roles.is_empty())
        .map(|emoji| model::Emoji::Custom {
            id: model::EmojiId(snowflake(emoji.id)),
            name: emoji.name,
            animated: emoji.animated,
        })
        .collect()
}

/// Bots and sites choose these addresses, so they can be anything.
fn web_address(url: Option<String>) -> Option<String> {
    url.filter(|url| url.starts_with("https://") || url.starts_with("http://"))
}

/// A picture of an embed. Without Discord's proxy it is not shown.
fn embed_picture(
    proxy_url: Option<String>,
    width: Option<u64>,
    height: Option<u64>,
    kind: PictureKind,
) -> Option<Picture> {
    let size = |size: Option<u64>, usual: u32| match size {
        None | Some(0) => usual,
        Some(size) => size.try_into().unwrap_or(u32::MAX),
    };
    Some(Picture {
        url: proxy_url.filter(|url| is_discord_file(url))?,
        width: size(width, 400),
        height: size(height, 300),
        kind,
    })
}

fn embed(embed: Embed) -> model::Embed {
    let is_picture = matches!(embed.kind.as_str(), "image" | "gifv");
    let thumbnail_kind = match embed.kind.as_str() {
        "gifv" => PictureKind::Animated,
        _ if embed.video.is_some() => PictureKind::Video,
        _ => PictureKind::Still,
    };
    let mut thumbnail = embed
        .thumbnail
        .and_then(|it| embed_picture(it.proxy_url, it.width, it.height, thumbnail_kind));
    let mut picture = embed
        .image
        .and_then(|it| embed_picture(it.proxy_url, it.width, it.height, PictureKind::Still));
    // Discord calls the only picture of these a thumbnail.
    if picture.is_none() && (is_picture || embed.video.is_some() || embed.kind == "article") {
        picture = thumbnail.take();
    }
    let icon = |url: Option<String>| url.filter(|url| is_discord_file(url));
    model::Embed {
        is_picture: is_picture && picture.is_some(),
        url: web_address(embed.url),
        provider: embed.provider.and_then(|provider| provider.name),
        author: embed.author.map(|author| model::EmbedLine {
            text: author.name,
            url: web_address(author.url),
            icon: icon(author.proxy_icon_url),
        }),
        title: embed.title,
        description: embed.description,
        color: embed.color,
        fields: embed
            .fields
            .into_iter()
            .map(|field| model::EmbedField {
                name: field.name,
                value: field.value,
                inline: field.inline,
            })
            .collect(),
        picture,
        thumbnail,
        footer: embed.footer.map(|footer| model::EmbedLine {
            text: footer.text,
            url: None,
            icon: icon(footer.proxy_icon_url),
        }),
        sent_at_ms: embed.timestamp.map(|time| time.as_micros() / 1000),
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
            ChannelType::AnnouncementThread
            | ChannelType::PublicThread
            | ChannelType::PrivateThread => model::ChannelKind::Thread,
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
        thread: channel.thread_metadata.map(|data| model::Thread {
            archived: data.archived,
            archived_at_ms: data.archive_timestamp.as_micros() / 1000,
            locked: data.locked,
            message_count: channel.message_count.unwrap_or_default(),
            last_message: channel
                .last_message_id
                .map(|id| model::MessageId(snowflake(id))),
        }),
    }
}

/// `None` for anything that is not a thread of a server.
pub fn thread(thread: Channel) -> Option<model::Channel> {
    let guild = model::GuildId(snowflake(thread.guild_id?));
    Some(channel(thread, guild)).filter(|it| it.thread.is_some())
}

pub fn member(member: Member) -> model::Member {
    model::Member {
        user: user(&member.user),
        nick: member.nick,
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
        mentionable: role.mentionable,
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
        icon: guild.icon.map(|hash| guild_icon(guild.id, hash)),
        upload_limit: upload_limit(guild.premium_tier),
        roles: guild.roles.into_iter().map(role).collect(),
        channels: guild
            .channels
            .into_iter()
            .chain(guild.threads)
            .map(|it| channel(it, id))
            .collect(),
        my_roles: guild
            .members
            .iter()
            .find(|member| snowflake(member.user.id) == me.0)
            .map(|member| roles(&member.roles))
            .unwrap_or_default(),
        emojis: emojis(guild.emojis),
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
        Event::GuildUpdate(update) => model::Event::GuildChanged {
            guild: model::GuildId(snowflake(update.id)),
            icon: update.icon.map(|hash| guild_icon(update.id, hash)),
            upload_limit: upload_limit(update.premium_tier),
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
        Event::ThreadCreate(create) => model::Event::ChannelChanged(thread(create.0)?),
        Event::ThreadUpdate(update) => model::Event::ChannelChanged(thread(update.0)?),
        Event::ThreadDelete(delete) => model::Event::ChannelRemoved {
            guild: model::GuildId(snowflake(delete.guild_id)),
            channel: model::ChannelId(snowflake(delete.id)),
        },
        Event::ThreadListSync(sync) => model::Event::ThreadsSynced {
            guild: model::GuildId(snowflake(sync.guild_id)),
            parents: sync
                .channel_ids
                .iter()
                .map(|id| model::ChannelId(snowflake(*id)))
                .collect(),
            threads: sync
                .threads
                .into_iter()
                .map(|it| channel(it, model::GuildId(snowflake(sync.guild_id))))
                .collect(),
        },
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
        Event::GuildEmojisUpdate(update) => model::Event::GuildEmojisChanged {
            guild: model::GuildId(snowflake(update.guild_id)),
            emojis: emojis(update.emojis),
        },
        Event::ReactionAdd(add) => model::Event::ReactionAdded {
            channel: model::ChannelId(snowflake(add.channel_id)),
            message: model::MessageId(snowflake(add.message_id)),
            by_me: snowflake(add.user_id) == me.0,
            emoji: reaction_emoji(add.0.emoji),
        },
        Event::ReactionRemove(remove) => model::Event::ReactionRemoved {
            channel: model::ChannelId(snowflake(remove.channel_id)),
            message: model::MessageId(snowflake(remove.message_id)),
            by_me: snowflake(remove.user_id) == me.0,
            emoji: reaction_emoji(remove.0.emoji),
        },
        Event::ReactionRemoveAll(clear) => model::Event::ReactionsCleared {
            channel: model::ChannelId(snowflake(clear.channel_id)),
            message: model::MessageId(snowflake(clear.message_id)),
            emoji: None,
        },
        Event::ReactionRemoveEmoji(clear) => model::Event::ReactionsCleared {
            channel: model::ChannelId(snowflake(clear.channel_id)),
            message: model::MessageId(snowflake(clear.message_id)),
            emoji: Some(reaction_emoji(clear.emoji)),
        },
        Event::TypingStart(typing) if snowflake(typing.user_id) != me.0 => {
            // Discord sends the person along on servers.
            let member = typing.member?;
            let name = member
                .nick
                .unwrap_or_else(|| user(&member.user).display_name().to_owned());
            model::Event::Typing {
                channel: model::ChannelId(snowflake(typing.channel_id)),
                user: model::UserId(snowflake(typing.user_id)),
                name,
            }
        }
        _ => return None,
    })
}

fn changed_channel(it: Channel) -> Option<model::Event> {
    let guild = model::GuildId(snowflake(it.guild_id?));
    Some(model::Event::ChannelChanged(channel(it, guild)))
}
