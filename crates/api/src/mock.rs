//! A fake Discord on the local computer: just enough REST and gateway for the
//! client, with state that tests can change.

use std::{
    collections::HashMap,
    io::{self, Write},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use axum::{
    Json, Router,
    extract::{
        DefaultBodyLimit, FromRequest, Multipart, Path, Query, RawQuery, Request, State,
        WebSocketUpgrade,
        ws::{CloseFrame, Message as Frame, WebSocket},
    },
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, patch, post, put},
};
use serde_json::{Value, json};
use tokio::{net::TcpListener, sync::watch, task::JoinHandle};

use crate::Endpoints;

/// The only token the fake server accepts.
pub const TOKEN: &str = "mock-token-for-tests";

pub const BOT_ID: u64 = 1_000;
const MESSAGE_CONTENT_INTENT: u64 = 1 << 15;

/// 2026-01-01 as the creation time of an identifier.
const FIRST_MESSAGE_ID: u64 = (1_767_225_600_000 - 1_420_070_400_000) << 22;
const MILLISECOND: u64 = 1 << 22;

/// Stops serving when dropped.
pub struct MockDiscord {
    shared: Arc<Shared>,
    address: String,
    server: JoinHandle<()>,
}

struct Shared {
    state: Mutex<MockState>,
    /// Grows with every event, to wake the connections.
    event_count: watch::Sender<usize>,
    /// Changes when all connections must drop.
    generation: watch::Sender<u64>,
    next_message: AtomicU64,
}

#[derive(Default)]
struct MockState {
    guilds: Vec<Value>,
    messages: HashMap<u64, Vec<Value>>,
    /// Everything sent since the start. The index is the sequence number minus
    /// one, so a resumed connection continues from any point.
    events: Vec<(String, Value)>,
    log: Vec<String>,
    deny_message_content: bool,
    refuse_resume: bool,
    fail_sending: bool,
    offline: bool,
    /// The newest first. They are not sent with the server.
    archived_threads: Vec<Value>,
    members: Vec<Value>,
    /// By address, without `https://` and what follows a question mark.
    files: HashMap<String, Vec<u8>>,
}

impl MockDiscord {
    pub async fn start() -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            event_count: watch::Sender::new(0),
            generation: watch::Sender::new(0),
            next_message: AtomicU64::new(FIRST_MESSAGE_ID),
        });
        let router = Router::new()
            .route("/", get(gateway))
            .route("/api/v10/users/@me", get(current_user))
            .route(
                "/api/v10/channels/{channel}/messages",
                get(list_messages).post(create_message),
            )
            .route(
                "/api/v10/channels/{channel}/messages/{message}",
                patch(edit_message).delete(delete_message),
            )
            .route(
                "/api/v10/channels/{channel}/messages/{message}/reactions/{emoji}/@me",
                put(add_reaction).delete(remove_reaction),
            )
            .route("/api/v10/channels/{channel}/typing", post(start_typing))
            .route("/api/v10/channels/{channel}/threads", post(create_post))
            .route(
                "/api/v10/channels/{channel}/messages/{message}/threads",
                post(create_thread),
            )
            .route(
                "/api/v10/channels/{channel}/threads/archived/public",
                get(archived_threads),
            )
            .route("/api/v10/guilds/{guild}/members/search", get(find_members))
            .route("/files/{*address}", get(file))
            .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
            .with_state((shared.clone(), address.clone()));
        let server = tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, router).await {
                tracing::error!(%error, "the mock server stopped");
            }
        });
        Ok(Self {
            shared,
            address,
            server,
        })
    }

    pub fn endpoints(&self) -> Endpoints {
        Endpoints {
            rest: Some(self.address.clone()),
            gateway: Some(format!("ws://{}", self.address)),
            files: Some(self.address.clone()),
        }
    }

    /// Adds a server that every new session gets. See [`guild`].
    pub fn add_guild(&self, guild: Value) {
        self.shared.state().guilds.push(guild);
    }

    /// Puts old messages into a channel without an event.
    pub fn add_history(
        &self,
        channel: u64,
        author: &Value,
        texts: impl IntoIterator<Item = String>,
    ) {
        for text in texts {
            let message = self.shared.new_message(channel, author, &text);
            self.shared
                .state()
                .messages
                .entry(channel)
                .or_default()
                .push(message);
        }
    }

    /// Another person writes a message. Returns its identifier.
    pub fn post(&self, channel: u64, author: &Value, text: &str) -> u64 {
        let message = self.shared.new_message(channel, author, text);
        let id = number(&message["id"]);
        self.shared.store_message(channel, message);
        id
    }

    /// The same as [`Self::post`], but `change` can add anything to the message
    /// before it is sent, for example with [`make_reply`].
    pub fn post_with(
        &self,
        channel: u64,
        author: &Value,
        text: &str,
        change: impl FnOnce(&mut Value),
    ) -> u64 {
        let mut message = self.shared.new_message(channel, author, text);
        change(&mut message);
        let id = number(&message["id"]);
        self.shared.store_message(channel, message);
        id
    }

    /// Somebody on all servers, found by name. `nick` can be missing.
    pub fn add_member(&self, person: &Value, nick: Option<&str>) {
        let mut member = member(person);
        member["nick"] = json!(nick);
        self.shared.state().members.push(member);
    }

    /// Opens a thread on the first server. See [`thread`].
    pub fn add_thread(&self, thread: &Value) {
        self.shared.add_thread(thread);
    }

    /// A thread that clients have to ask for.
    pub fn add_archived_thread(&self, mut thread: Value) {
        thread["thread_metadata"]["archived"] = json!(true);
        self.shared.state().archived_threads.push(thread);
    }

    /// Another person reacts. `emoji` is Discord's JSON, see [`emoji`].
    pub fn react(&self, channel: u64, message: u64, user: u64, emoji: &Value, add: bool) {
        self.shared.react(channel, message, user, emoji, add);
    }

    /// Another person starts to write.
    pub fn type_in(&self, channel: u64, person: &Value) {
        self.dispatch(
            "TYPING_START",
            json!({
                "channel_id": channel.to_string(), "guild_id": "1",
                "user_id": person["id"], "timestamp": 1_767_225_600,
                "member": member(person),
            }),
        );
    }

    /// Puts a file on the file server. `address` starts with `https://`.
    pub fn add_file(&self, address: &str, bytes: Vec<u8>) {
        self.shared.state().files.insert(file_name(address), bytes);
    }

    /// Sends any event to all connections.
    pub fn dispatch(&self, name: &str, data: Value) {
        self.shared.dispatch(name, data);
    }

    /// Cuts all connections without a goodbye.
    pub fn drop_connections(&self) {
        self.shared.generation.send_modify(|it| *it += 1);
    }

    /// Closes connections that ask for message texts, as Discord does while
    /// the Message Content Intent is off.
    pub fn deny_message_content(&self) {
        self.shared.state().deny_message_content = true;
    }

    /// While offline the gateway cuts its connections and takes no new ones.
    pub fn set_offline(&self, offline: bool) {
        self.shared.state().offline = offline;
        if offline {
            self.drop_connections();
        }
    }

    /// Makes every reconnect start a new session.
    pub fn refuse_resume(&self) {
        self.shared.state().refuse_resume = true;
    }

    /// Answers the next attempts to send with "Missing Permissions".
    pub fn fail_sending(&self, fail: bool) {
        self.shared.state().fail_sending = fail;
    }

    /// What clients asked for, in order: `identify`, `resume`, `GET ...`.
    pub fn log(&self) -> Vec<String> {
        self.shared.state().log.clone()
    }
}

impl Drop for MockDiscord {
    fn drop(&mut self) {
        self.server.abort();
        self.drop_connections();
    }
}

impl MockState {
    fn find_mut(&mut self, channel: u64, id: u64) -> Option<&mut Value> {
        self.messages
            .get_mut(&channel)?
            .iter_mut()
            .find(|message| number(&message["id"]) == id)
    }

    fn find(&mut self, channel: u64, id: u64) -> Option<Value> {
        self.find_mut(channel, id).cloned()
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, MockState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn dispatch(&self, name: &str, data: Value) {
        self.state().events.push((name.to_owned(), data));
        self.event_count.send_modify(|it| *it += 1);
    }

    fn new_message(&self, channel: u64, author: &Value, text: &str) -> Value {
        // One message a minute, like a calm conversation.
        let id = self
            .next_message
            .fetch_add(60_000 * MILLISECOND, Ordering::Relaxed);
        message(id, channel, author, text)
    }

    fn store_message(&self, channel: u64, message: Value) {
        self.state()
            .messages
            .entry(channel)
            .or_default()
            .push(message.clone());
        self.dispatch("MESSAGE_CREATE", message);
    }
}

impl Shared {
    fn add_thread(&self, thread: &Value) {
        if let Some(guild) = self.state().guilds.first_mut() {
            if !guild["threads"].is_array() {
                guild["threads"] = json!([]);
            }
            if let Some(threads) = guild["threads"].as_array_mut() {
                threads.push(thread.clone());
            }
        }
        self.dispatch("THREAD_CREATE", thread.clone());
    }

    fn react(&self, channel: u64, message: u64, user: u64, emoji: &Value, add: bool) -> bool {
        {
            let mut state = self.state();
            let Some(message) = state.find_mut(channel, message) else {
                return false;
            };
            if !message["reactions"].is_array() {
                message["reactions"] = json!([]);
            }
            let Some(list) = message["reactions"].as_array_mut() else {
                return false;
            };
            if !list.iter().any(|it| it["emoji"] == *emoji) {
                list.push(reaction(emoji, 0, false));
            }
            for it in list.iter_mut().filter(|it| it["emoji"] == *emoji) {
                let count = it["count"].as_u64().unwrap_or_default();
                it["count"] = json!(if add {
                    count + 1
                } else {
                    count.saturating_sub(1)
                });
                if user == BOT_ID {
                    it["me"] = json!(add);
                }
            }
            list.retain(|it| it["count"] != 0);
        }
        self.dispatch(
            if add {
                "MESSAGE_REACTION_ADD"
            } else {
                "MESSAGE_REACTION_REMOVE"
            },
            json!({
                "channel_id": channel.to_string(), "message_id": message.to_string(),
                "user_id": user.to_string(), "guild_id": "1", "emoji": emoji,
                "burst": false, "type": 0,
            }),
        );
        true
    }
}

type AppState = State<(Arc<Shared>, String)>;

fn refuse(status: StatusCode, code: u64, message: &str) -> Response {
    (status, Json(json!({ "code": code, "message": message }))).into_response()
}

fn authorized(headers: &HeaderMap) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .is_some_and(|it| it.as_bytes() == format!("Bot {TOKEN}").as_bytes())
}

async fn current_user(State((shared, _)): AppState, headers: HeaderMap) -> Response {
    shared.state().log.push("GET me".to_owned());
    if !authorized(&headers) {
        return refuse(StatusCode::UNAUTHORIZED, 0, "401: Unauthorized");
    }
    Json(bot()).into_response()
}

async fn list_messages(
    State((shared, _)): AppState,
    Path(channel): Path<u64>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    let parameter = |name: &str| query.get(name).and_then(|it| it.parse::<u64>().ok());
    let mut state = shared.state();
    state.log.push(match parameter("before") {
        Some(before) => format!("GET messages {channel} before {before}"),
        None => format!("GET messages {channel}"),
    });
    if !authorized(&headers) {
        return refuse(StatusCode::UNAUTHORIZED, 0, "401: Unauthorized");
    }
    let before = parameter("before").unwrap_or(u64::MAX);
    let limit = parameter("limit").unwrap_or(50) as usize;
    let page: Vec<Value> = state
        .messages
        .get(&channel)
        .into_iter()
        .flatten()
        .rev()
        .filter(|message| number(&message["id"]) < before)
        .take(limit)
        .cloned()
        .collect();
    Json(page).into_response()
}

async fn create_message(
    State((shared, _)): AppState,
    Path(channel): Path<u64>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let Some((body, files)) = read_message(request).await else {
        return refuse(StatusCode::BAD_REQUEST, 50109, "Invalid form body");
    };
    shared.state().log.push(format!("POST messages {channel}"));
    if !authorized(&headers) {
        return refuse(StatusCode::UNAUTHORIZED, 0, "401: Unauthorized");
    }
    if shared.state().fail_sending {
        return refuse(StatusCode::FORBIDDEN, 50013, "Missing Permissions");
    }
    let text = body["content"].as_str().unwrap_or_default();
    let mut message = shared.new_message(channel, &bot(), text);
    for (index, (name, bytes)) in files.into_iter().enumerate() {
        let id = number(&message["id"]) + index as u64;
        let path = format!("attachments/{channel}/{id}/{name}");
        let mut attached = attachment(id, &path, &name, bytes.len(), png_size(&bytes));
        attached["title"] = body["attachments"][index]["title"].clone();
        if let Some(list) = message["attachments"].as_array_mut() {
            list.push(attached);
        }
        for host in ["cdn.discordapp.com", "media.discordapp.net"] {
            shared
                .state()
                .files
                .insert(format!("{host}/{path}"), bytes.clone());
        }
    }
    let original = number(&body["message_reference"]["message_id"]);
    if original != 0 {
        make_reply(
            &mut message,
            original,
            shared.state().find(channel, original),
        );
    }
    shared.store_message(channel, message.clone());
    Json(message).into_response()
}

async fn add_reaction(
    State((shared, _)): AppState,
    Path((channel, message, emoji)): Path<(u64, u64, String)>,
    headers: HeaderMap,
) -> Response {
    change_reaction(&shared, channel, message, &emoji, &headers, true)
}

async fn remove_reaction(
    State((shared, _)): AppState,
    Path((channel, message, emoji)): Path<(u64, u64, String)>,
    headers: HeaderMap,
) -> Response {
    change_reaction(&shared, channel, message, &emoji, &headers, false)
}

fn change_reaction(
    shared: &Shared,
    channel: u64,
    message: u64,
    name: &str,
    headers: &HeaderMap,
    add: bool,
) -> Response {
    let method = if add { "PUT" } else { "DELETE" };
    shared
        .state()
        .log
        .push(format!("{method} reaction {message} {name}"));
    if !authorized(headers) {
        return refuse(StatusCode::UNAUTHORIZED, 0, "401: Unauthorized");
    }
    if shared.state().fail_sending {
        return refuse(StatusCode::FORBIDDEN, 50013, "Missing Permissions");
    }
    let emoji = match name.split_once(':') {
        Some((name, id)) => emoji(name, id.parse().ok()),
        None => emoji(name, None),
    };
    match shared.react(channel, message, BOT_ID, &emoji, add) {
        true => StatusCode::NO_CONTENT.into_response(),
        false => refuse(StatusCode::NOT_FOUND, 10008, "Unknown Message"),
    }
}

async fn start_typing(State((shared, _)): AppState, Path(channel): Path<u64>) -> Response {
    shared.state().log.push(format!("POST typing {channel}"));
    StatusCode::NO_CONTENT.into_response()
}

/// A post in a forum.
async fn create_post(
    State((shared, _)): AppState,
    Path(channel): Path<u64>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let log = format!("POST post {channel} {}", body["name"]);
    shared.state().log.push(log);
    if !authorized(&headers) {
        return refuse(StatusCode::UNAUTHORIZED, 0, "401: Unauthorized");
    }
    if shared.state().fail_sending {
        return refuse(StatusCode::FORBIDDEN, 50013, "Missing Permissions");
    }
    let text = body["message"]["content"].as_str().unwrap_or_default();
    let mut message = shared.new_message(channel, &bot(), text);
    // Both have the same identifier at Discord.
    let id = number(&message["id"]);
    message["channel_id"] = json!(id.to_string());
    let name = body["name"].as_str().unwrap_or_default();
    let mut thread = thread(id, channel, name);
    shared.add_thread(&thread);
    shared.store_message(id, message.clone());
    thread["message"] = message;
    Json(thread).into_response()
}

async fn create_thread(
    State((shared, _)): AppState,
    Path((channel, message)): Path<(u64, u64)>,
    Json(body): Json<Value>,
) -> Response {
    let log = format!("POST thread {message} {}", body["name"]);
    shared.state().log.push(log);
    if shared.state().fail_sending {
        return refuse(StatusCode::FORBIDDEN, 50013, "Missing Permissions");
    }
    let thread = thread(message, channel, body["name"].as_str().unwrap_or_default());
    shared.add_thread(&thread);
    Json(thread).into_response()
}

fn limit(query: &HashMap<String, String>) -> usize {
    query
        .get("limit")
        .and_then(|it| it.parse().ok())
        .unwrap_or(50)
}

async fn archived_threads(
    State((shared, _)): AppState,
    Path(channel): Path<u64>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let all = shared.state().archived_threads.clone();
    let before = query.get("before").map(String::as_str);
    // The times have one format, so their order is the one of the letters.
    let is_wanted = |thread: &&Value| {
        let time = thread["thread_metadata"]["archive_timestamp"].as_str();
        number(&thread["parent_id"]) == channel && before.is_none_or(|it| time < Some(it))
    };
    let threads: Vec<_> = all.iter().filter(is_wanted).collect();
    let page = &threads[..threads.len().min(limit(&query))];
    Json(json!({
        "threads": page, "members": [], "has_more": page.len() < threads.len(),
    }))
    .into_response()
}

async fn find_members(
    State((shared, _)): AppState,
    Path(guild): Path<u64>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let text = query.get("query").map(|it| it.to_lowercase());
    let text = text.unwrap_or_default();
    let mut state = shared.state();
    state.log.push(format!("GET members {guild} {text}"));
    let is_found = |member: &&Value| {
        [&member["nick"], &member["user"]["username"]]
            .iter()
            .filter_map(|name| name.as_str())
            .any(|name| name.to_lowercase().starts_with(&text))
    };
    let found: Vec<_> = state
        .members
        .iter()
        .filter(is_found)
        .take(limit(&query))
        .collect();
    Json(found).into_response()
}

/// The message itself and the files with their names.
async fn read_message(request: Request) -> Option<(Value, Vec<(String, Vec<u8>)>)> {
    let kind = request.headers().get(header::CONTENT_TYPE)?.to_str().ok()?;
    if !kind.starts_with("multipart/") {
        let Json(body) = Json::from_request(request, &()).await.ok()?;
        return Some((body, Vec::new()));
    }
    let mut form = Multipart::from_request(request, &()).await.ok()?;
    let (mut body, mut files) = (Value::Null, Vec::new());
    while let Some(field) = form.next_field().await.ok()? {
        match field.file_name().map(str::to_owned) {
            Some(name) => files.push((name, field.bytes().await.ok()?.to_vec())),
            None => body = serde_json::from_slice(&field.bytes().await.ok()?).ok()?,
        }
    }
    Some((body, files))
}

fn file_name(address: &str) -> String {
    let address = address.trim_start_matches("https://");
    address.split('?').next().unwrap_or(address).to_owned()
}

async fn file(
    State((shared, _)): AppState,
    Path(address): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let mut state = shared.state();
    let query = query.unwrap_or_default();
    state.log.push(format!("GET file {address}?{query}"));
    // The token must never get here.
    if headers.contains_key(header::AUTHORIZATION) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    match state.files.get(&address) {
        Some(bytes) => bytes.clone().into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn edit_message(
    State((shared, _)): AppState,
    Path((channel, id)): Path<(u64, u64)>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let changed = {
        let mut state = shared.state();
        state.log.push(format!("PATCH message {id}"));
        if !authorized(&headers) {
            return refuse(StatusCode::UNAUTHORIZED, 0, "401: Unauthorized");
        }
        let fail = state.fail_sending;
        let Some(message) = state.find_mut(channel, id) else {
            return refuse(StatusCode::NOT_FOUND, 10008, "Unknown Message");
        };
        if fail || message["author"]["id"] != bot()["id"] {
            return refuse(
                StatusCode::FORBIDDEN,
                50005,
                "Cannot edit a message authored by another user",
            );
        }
        message["content"] = body["content"].clone();
        message["edited_timestamp"] = message["timestamp"].clone();
        message.clone()
    };
    shared.dispatch("MESSAGE_UPDATE", changed.clone());
    Json(changed).into_response()
}

async fn delete_message(
    State((shared, _)): AppState,
    Path((channel, id)): Path<(u64, u64)>,
    headers: HeaderMap,
) -> Response {
    {
        let mut state = shared.state();
        state.log.push(format!("DELETE message {id}"));
        if !authorized(&headers) {
            return refuse(StatusCode::UNAUTHORIZED, 0, "401: Unauthorized");
        }
        if state.fail_sending {
            return refuse(StatusCode::FORBIDDEN, 50013, "Missing Permissions");
        }
        if state.find(channel, id).is_none() {
            return refuse(StatusCode::NOT_FOUND, 10008, "Unknown Message");
        }
        if let Some(messages) = state.messages.get_mut(&channel) {
            messages.retain(|message| number(&message["id"]) != id);
        }
    }
    shared.dispatch(
        "MESSAGE_DELETE",
        json!({ "id": id.to_string(), "channel_id": channel.to_string() }),
    );
    StatusCode::NO_CONTENT.into_response()
}

async fn gateway(
    State((shared, address)): AppState,
    Query(query): Query<HashMap<String, String>>,
    upgrade: WebSocketUpgrade,
) -> Response {
    if shared.state().offline {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let compressed = query.get("compress").is_some_and(|it| it == "zstd-stream");
    upgrade.on_upgrade(move |socket| async move {
        // An error means that the client is gone.
        let _ = serve_gateway(socket, shared, address, compressed).await;
    })
}

/// One compression context for the whole connection, flushed after every
/// message, as Discord does it.
struct Writer {
    socket: WebSocket,
    encoder: Option<zstd::stream::write::Encoder<'static, Vec<u8>>>,
}

impl Writer {
    async fn send(&mut self, value: Value) -> io::Result<()> {
        let text = value.to_string();
        let frame = match &mut self.encoder {
            Some(encoder) => {
                encoder.write_all(text.as_bytes())?;
                encoder.flush()?;
                Frame::Binary(std::mem::take(encoder.get_mut()).into())
            }
            None => Frame::Text(text.into()),
        };
        self.socket.send(frame).await.map_err(io::Error::other)
    }

    async fn close(&mut self, code: u16) -> io::Result<()> {
        let frame = CloseFrame {
            code,
            reason: "".into(),
        };
        self.socket
            .send(Frame::Close(Some(frame)))
            .await
            .map_err(io::Error::other)
    }
}

async fn serve_gateway(
    socket: WebSocket,
    shared: Arc<Shared>,
    address: String,
    compressed: bool,
) -> io::Result<()> {
    let mut generation = shared.generation.subscribe();
    let mut events = shared.event_count.subscribe();
    let encoder = match compressed {
        true => Some(zstd::stream::write::Encoder::new(Vec::new(), 3)?),
        false => None,
    };
    let mut writer = Writer { socket, encoder };
    writer
        .send(json!({ "op": 10, "d": { "heartbeat_interval": 41_250 }, "s": null, "t": null }))
        .await?;

    // Number of events this connection has got, once it has a session.
    let mut position: Option<usize> = None;
    loop {
        if let Some(sent) = position {
            let waiting: Vec<_> = shared.state().events[sent..].to_vec();
            for (index, (name, data)) in waiting.into_iter().enumerate() {
                writer
                    .send(json!({ "op": 0, "t": name, "s": sent + index + 1, "d": data }))
                    .await?;
                position = Some(sent + index + 1);
            }
        }
        let frame = tokio::select! {
            // A cut comes first: events after it belong to the next connection.
            biased;
            _ = generation.changed() => return Ok(()),
            _ = events.changed() => continue,
            frame = writer.socket.recv() => frame,
        };
        let Some(Ok(frame)) = frame else {
            return Ok(());
        };
        let Ok(text) = frame.to_text() else { continue };
        let Ok(command) = serde_json::from_str::<Value>(text) else {
            continue;
        };
        let data = &command["d"];
        match command["op"].as_u64() {
            Some(1) => {
                writer
                    .send(json!({ "op": 11, "d": null, "s": null, "t": null }))
                    .await?;
            }
            Some(2) => {
                let intents = data["intents"].as_u64().unwrap_or_default();
                let deny = {
                    let mut state = shared.state();
                    state.log.push("identify".to_owned());
                    state.deny_message_content && intents & MESSAGE_CONTENT_INTENT != 0
                };
                if data["token"] != format!("Bot {TOKEN}") {
                    return writer.close(4004).await;
                }
                if deny {
                    return writer.close(4014).await;
                }
                position = Some(start_session(&shared, &address));
            }
            Some(6) => {
                let refused = {
                    let mut state = shared.state();
                    state.log.push("resume".to_owned());
                    state.refuse_resume
                };
                if refused {
                    writer
                        .send(json!({ "op": 9, "d": false, "s": null, "t": null }))
                        .await?;
                } else {
                    position = data["seq"].as_u64().map(|it| it as usize);
                    let sequence = shared.state().events.len();
                    writer
                        .send(json!({ "op": 0, "t": "RESUMED", "s": sequence, "d": {} }))
                        .await?;
                }
            }
            _ => {}
        }
    }
}

/// Queues the first events of a session and returns where it starts.
fn start_session(shared: &Shared, address: &str) -> usize {
    let mut state = shared.state();
    let start = state.events.len();
    let guilds = state.guilds.clone();
    let ready = json!({
        "v": 10,
        "user": bot(),
        "guilds": guilds
            .iter()
            .map(|guild| json!({ "id": guild["id"], "unavailable": true }))
            .collect::<Vec<_>>(),
        "session_id": "mock-session",
        "resume_gateway_url": format!("ws://{address}"),
        "shard": [0, 1],
        "application": { "id": BOT_ID.to_string(), "flags": 0 },
    });
    state.events.push(("READY".to_owned(), ready));
    for guild in guilds {
        state.events.push(("GUILD_CREATE".to_owned(), guild));
    }
    start
}

fn number(value: &Value) -> u64 {
    value
        .as_str()
        .and_then(|it| it.parse().ok())
        .unwrap_or_default()
}

/// The account behind [`TOKEN`].
pub fn bot() -> Value {
    let mut bot = person(BOT_ID, "phoenix-bot", "Phoenix Bot");
    bot["bot"] = json!(true);
    bot["mfa_enabled"] = json!(false);
    bot["verified"] = json!(true);
    bot
}

pub fn person(id: u64, name: &str, display_name: &str) -> Value {
    json!({
        "id": id.to_string(),
        "username": name,
        "global_name": display_name,
        "discriminator": "0",
        "avatar": null,
    })
}

pub fn message(id: u64, channel: u64, author: &Value, text: &str) -> Value {
    let milliseconds = (id >> 22) + 1_420_070_400_000;
    json!({
        "id": id.to_string(),
        "channel_id": channel.to_string(),
        "author": author,
        "content": text,
        "timestamp": timestamp(milliseconds),
        "edited_timestamp": null,
        "tts": false,
        "mention_everyone": false,
        "mentions": [],
        "mention_roles": [],
        "attachments": [],
        "embeds": [],
        "pinned": false,
        "type": 0,
    })
}

/// An emoji of a font, or of a server if it has an identifier.
pub fn emoji(name: &str, id: Option<u64>) -> Value {
    match id {
        Some(id) => json!({ "id": id.to_string(), "name": name }),
        None => json!({ "id": null, "name": name }),
    }
}

pub fn reaction(emoji: &Value, count: u64, me: bool) -> Value {
    json!({
        "emoji": emoji, "count": count, "me": me, "me_burst": false,
        "burst_colors": [], "count_details": { "burst": 0, "normal": count },
    })
}

/// An attachment for [`MockDiscord::post_with`]. `path` is the one on both
/// file servers. With a size it is a picture.
pub fn attachment(
    id: u64,
    path: &str,
    name: &str,
    bytes: usize,
    size: Option<(u32, u32)>,
) -> Value {
    json!({
        "id": id.to_string(),
        "filename": name,
        "size": bytes,
        "url": format!("https://cdn.discordapp.com/{path}?ex=1&is=2&hm=3&"),
        "proxy_url": format!("https://media.discordapp.net/{path}?ex=1&is=2&hm=3&"),
        "content_type": if size.is_some() { "image/png" } else { "application/octet-stream" },
        "width": size.map(|size| size.0),
        "height": size.map(|size| size.1),
    })
}

/// Width and height from the start of a PNG file.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let rest = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let number = |start: usize| {
        let bytes = rest.get(start..start + 4)?;
        Some(u32::from_be_bytes(bytes.try_into().ok()?))
    };
    Some((number(8)?, number(12)?))
}

/// Turns a message into an answer. Without `original` it was deleted.
pub fn make_reply(message: &mut Value, id: u64, original: Option<Value>) {
    message["type"] = json!(19);
    message["message_reference"] =
        json!({ "message_id": id.to_string(), "channel_id": message["channel_id"] });
    message["referenced_message"] = original.unwrap_or_default();
}

/// ISO 8601 in UTC. The date part is the well-known conversion from days to
/// a civil date.
fn timestamp(milliseconds: u64) -> String {
    let seconds = milliseconds / 1000;
    let days = seconds / 86_400 + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}000+00:00",
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60,
        milliseconds % 1000,
    )
}

/// `kind` is Discord's number: 0 text, 2 voice, 4 category, 5 announcement,
/// 15 forum.
pub fn channel(id: u64, kind: u8, name: &str, position: i32, parent: Option<u64>) -> Value {
    json!({
        "id": id.to_string(),
        "type": kind,
        "name": name,
        "position": position,
        "parent_id": parent.map(|id| id.to_string()),
        "permission_overwrites": [],
    })
}

/// A public thread for [`MockDiscord::add_thread`]. Its identifier says when it
/// was archived, too.
pub fn thread(id: u64, parent: u64, name: &str) -> Value {
    let mut thread = channel(id, 11, name, 0, Some(parent));
    thread["guild_id"] = json!("1");
    thread["message_count"] = json!(0);
    thread["thread_metadata"] = json!({
        "archived": false, "locked": false, "auto_archive_duration": 1440,
        "archive_timestamp": timestamp((id >> 22) + 1_420_070_400_000),
    });
    thread
}

fn member(person: &Value) -> Value {
    json!({
        "user": person, "roles": [], "joined_at": null,
        "deaf": false, "mute": false, "flags": 0,
    })
}

/// A server where everyone may read and write and the bot has no extra roles.
pub fn guild(id: u64, name: &str, channels: Vec<Value>) -> Value {
    // View channels, send messages, read history, create and answer threads.
    let permissions = (1_u64 << 10) | (1 << 11) | (1 << 16) | (1 << 35) | (1 << 38);
    json!({
        "id": id.to_string(),
        "name": name,
        "icon": null,
        "splash": null,
        "discovery_splash": null,
        "owner_id": "2000",
        "afk_channel_id": null,
        "afk_timeout": 300,
        "verification_level": 0,
        "default_message_notifications": 0,
        "explicit_content_filter": 0,
        "roles": [{
            "id": id.to_string(),
            "name": "@everyone",
            "color": 0,
            "colors": { "primary_color": 0, "secondary_color": null, "tertiary_color": null },
            "hoist": false,
            "position": 0,
            "permissions": permissions.to_string(),
            "managed": false,
            "mentionable": false,
            "flags": 0,
        }],
        "emojis": [],
        "features": [],
        "mfa_level": 0,
        "application_id": null,
        "system_channel_id": null,
        "system_channel_flags": 0,
        "rules_channel_id": null,
        "vanity_url_code": null,
        "description": null,
        "banner": null,
        "premium_tier": 0,
        "premium_progress_bar_enabled": false,
        "preferred_locale": "en-US",
        "public_updates_channel_id": null,
        "nsfw_level": 0,
        "joined_at": "2026-01-01T00:00:00.000000+00:00",
        "large": false,
        "unavailable": false,
        "member_count": 3,
        "members": [{
            "user": bot(),
            "roles": [],
            "joined_at": "2026-01-01T00:00:00.000000+00:00",
            "deaf": false,
            "mute": false,
            "flags": 0,
        }],
        "channels": channels,
        "threads": [],
        "presences": [],
        "voice_states": [],
        "stage_instances": [],
        "guild_scheduled_events": [],
        "stickers": [],
    })
}
