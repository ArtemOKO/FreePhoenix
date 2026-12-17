//! Everything behind the interface: the connection, the cache and the keyring.
//!
//! GPUI and tokio have their own executors, so they do not share futures. The
//! core has a thread with a tokio runtime and talks to the interface through
//! the two channels of a [`Bridge`].

use std::{
    collections::HashSet,
    fs, io,
    path::PathBuf,
    sync::{Arc, mpsc as std_mpsc},
    thread,
    time::Duration,
};

use async_channel::{Receiver, Sender};
use freephoenix_api::{
    ApiError, Files, NewFile, NewMessage, Rest, Session, ThreadPage, Update as ApiUpdate,
};
use freephoenix_auth::{SecretToken, SignIn, TokenStore, TokenStoreError};
use freephoenix_model::{
    Channel, ChannelId, Connection, Event, GuildId, Member, Message, MessageId, Upload,
    UploadSource,
};
use freephoenix_store::{Cache, CacheError, PendingId};
use freephoenix_ui::{Bridge, Command, Page, PictureError, Update};
use tokio::sync::mpsc;

use crate::pictures::Pictures;

/// Messages requested at once.
const PAGE_SIZE: u16 = 50;

/// The interface normally takes updates at once. When it is busy the core
/// waits, instead of filling the memory.
const UPDATE_BUFFER: usize = 1024;

const FIRST_RETRY_DELAY: Duration = Duration::from_secs(2);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(60);

/// A request that runs when the program ends may be cut off after this time.
const STOP_TIMEOUT: Duration = Duration::from_secs(2);

pub struct Options<S> {
    pub sign_in: S,
    pub tokens: Arc<dyn TokenStore>,
    pub cache_directory: PathBuf,
    pub files: Files,
}

/// The running core. It stops when the interface drops its [`Bridge`].
pub struct Core {
    /// Nothing is ever sent: the channel closes when all threads are done.
    stopped: std_mpsc::Receiver<()>,
}

type KeyringJob = Box<dyn FnOnce() + Send>;

impl Core {
    /// Starts the core and looks for a saved token.
    pub fn start<S: SignIn + 'static>(options: Options<S>) -> io::Result<(Self, Bridge)> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("network")
            .enable_all()
            .build()?;
        let (command_sender, commands) = async_channel::unbounded();
        let (updates, update_receiver) = async_channel::bounded(UPDATE_BUFFER);
        let (running, stopped) = std_mpsc::channel::<()>();

        // Keyring calls can wait for the user, and their order matters: a token
        // must not be saved after it was deleted.
        let (keyring, jobs) = std_mpsc::channel::<KeyringJob>();
        let keyring_running = running.clone();
        thread::Builder::new()
            .name("keyring".to_owned())
            .spawn(move || {
                jobs.iter().for_each(|job| job());
                drop(keyring_running);
            })?;

        thread::Builder::new()
            .name("core".to_owned())
            .spawn(move || {
                let (done_sender, done) = mpsc::unbounded_channel();
                let worker = Worker {
                    sign_in: Arc::new(options.sign_in),
                    tokens: options.tokens,
                    keyring,
                    cache: open_cache(&options.cache_directory),
                    pictures: Pictures::new(
                        options.files,
                        &options.cache_directory,
                        updates.clone(),
                    ),
                    updates,
                    done: done_sender,
                    epoch: 0,
                    token: None,
                    session: None,
                    ready: false,
                    live: HashSet::new(),
                    retry_delay: FIRST_RETRY_DELAY,
                };
                runtime.block_on(worker.run(commands, done));
                drop(running);
            })?;
        let bridge = Bridge {
            commands: command_sender,
            updates: update_receiver,
        };
        Ok((Self { stopped }, bridge))
    }

    /// Waits until the cache is closed, but not for long.
    pub fn wait_until_stopped(self) {
        if let Err(std_mpsc::RecvTimeoutError::Timeout) = self.stopped.recv_timeout(STOP_TIMEOUT) {
            tracing::warn!("the core did not stop in time");
        }
    }
}

fn open_cache(directory: &std::path::Path) -> Option<Cache> {
    match Cache::open(directory) {
        Ok(cache) => Some(cache),
        Err(error) => {
            tracing::warn!(%error, "working without a cache");
            None
        }
    }
}

/// Results of work that runs next to the main loop.
enum Done {
    TokenLoaded(Result<Option<SecretToken>, TokenStoreError>),
    Connected {
        result: Result<Session, ApiError>,
        /// Set when the user typed the token just now.
        typed: Option<Typed>,
    },
    TimeToConnect,
    Newest(ChannelId, Result<Vec<Message>, ApiError>),
    Older(ChannelId, Result<Vec<Message>, ApiError>),
    Sent(ChannelId, PendingId, Result<Message, String>),
    Edited(MessageId, Result<Message, ApiError>),
    Deleted(ChannelId, MessageId, Result<(), ApiError>),
    Reacted(Result<(), ApiError>),
    Threads(ChannelId, Result<ThreadPage, ApiError>),
    ThreadCreated(ChannelId, Result<Channel, ApiError>),
    Members(GuildId, String, Result<Vec<Member>, ApiError>),
    Notice(String),
}

struct Typed {
    remember: bool,
}

struct Worker<S> {
    sign_in: Arc<S>,
    tokens: Arc<dyn TokenStore>,
    keyring: std_mpsc::Sender<KeyringJob>,
    cache: Option<Cache>,
    pictures: Pictures,
    updates: Sender<Update>,
    done: mpsc::UnboundedSender<(u64, Done)>,
    /// Grows when the account changes: older results belong to nobody.
    epoch: u64,
    token: Option<SecretToken>,
    session: Option<Session>,
    /// The gateway sent the first event of the session.
    ready: bool,
    /// Channels whose newest messages are in the cache and stay up to date.
    live: HashSet<ChannelId>,
    retry_delay: Duration,
}

/// The interface is gone, so there is nothing left to do.
struct Stopped;

impl<S: SignIn + 'static> Worker<S> {
    async fn run(
        mut self,
        commands: Receiver<Command>,
        mut done: mpsc::UnboundedReceiver<(u64, Done)>,
    ) {
        self.load_token();
        loop {
            let result = tokio::select! {
                command = commands.recv() => match command {
                    Ok(command) => self.on_command(command).await,
                    Err(_) => return,
                },
                Some((epoch, done)) = done.recv() => {
                    if epoch == self.epoch {
                        self.on_done(done).await
                    } else {
                        Ok(())
                    }
                }
                update = next_update(&mut self.session) => self.on_api_update(update).await,
            };
            if result.is_err() {
                return;
            }
        }
    }

    async fn send(&self, update: Update) -> Result<(), Stopped> {
        self.updates.send(update).await.map_err(|_| Stopped)
    }

    fn spawn(&self, work: impl Future<Output = Done> + Send + 'static) {
        let (epoch, sender) = (self.epoch, self.done.clone());
        tokio::spawn(async move {
            // Fails only when the program ends.
            let _ = sender.send((epoch, work.await));
        });
    }

    /// Runs on the keyring thread, after the earlier jobs.
    fn with_tokens(&self, work: impl FnOnce(&dyn TokenStore) -> Option<Done> + Send + 'static) {
        let (epoch, sender) = (self.epoch, self.done.clone());
        let tokens = self.tokens.clone();
        let job = Box::new(move || {
            if let Some(done) = work(&*tokens) {
                let _ = sender.send((epoch, done));
            }
        });
        if self.keyring.send(job).is_err() {
            tracing::error!("the keyring thread is gone");
        }
    }

    fn with_cache<T>(
        &mut self,
        work: impl FnOnce(&mut Cache) -> Result<T, CacheError>,
    ) -> Option<T> {
        let result = work(self.cache.as_mut()?);
        result
            .inspect_err(|error| tracing::warn!(%error, "the cache failed"))
            .ok()
    }

    fn load_token(&self) {
        self.with_tokens(|tokens| Some(Done::TokenLoaded(tokens.load())));
    }

    fn delete_token(&self) {
        self.with_tokens(|tokens| {
            let error = tokens.delete().err()?;
            tracing::warn!(%error, "cannot delete the saved token");
            None
        });
    }

    fn connect(&self, token: SecretToken, typed: Option<Typed>) {
        let sign_in = self.sign_in.clone();
        self.spawn(async move {
            Done::Connected {
                result: sign_in.connect(&token).await,
                typed,
            }
        });
    }

    fn connect_later(&mut self) {
        let delay = self.retry_delay;
        self.retry_delay = (delay * 2).min(MAX_RETRY_DELAY);
        self.spawn(async move {
            tokio::time::sleep(delay).await;
            Done::TimeToConnect
        });
    }

    fn drop_session(&mut self) {
        self.session = None;
        self.ready = false;
        self.live.clear();
    }

    async fn sign_out(&mut self, reason: Option<String>) -> Result<(), Stopped> {
        self.epoch += 1;
        self.token = None;
        self.drop_session();
        self.send(Update::SignedOut { reason }).await
    }

    async fn on_command(&mut self, command: Command) -> Result<(), Stopped> {
        match command {
            Command::SignIn { token, remember } => {
                self.epoch += 1;
                self.drop_session();
                self.retry_delay = FIRST_RETRY_DELAY;
                self.token = Some(token.clone());
                self.connect(token, Some(Typed { remember }));
                Ok(())
            }
            Command::SignOut => {
                self.delete_token();
                self.with_cache(Cache::clear);
                self.pictures.clear();
                self.sign_out(None).await
            }
            Command::LoadNewest(channel) => self.load_newest(channel).await,
            Command::LoadOlder { channel, before } => {
                let Some(rest) = self.rest() else {
                    return self.older_loaded(channel, Err(ApiError::Network)).await;
                };
                self.spawn(async move {
                    Done::Older(
                        channel,
                        rest.messages(channel, Some(before), PAGE_SIZE).await,
                    )
                });
                Ok(())
            }
            Command::Send {
                channel,
                pending,
                content,
                reply_to,
                files,
            } => {
                let Some(rest) = self.rest() else {
                    let error = ApiError::Network.to_string();
                    return self.sent(channel, pending, Err(error)).await;
                };
                self.spawn(async move {
                    let result = match read_files(files).await {
                        Ok(files) => {
                            let message = NewMessage {
                                content,
                                reply_to,
                                files,
                            };
                            let result = rest.send_message(channel, message).await;
                            result.map_err(|error| error.to_string())
                        }
                        Err(error) => Err(error),
                    };
                    Done::Sent(channel, pending, result)
                });
                Ok(())
            }
            Command::Edit {
                channel,
                message,
                content,
            } => {
                let Some(rest) = self.rest() else {
                    return self.edited(message, Err(ApiError::Network)).await;
                };
                self.spawn(async move {
                    let result = rest.edit_message(channel, message, content).await;
                    Done::Edited(message, result)
                });
                Ok(())
            }
            Command::Delete { channel, message } => {
                let Some(rest) = self.rest() else {
                    return self.deleted(channel, message, Err(ApiError::Network)).await;
                };
                self.spawn(async move {
                    let result = rest.delete_message(channel, message).await;
                    Done::Deleted(channel, message, result)
                });
                Ok(())
            }
            Command::React {
                channel,
                message,
                emoji,
                add,
            } => {
                let Some(rest) = self.rest() else {
                    return self.reacted(Err(ApiError::Network)).await;
                };
                self.spawn(
                    async move { Done::Reacted(rest.react(channel, message, emoji, add).await) },
                );
                Ok(())
            }
            Command::Typing(channel) => {
                if let Some(rest) = self.rest() {
                    tokio::spawn(async move {
                        if let Err(error) = rest.start_typing(channel).await {
                            tracing::debug!(%error, "cannot say that the user is writing");
                        }
                    });
                }
                Ok(())
            }
            Command::LoadThreads { channel, before_ms } => {
                let Some(rest) = self.rest() else {
                    return self.threads_loaded(channel, Err(ApiError::Network)).await;
                };
                self.spawn(async move {
                    Done::Threads(channel, rest.archived_threads(channel, before_ms).await)
                });
                Ok(())
            }
            Command::CreateThread {
                channel,
                name,
                start,
            } => {
                let Some(rest) = self.rest() else {
                    return self.thread_created(channel, Err(ApiError::Network)).await;
                };
                self.spawn(async move {
                    let result = rest.create_thread(channel, name, start).await;
                    Done::ThreadCreated(channel, result)
                });
                Ok(())
            }
            Command::FindMembers { guild, name } => {
                if let Some(rest) = self.rest() {
                    self.spawn(async move {
                        let result = rest.find_members(guild, name.clone()).await;
                        Done::Members(guild, name, result)
                    });
                }
                Ok(())
            }
            Command::LoadPicture(id) => match self.pictures.load(id) {
                Some(id) => {
                    let result = Err(PictureError::Dropped);
                    self.send(Update::Picture { id, result }).await
                }
                None => Ok(()),
            },
        }
    }

    fn rest(&self) -> Option<Arc<dyn Rest>> {
        self.session.as_ref().map(|session| session.rest.clone())
    }

    async fn load_newest(&mut self, channel: ChannelId) -> Result<(), Stopped> {
        if !self.live.contains(&channel)
            && let Some(messages) = self.with_cache(|cache| cache.messages(channel))
            && !messages.is_empty()
        {
            self.send(Update::Cached { channel, messages }).await?;
        }
        // Before the session starts there is no need for an error: the
        // interface asks again when it does.
        if self.ready
            && let Some(rest) = self.rest()
        {
            self.spawn(async move {
                Done::Newest(channel, rest.messages(channel, None, PAGE_SIZE).await)
            });
        }
        Ok(())
    }

    async fn on_done(&mut self, done: Done) -> Result<(), Stopped> {
        match done {
            Done::TokenLoaded(Ok(Some(token))) => {
                if let Some(snapshot) = self.with_cache(|cache| cache.load()).flatten() {
                    self.send(Update::Restored {
                        me: snapshot.me,
                        guilds: snapshot.guilds,
                    })
                    .await?;
                }
                self.token = Some(token.clone());
                self.connect(token, None);
                Ok(())
            }
            Done::TokenLoaded(Ok(None)) => self.sign_out(None).await,
            Done::TokenLoaded(Err(error)) => {
                tracing::warn!(%error, "cannot read the saved token");
                self.sign_out(Some(format!("Cannot read the saved token: {error}.")))
                    .await
            }
            Done::Connected { result, typed } => match result {
                Ok(session) => self.connected(session, typed).await,
                // The user is waiting at the form and can try again there.
                Err(error) if typed.is_some() => {
                    tracing::info!(%error, "signing in failed");
                    self.sign_out(Some(sentence(&error))).await
                }
                Err(error) => self.connection_lost(error).await,
            },
            Done::TimeToConnect => {
                if let Some(token) = self.token.clone() {
                    self.connect(token, None);
                }
                Ok(())
            }
            Done::Newest(channel, result) => {
                if let Ok(messages) = &result {
                    let stored = self.with_cache(|cache| cache.replace_messages(channel, messages));
                    if stored.is_some() {
                        self.live.insert(channel);
                    }
                }
                let result = result.map(page).map_err(|error| error.to_string());
                self.send(Update::Newest { channel, result }).await
            }
            Done::Older(channel, result) => self.older_loaded(channel, result).await,
            Done::Sent(channel, pending, result) => self.sent(channel, pending, result).await,
            Done::Edited(message, result) => self.edited(message, result).await,
            Done::Deleted(channel, message, result) => self.deleted(channel, message, result).await,
            Done::Reacted(result) => self.reacted(result).await,
            Done::Threads(channel, result) => self.threads_loaded(channel, result).await,
            Done::ThreadCreated(channel, result) => self.thread_created(channel, result).await,
            Done::Members(guild, name, result) => {
                // The people who write in the channel are offered anyway.
                let members = result.unwrap_or_else(|error| {
                    tracing::debug!(%error, "cannot search for members");
                    Vec::new()
                });
                self.send(Update::Members {
                    guild,
                    name,
                    members,
                })
                .await
            }
            Done::Notice(text) => self.send(Update::Notice(text)).await,
        }
    }

    async fn connected(&mut self, session: Session, typed: Option<Typed>) -> Result<(), Stopped> {
        tracing::info!("signed in");
        let me = session.me.clone();
        if self.with_cache(|cache| cache.set_account(&me)) == Some(true) {
            self.pictures.clear();
        }
        self.drop_session();
        self.session = Some(session);
        match typed {
            Some(Typed { remember: true }) => self.save_token(),
            // An older token would come back at the next start.
            Some(Typed { remember: false }) => self.delete_token(),
            None => {}
        }
        self.send(Update::SignedIn(me)).await
    }

    fn save_token(&self) {
        let token = self.token.clone();
        self.with_tokens(move |tokens| {
            let error = tokens.save(&token?).err()?;
            tracing::warn!(%error, "cannot save the token");
            Some(Done::Notice(format!(
                "The token was not saved, so you will have to sign in again next time: {error}."
            )))
        });
    }

    async fn older_loaded(
        &self,
        channel: ChannelId,
        result: Result<Vec<Message>, ApiError>,
    ) -> Result<(), Stopped> {
        let result = result.map(page).map_err(|error| error.to_string());
        self.send(Update::Older { channel, result }).await
    }

    async fn sent(
        &self,
        channel: ChannelId,
        pending: PendingId,
        result: Result<Message, String>,
    ) -> Result<(), Stopped> {
        let result = result.map(Box::new);
        self.send(Update::Sent {
            channel,
            pending,
            result,
        })
        .await
    }

    async fn edited(
        &mut self,
        message: MessageId,
        result: Result<Message, ApiError>,
    ) -> Result<(), Stopped> {
        let result = match result {
            Ok(message) => {
                self.on_event(Event::MessageChanged(Box::new(message)))
                    .await?;
                Ok(())
            }
            Err(error) => Err(error.to_string()),
        };
        self.send(Update::Edited { message, result }).await
    }

    async fn deleted(
        &mut self,
        channel: ChannelId,
        message: MessageId,
        result: Result<(), ApiError>,
    ) -> Result<(), Stopped> {
        match result {
            // The gateway says the same, but it can be late or disconnected.
            Ok(()) => {
                self.on_event(Event::MessagesRemoved {
                    channel,
                    messages: vec![message],
                })
                .await
            }
            Err(error) => {
                self.send(Update::Notice(format!(
                    "The message was not deleted: {error}."
                )))
                .await
            }
        }
    }

    async fn reacted(&self, result: Result<(), ApiError>) -> Result<(), Stopped> {
        match result {
            Ok(()) => Ok(()),
            Err(error) => {
                let text = format!("The reaction was not changed: {error}.");
                self.send(Update::Notice(text)).await
            }
        }
    }

    async fn threads_loaded(
        &self,
        channel: ChannelId,
        result: Result<ThreadPage, ApiError>,
    ) -> Result<(), Stopped> {
        let result = result
            .map(|page| freephoenix_ui::ThreadPage {
                threads: page.threads,
                has_more: page.has_more,
            })
            .map_err(|error| error.to_string());
        self.send(Update::Threads { channel, result }).await
    }

    async fn thread_created(
        &mut self,
        channel: ChannelId,
        result: Result<Channel, ApiError>,
    ) -> Result<(), Stopped> {
        let result = match result {
            Ok(thread) => {
                let id = thread.id;
                self.on_event(Event::ChannelChanged(thread)).await?;
                Ok(id)
            }
            Err(error) => Err(error.to_string()),
        };
        self.send(Update::ThreadCreated { channel, result }).await
    }

    async fn on_event(&mut self, event: Event) -> Result<(), Stopped> {
        let live = std::mem::take(&mut self.live);
        self.with_cache(|cache| cache.apply(&event, |channel| live.contains(&channel)));
        self.live = live;
        self.send(Update::Event(event)).await
    }

    async fn on_api_update(&mut self, update: Option<ApiUpdate>) -> Result<(), Stopped> {
        match update {
            Some(ApiUpdate::Event(event)) => {
                if matches!(event, Event::SessionStarted { .. }) {
                    self.ready = true;
                    self.retry_delay = FIRST_RETRY_DELAY;
                    self.live.clear();
                }
                self.on_event(event).await
            }
            Some(ApiUpdate::MessageContentDenied) => {
                self.send(Update::Notice(
                    "Discord hides message texts from this bot. Turn on the Message Content \
                     Intent on the Bot page of the Developer Portal and start FreePhoenix again."
                        .to_owned(),
                ))
                .await
            }
            Some(ApiUpdate::Closed(error)) => self.connection_lost(error).await,
            None => self.connection_lost(ApiError::Network).await,
        }
    }

    /// Tries again later, unless that cannot help.
    async fn connection_lost(&mut self, error: ApiError) -> Result<(), Stopped> {
        tracing::warn!(%error, "not connected");
        self.drop_session();
        match error {
            ApiError::Unauthorized => {
                self.delete_token();
                self.sign_out(Some(sentence(&error))).await
            }
            ApiError::TooManyServers => self.sign_out(Some(sentence(&error))).await,
            _ => {
                self.connect_later();
                self.send(Update::Event(Event::Connection(Connection::Reconnecting)))
                    .await
            }
        }
    }
}

/// Errors are texts for the user.
async fn read_files(files: Vec<Upload>) -> Result<Vec<NewFile>, String> {
    let read = |file: Upload| {
        let bytes = match file.source {
            UploadSource::File(path) => {
                fs::read(path).map_err(|error| format!("cannot read {}: {error}", file.name))?
            }
            UploadSource::Bytes(bytes) => bytes.to_vec(),
        };
        Ok(NewFile {
            name: file.name,
            bytes,
        })
    };
    tokio::task::spawn_blocking(move || files.into_iter().map(read).collect())
        .await
        .unwrap_or_else(|_| Err("the files cannot be read".to_owned()))
}

/// Waits forever without a session, so that the main loop waits for the rest.
async fn next_update(session: &mut Option<Session>) -> Option<ApiUpdate> {
    match session {
        Some(session) => session.updates.recv().await,
        None => std::future::pending().await,
    }
}

fn page(messages: Vec<Message>) -> Page {
    Page {
        has_older: messages.len() == usize::from(PAGE_SIZE),
        messages,
    }
}

fn sentence(error: &ApiError) -> String {
    let text = error.to_string();
    let mut symbols = text.chars();
    match symbols.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), symbols.as_str()),
        None => text,
    }
}
