//! Connects with a bot token, the way Discord allows for other clients.

use std::sync::{Arc, Once};

use freephoenix_model::{ChannelId, Connection, Event, Message, MessageId, User};
use futures_util::{FutureExt, future::BoxFuture};
use tokio::sync::mpsc;
use twilight_gateway::{
    ConfigBuilder, EventTypeFlags, Intents, Shard, ShardId, ShardState, StreamExt as _,
    error::ReceiveMessageErrorType,
};
use twilight_http::Client;
use twilight_model::gateway::{CloseCode, event::Event as RawEvent};

use crate::{ApiError, Endpoints, MAX_PAGE, Rest, Session, Update, convert};

/// Enough for a burst of servers at the start. When the reader is slower, the
/// gateway waits for it.
const UPDATE_BUFFER: usize = 256;

/// twilight doubles the delay after each failed attempt up to four minutes.
/// After this many we start over, so that the client is back soon after the
/// network is.
const MAX_RECONNECT_ATTEMPTS: u8 = 5;

const INTENTS: Intents = Intents::GUILDS.union(Intents::GUILD_MESSAGES);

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
    .union(EventTypeFlags::MESSAGE_DELETE_BULK);

/// Checks the token and starts receiving events.
///
/// Must run inside a tokio runtime. Returns after Discord accepted the token;
/// the live connection is still being made then and reports through
/// [`Session::updates`].
pub async fn connect(token: &str, endpoints: &Endpoints) -> Result<Session, ApiError> {
    install_crypto_provider();

    let mut client = Client::builder().token(token.to_owned());
    if let Some(host) = &endpoints.rest {
        client = client.proxy(host.clone(), true);
    }
    let client = Arc::new(client.build());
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
        rest: Arc::new(BotRest { client }),
        updates,
    })
}

/// rustls cannot choose between its implementations when a program contains
/// several, so it has to be told once.
///
/// `ring` is marked as deprecated for having no post-quantum key exchange. The
/// alternative, aws-lc, is a large C library with its own build tools.
#[allow(deprecated)]
fn install_crypto_provider() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // Fails only if one is installed already, which is just as good.
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

struct BotRest {
    client: Arc<Client>,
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
        content: String,
        reply_to: Option<MessageId>,
    ) -> BoxFuture<'_, Result<Message, ApiError>> {
        async move {
            let mut request = self
                .client
                .create_message(convert::id(channel.0))
                .content(&content);
            if let Some(original) = reply_to {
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
