//! Connects with a bot token, the way Discord allows for other clients.

use std::{sync::Arc, time::Duration};

use freephoenix_model::{
    Channel, ChannelId, Connection, Emoji, Event, GuildId, Member, Message, MessageId, ThreadStart,
    User,
};
use futures_util::{FutureExt, future::BoxFuture};
use tokio::sync::mpsc;
use twilight_gateway::{
    ConfigBuilder, EventTypeFlags, Intents, Shard, ShardId, ShardState, StreamExt as _,
    error::ReceiveMessageErrorType,
};
use twilight_http::{Client, request::channel::reaction::RequestReactionType};
use twilight_http_ratelimiting::RateLimiter;
use twilight_model::{
    gateway::{CloseCode, event::Event as RawEvent},
    http::attachment::Attachment,
    util::Timestamp,
};

use crate::{
    ApiError, Endpoints, MAX_PAGE, NewFile, NewMessage, Rest, Session, ThreadPage, Update, convert,
    crypto,
};

/// Enough for a burst of servers at the start. When the reader is slower, the
/// gateway waits for it.
const UPDATE_BUFFER: usize = 256;

/// Suggestions for a mention.
const FOUND_MEMBERS: u16 = 10;

const ARCHIVED_THREADS: u64 = 50;

/// A large file over a slow connection takes its time.
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// twilight doubles the delay after each failed attempt up to four minutes.
/// After this many we start over, so that the client is back soon after the
/// network is.
const MAX_RECONNECT_ATTEMPTS: u8 = 5;

const INTENTS: Intents = Intents::GUILDS
    .union(Intents::GUILD_MESSAGES)
    .union(Intents::GUILD_EMOJIS_AND_STICKERS)
    .union(Intents::GUILD_MESSAGE_REACTIONS)
    .union(Intents::GUILD_MESSAGE_TYPING);

const WANTED_EVENTS: EventTypeFlags = EventTypeFlags::READY
    .union(EventTypeFlags::RESUMED)
    .union(EventTypeFlags::GUILD_CREATE)
    .union(EventTypeFlags::GUILD_UPDATE)
    .union(EventTypeFlags::GUILD_DELETE)
    .union(EventTypeFlags::MEMBER_UPDATE)
    .union(EventTypeFlags::ROLE_CREATE)
    .union(EventTypeFlags::ROLE_UPDATE)
    .union(EventTypeFlags::ROLE_DELETE)
    .union(EventTypeFlags::CHANNEL_CREATE)
    .union(EventTypeFlags::CHANNEL_UPDATE)
    .union(EventTypeFlags::CHANNEL_DELETE)
    .union(EventTypeFlags::MESSAGE_CREATE)
    .union(EventTypeFlags::MESSAGE_UPDATE)
    .union(EventTypeFlags::MESSAGE_DELETE)
    .union(EventTypeFlags::MESSAGE_DELETE_BULK)
    .union(EventTypeFlags::GUILD_EMOJIS_UPDATE)
    .union(EventTypeFlags::REACTION_ADD)
    .union(EventTypeFlags::REACTION_REMOVE)
    .union(EventTypeFlags::REACTION_REMOVE_ALL)
    .union(EventTypeFlags::REACTION_REMOVE_EMOJI)
    .union(EventTypeFlags::TYPING_START)
    .union(EventTypeFlags::THREAD_CREATE)
    .union(EventTypeFlags::THREAD_UPDATE)
    .union(EventTypeFlags::THREAD_DELETE)
    .union(EventTypeFlags::THREAD_LIST_SYNC);

/// Checks the token and starts receiving events.
///
/// Must run inside a tokio runtime. Returns after Discord accepted the token;
/// the live connection is still being made then and reports through
/// [`Session::updates`].
pub async fn connect(token: &str, endpoints: &Endpoints) -> Result<Session, ApiError> {
    crypto::install_provider();

    // Both clients have to count their requests together.
    let limiter = RateLimiter::default();
    let new_client = || {
        let client = Client::builder()
            .token(token.to_owned())
            .ratelimiter(Some(limiter.clone()));
        match &endpoints.rest {
            Some(host) => client.proxy(host.clone(), true),
            None => client,
        }
    };
    let client = Arc::new(new_client().build());
    let upload_client = new_client().timeout(UPLOAD_TIMEOUT).build();
    let me = convert::current_user(&client.current_user().await?.model().await?);

    let (sender, updates) = mpsc::channel(UPDATE_BUFFER);
    tokio::spawn(run_gateway(
        token.to_owned(),
        endpoints.gateway.clone(),
        me.clone(),
        sender,
    ));
    Ok(Session {
        me,
        rest: Arc::new(BotRest {
            client,
            upload_client,
        }),
        updates,
    })
}

/// Discord accepts only these letters, like twilight.
fn ascii_name(name: &str) -> String {
    let is_allowed = |it: char| it.is_ascii_alphanumeric() || matches!(it, '.' | '-' | '_');
    name.chars()
        .map(|it| if is_allowed(it) { it } else { '_' })
        .collect()
}

fn attachment((index, file): (usize, NewFile)) -> Attachment {
    let name = ascii_name(&file.name);
    let title = (name != file.name).then(|| {
        let stem = file.name.rsplit_once('.').map(|(stem, _)| stem);
        stem.unwrap_or(&file.name).to_owned()
    });
    let mut attachment = Attachment::from_bytes(name, file.bytes, index as u64);
    attachment.title = title;
    attachment
}

struct BotRest {
    client: Arc<Client>,
    /// The same, but it waits longer.
    upload_client: Client,
}

impl Rest for BotRest {
    fn messages(
        &self,
        channel: ChannelId,
        before: Option<MessageId>,
        limit: u16,
    ) -> BoxFuture<'_, Result<Vec<Message>, ApiError>> {
        async move {
            let limit = limit.clamp(1, MAX_PAGE);
            let request = self.client.channel_messages(convert::id(channel.0));
            let response = match before {
                Some(before) => request.before(convert::id(before.0)).limit(limit).await?,
                None => request.limit(limit).await?,
            };
            // Discord sends the newest message first.
            let messages = response.models().await?;
            Ok(messages.into_iter().rev().map(convert::message).collect())
        }
        .boxed()
    }

    fn send_message(
        &self,
        channel: ChannelId,
        message: NewMessage,
    ) -> BoxFuture<'_, Result<Message, ApiError>> {
        async move {
            let files: Vec<_> = message
                .files
                .into_iter()
                .enumerate()
                .map(attachment)
                .collect();
            let client = match files.is_empty() {
                true => &self.client,
                false => &self.upload_client,
            };
            let mut request = client
                .create_message(convert::id(channel.0))
                .attachments(&files);
            if !message.content.is_empty() {
                request = request.content(&message.content);
            }
            if let Some(original) = message.reply_to {
                request = request.reply(convert::id(original.0));
            }
            Ok(convert::message(request.await?.model().await?))
        }
        .boxed()
    }

    fn edit_message(
        &self,
        channel: ChannelId,
        message: MessageId,
        content: String,
    ) -> BoxFuture<'_, Result<Message, ApiError>> {
        async move {
            let response = self
                .client
                .update_message(convert::id(channel.0), convert::id(message.0))
                .content(Some(&content))
                .await?;
            Ok(convert::message(response.model().await?))
        }
        .boxed()
    }

    fn delete_message(
        &self,
        channel: ChannelId,
        message: MessageId,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        async move {
            self.client
                .delete_message(convert::id(channel.0), convert::id(message.0))
                .await?;
            Ok(())
        }
        .boxed()
    }

    fn react(
        &self,
        channel: ChannelId,
        message: MessageId,
        emoji: Emoji,
        add: bool,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        async move {
            let emoji = match &emoji {
                Emoji::Unicode(name) => RequestReactionType::Unicode { name },
                Emoji::Custom { id, name, .. } => RequestReactionType::Custom {
                    id: convert::id(id.0),
                    name: Some(name),
                },
            };
            let (channel, message) = (convert::id(channel.0), convert::id(message.0));
            if add {
                self.client
                    .create_reaction(channel, message, &emoji)
                    .await?;
            } else {
                self.client
                    .delete_current_user_reaction(channel, message, &emoji)
                    .await?;
            }
            Ok(())
        }
        .boxed()
    }

    fn start_typing(&self, channel: ChannelId) -> BoxFuture<'_, Result<(), ApiError>> {
        async move {
            self.client
                .create_typing_trigger(convert::id(channel.0))
                .await?;
            Ok(())
        }
        .boxed()
    }

    fn create_thread(
        &self,
        channel: ChannelId,
        name: String,
        start: ThreadStart,
    ) -> BoxFuture<'_, Result<Channel, ApiError>> {
        async move {
            let parent = convert::id(channel.0);
            let thread = match start {
                ThreadStart::Message(message) => {
                    self.client
                        .create_thread_from_message(parent, convert::id(message.0), &name)
                        .await?
                        .model()
                        .await?
                }
                ThreadStart::Post(text) => {
                    let request = self.client.create_forum_thread(parent, &name);
                    let post = request.message().content(&text).await?;
                    post.model().await?.channel
                }
            };
            convert::thread(thread)
                .ok_or_else(|| ApiError::Unexpected("the thread has no server".to_owned()))
        }
        .boxed()
    }

    fn archived_threads(
        &self,
        channel: ChannelId,
        before_ms: Option<i64>,
    ) -> BoxFuture<'_, Result<ThreadPage, ApiError>> {
        async move {
            let before = before_ms
                .and_then(|time| Timestamp::from_micros(time * 1000).ok())
                .map(|time| time.iso_8601().to_string());
            let mut request = self
                .client
                .public_archived_threads(convert::id(channel.0))
                .limit(ARCHIVED_THREADS);
            if let Some(before) = &before {
                request = request.before(before);
            }
            let page = request.await?.model().await?;
            Ok(ThreadPage {
                has_more: page.has_more.unwrap_or_default(),
                threads: page
                    .threads
                    .into_iter()
                    .filter_map(convert::thread)
                    .collect(),
            })
        }
        .boxed()
    }

    fn find_members(
        &self,
        guild: GuildId,
        name: String,
    ) -> BoxFuture<'_, Result<Vec<Member>, ApiError>> {
        async move {
            let request = self
                .client
                .search_guild_members(convert::id(guild.0), &name)
                .limit(FOUND_MEMBERS);
            let members = request.await?.models().await?;
            Ok(members.into_iter().map(convert::member).collect())
        }
        .boxed()
    }
}

/// Reads the gateway until it closes for good or nobody reads the updates.
async fn run_gateway(
    token: String,
    address: Option<String>,
    me: User,
    updates: mpsc::Sender<Update>,
) {
    let new_shard = |intents: Intents, previous: Option<&Shard>| {
        let mut config = ConfigBuilder::new(token.clone(), intents);
        if let Some(address) = &address {
            config = config.proxy_url(address.clone());
        }
        // Continue the old session, so that no events are lost.
        if let Some((shard, session)) = previous.and_then(|it| Some((it, it.session()?))) {
            config = config.session(session.clone());
            if let Some(url) = shard.resume_url() {
                config = config.resume_url(url.to_owned());
            }
        }
        Shard::with_config(ShardId::ONE, config.build())
    };

    let mut intents = INTENTS | Intents::MESSAGE_CONTENT;
    let mut shard = new_shard(intents, None);
    let mut connection = Connection::Connecting;
    let mut close_code = None;

    loop {
        let next = tokio::select! {
            next = shard.next_event(WANTED_EVENTS) => next,
            () = updates.closed() => return,
        };
        let update = match next {
            Some(Ok(RawEvent::GatewayClose(frame))) => {
                close_code = frame.and_then(|frame| CloseCode::try_from(frame.code).ok());
                tracing::info!(code = ?close_code, "gateway closed");
                None
            }
            Some(Ok(event)) => convert::event(event, me.id),
            Some(Err(error)) => {
                // The error itself can contain messages, so it stays out of the log.
                let reason = match error.kind() {
                    ReceiveMessageErrorType::Compression => "cannot decompress an event",
                    ReceiveMessageErrorType::Deserializing { .. } => "unknown event format",
                    ReceiveMessageErrorType::Reconnect => "cannot reconnect",
                    _ => "unknown",
                };
                tracing::warn!(reason, "gateway error");
                None
            }
            None => {
                if close_code == Some(CloseCode::DisallowedIntents)
                    && intents.contains(Intents::MESSAGE_CONTENT)
                {
                    if updates.send(Update::MessageContentDenied).await.is_err() {
                        return;
                    }
                    intents.remove(Intents::MESSAGE_CONTENT);
                    close_code = None;
                    shard = new_shard(intents, None);
                    continue;
                }
                // The receiver may be gone, then nobody needs the reason.
                let _ = updates.send(Update::Closed(fatal_error(close_code))).await;
                return;
            }
        };

        let now = match shard.state() {
            ShardState::Active => Connection::Online,
            _ if connection == Connection::Connecting => Connection::Connecting,
            _ => Connection::Reconnecting,
        };
        // The state goes first: a new session replaces what was known before.
        if now != connection {
            connection = now;
            let event = Event::Connection(connection);
            if updates.send(Update::Event(event)).await.is_err() {
                return;
            }
        }
        if let Some(event) = update
            && updates.send(Update::Event(event)).await.is_err()
        {
            return;
        }

        if let ShardState::Disconnected { reconnect_attempts } = shard.state()
            && reconnect_attempts >= MAX_RECONNECT_ATTEMPTS
        {
            shard = new_shard(intents, Some(&shard));
        }
    }
}

fn fatal_error(code: Option<CloseCode>) -> ApiError {
    match code {
        Some(CloseCode::AuthenticationFailed) => ApiError::Unauthorized,
        Some(CloseCode::ShardingRequired) => ApiError::TooManyServers,
        Some(code) => ApiError::Unexpected(format!("the connection closed: {code}")),
        None => ApiError::Unexpected("the connection closed".to_owned()),
    }
}
