use std::{fs, io, path::Path};

use freephoenix_model::{Channel, ChannelId, Event, Guild, GuildId, Message, MessageId, User};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{Change, State};

/// Grows when the tables or the stored types change. Older files are deleted:
/// Discord still has everything in them.
const VERSION: i64 = 5;

const FILE: &str = "cache.sqlite3";

/// Messages kept per channel.
const MESSAGES_PER_CHANNEL: i64 = 100;

const TABLES: &str = "
    CREATE TABLE account (data TEXT NOT NULL);
    CREATE TABLE guilds (id INTEGER PRIMARY KEY, data TEXT NOT NULL);
    CREATE TABLE messages (
        channel INTEGER NOT NULL,
        id INTEGER NOT NULL,
        data TEXT NOT NULL,
        PRIMARY KEY (channel, id)
    ) WITHOUT ROWID;
";

/// What was known at the end of the last run, so that the window is not empty
/// until Discord answers. Nothing here is needed to work, and the token is
/// never in it.
///
/// Every call reads or writes a file: keep it off the interface thread.
pub struct Cache {
    db: Connection,
}

#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("cache database: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("cache data: {0}")]
    Data(#[from] serde_json::Error),
    #[error("cache file: {0}")]
    File(#[from] io::Error),
}

#[derive(Debug)]
pub struct Snapshot {
    pub me: User,
    pub guilds: Vec<Guild>,
}

impl Cache {
    /// Opens the cache in `directory`. A damaged or outdated file is replaced.
    pub fn open(directory: &Path) -> Result<Self, CacheError> {
        let path = directory.join(FILE);
        match Self::open_file(&path) {
            Ok(Some(cache)) => return Ok(cache),
            Ok(None) => tracing::info!("the cache has an old format, starting a new one"),
            Err(error) => tracing::warn!(%error, "cannot read the cache, starting a new one"),
        }
        for suffix in ["", "-wal", "-shm"] {
            match fs::remove_file(directory.join(format!("{FILE}{suffix}"))) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
        }
        match Self::open_file(&path)? {
            Some(cache) => Ok(cache),
            None => Err(io::Error::other("the new file is not usable").into()),
        }
    }

    /// Returns `None` for a file of another version.
    fn open_file(path: &Path) -> Result<Option<Self>, CacheError> {
        let db = Connection::open(path)?;
        // The cache can be lost, so waiting for the disk is not worth it.
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.pragma_update(None, "secure_delete", true)?;
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let is_new: bool = db.query_row("SELECT count(*) = 0 FROM sqlite_schema", [], |row| {
            row.get(0)
        })?;
        if is_new {
            db.execute_batch(TABLES)?;
            db.pragma_update(None, "user_version", VERSION)?;
        } else if version != VERSION {
            return Ok(None);
        }
        Ok(Some(Self { db }))
    }

    pub fn load(&self) -> Result<Option<Snapshot>, CacheError> {
        let me = self.load_account()?;
        let Some(me) = me else { return Ok(None) };
        let mut statement = self.db.prepare_cached("SELECT data FROM guilds")?;
        let guilds = statement.query_map([], |row| row.get::<_, String>(0))?;
        Ok(Some(Snapshot {
            me,
            guilds: guilds
                .map(|data| Ok(serde_json::from_str(&data?)?))
                .collect::<Result<_, CacheError>>()?,
        }))
    }

    /// Remembers whose data this is. Data of another account is deleted, then
    /// the result is `true`.
    pub fn set_account(&mut self, me: &User) -> Result<bool, CacheError> {
        let is_other = self.load_account()?.is_some_and(|old| old.id != me.id);
        if is_other {
            self.clear()?;
        }
        let transaction = self.db.transaction()?;
        transaction.execute("DELETE FROM account", [])?;
        transaction.execute(
            "INSERT INTO account (data) VALUES (?1)",
            [serde_json::to_string(me)?],
        )?;
        transaction.commit()?;
        Ok(is_other)
    }

    /// Deletes everything, for signing out.
    pub fn clear(&mut self) -> Result<(), CacheError> {
        self.db
            .execute_batch("DELETE FROM account; DELETE FROM guilds; DELETE FROM messages;")?;
        // Without this the old pages stay in the file next to the database.
        self.db
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    pub fn messages(&self, channel: ChannelId) -> Result<Vec<Message>, CacheError> {
        let mut statement = self
            .db
            .prepare_cached("SELECT data FROM messages WHERE channel = ?1 ORDER BY id")?;
        statement
            .query_map([key(channel.get())], |row| row.get::<_, String>(0))?
            .map(|data| Ok(serde_json::from_str(&data?)?))
            .collect()
    }

    /// Replaces what was known about the channel with its newest page.
    pub fn replace_messages(
        &mut self,
        channel: ChannelId,
        messages: &[Message],
    ) -> Result<(), CacheError> {
        let transaction = self.db.transaction()?;
        transaction.execute(
            "DELETE FROM messages WHERE channel = ?1",
            [key(channel.get())],
        )?;
        for message in messages {
            put_message(&transaction, message)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Records an event. `live` says whether the newest messages of a channel
    /// are stored: a message added to older ones would leave a gap.
    pub fn apply(
        &mut self,
        event: &Event,
        live: impl Fn(ChannelId) -> bool,
    ) -> Result<(), CacheError> {
        match event {
            Event::Connection(_) | Event::Typing { .. } => {}
            Event::SessionStarted { me, guilds } => {
                self.set_account(me)?;
                let stored = self.load()?.map(|it| it.guilds).unwrap_or_default();
                for guild in stored.iter().filter(|it| !guilds.contains(&it.id)) {
                    self.remove_guild(guild)?;
                }
            }
            Event::GuildAvailable(guild) => self.put_guild(guild)?,
            Event::GuildRemoved(id) => {
                if let Some(guild) = self.guild(*id)? {
                    self.remove_guild(&guild)?;
                }
            }
            Event::GuildChanged { guild: id, .. }
            | Event::GuildEmojisChanged { guild: id, .. }
            | Event::MyRolesChanged { guild: id, .. }
            | Event::RoleChanged { guild: id, .. }
            | Event::RoleRemoved { guild: id, .. }
            | Event::ThreadsSynced { guild: id, .. }
            | Event::ChannelChanged(Channel { guild: id, .. })
            | Event::ChannelRemoved { guild: id, .. } => {
                if let Event::ChannelRemoved { channel, .. } = event {
                    self.db.execute(
                        "DELETE FROM messages WHERE channel = ?1",
                        [key(channel.get())],
                    )?;
                }
                self.change_guild(*id, event)?;
            }
            Event::MessageCreated(message) => {
                if live(message.channel) {
                    put_message(&self.db, message)?;
                    self.db
                        .prepare_cached(
                            "DELETE FROM messages WHERE channel = ?1 AND id <= (
                                SELECT id FROM messages WHERE channel = ?1
                                ORDER BY id DESC LIMIT 1 OFFSET ?2
                            )",
                        )?
                        .execute(params![key(message.channel.get()), MESSAGES_PER_CHANNEL])?;
                }
            }
            Event::MessageChanged(message) => self.update_message(message)?,
            Event::ReactionAdded {
                channel,
                message,
                emoji,
                by_me,
            } => self.change_message(*channel, *message, |it| it.add_reaction(emoji, *by_me))?,
            Event::ReactionRemoved {
                channel,
                message,
                emoji,
                by_me,
            } => self.change_message(*channel, *message, |it| it.remove_reaction(emoji, *by_me))?,
            Event::ReactionsCleared {
                channel,
                message,
                emoji,
            } => {
                self.change_message(*channel, *message, |it| it.clear_reactions(emoji.as_ref()))?
            }
            Event::MessagesRemoved { channel, messages } => {
                let transaction = self.db.transaction()?;
                for message in messages {
                    remove_message(&transaction, *channel, *message)?;
                }
                transaction.commit()?;
            }
        }
        Ok(())
    }

    /// Does nothing if the message is not stored.
    fn update_message(&self, message: &Message) -> Result<(), CacheError> {
        self.db
            .prepare_cached("UPDATE messages SET data = ?3 WHERE channel = ?1 AND id = ?2")?
            .execute(params![
                key(message.channel.get()),
                key(message.id.get()),
                serde_json::to_string(message)?
            ])?;
        Ok(())
    }

    fn change_message(
        &self,
        channel: ChannelId,
        id: MessageId,
        change: impl FnOnce(&mut Message),
    ) -> Result<(), CacheError> {
        let data: Option<String> = self
            .db
            .prepare_cached("SELECT data FROM messages WHERE channel = ?1 AND id = ?2")?
            .query_row([key(channel.get()), key(id.get())], |row| row.get(0))
            .optional()?;
        if let Some(data) = data {
            let mut message = serde_json::from_str(&data)?;
            change(&mut message);
            self.update_message(&message)?;
        }
        Ok(())
    }

    fn guild(&self, id: GuildId) -> Result<Option<Guild>, CacheError> {
        let data: Option<String> = self
            .db
            .prepare_cached("SELECT data FROM guilds WHERE id = ?1")?
            .query_row([key(id.get())], |row| row.get(0))
            .optional()?;
        Ok(data.map(|data| serde_json::from_str(&data)).transpose()?)
    }

    fn put_guild(&self, guild: &Guild) -> Result<(), CacheError> {
        self.db
            .prepare_cached("INSERT OR REPLACE INTO guilds (id, data) VALUES (?1, ?2)")?
            .execute(params![key(guild.id.get()), serde_json::to_string(guild)?])?;
        Ok(())
    }

    /// Runs the event through [`State`], so that the rules are in one place.
    fn change_guild(&self, id: GuildId, event: &Event) -> Result<(), CacheError> {
        let (Some(guild), Some(me)) = (self.guild(id)?, self.load_account()?) else {
            return Ok(());
        };
        let mut state = State::restore(me, vec![guild]);
        if state.apply(event.clone()) != Change::Nothing
            && let Some(guild) = state.guild(id)
        {
            self.put_guild(guild)?;
        }
        Ok(())
    }

    fn load_account(&self) -> Result<Option<User>, CacheError> {
        let data: Option<String> = self
            .db
            .query_row("SELECT data FROM account", [], |row| row.get(0))
            .optional()?;
        Ok(data.map(|data| serde_json::from_str(&data)).transpose()?)
    }

    fn remove_guild(&mut self, guild: &Guild) -> Result<(), CacheError> {
        let transaction = self.db.transaction()?;
        transaction.execute("DELETE FROM guilds WHERE id = ?1", [key(guild.id.get())])?;
        for channel in &guild.channels {
            transaction.execute(
                "DELETE FROM messages WHERE channel = ?1",
                [key(channel.id.get())],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }
}

/// SQLite numbers are signed. Identifiers will not need the top bit before
/// the year 2084.
fn key(id: u64) -> i64 {
    id as i64
}

fn put_message(db: &Connection, message: &Message) -> Result<(), CacheError> {
    db.prepare_cached("INSERT OR REPLACE INTO messages (channel, id, data) VALUES (?1, ?2, ?3)")?
        .execute(params![
            key(message.channel.get()),
            key(message.id.get()),
            serde_json::to_string(message)?
        ])?;
    Ok(())
}

fn remove_message(
    db: &Connection,
    channel: ChannelId,
    message: MessageId,
) -> Result<(), CacheError> {
    db.prepare_cached("DELETE FROM messages WHERE channel = ?1 AND id = ?2")?
        .execute(params![key(channel.get()), key(message.get())])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{ME, channel, channel_id, guild, message, user};

    fn created(id: u64) -> Event {
        Event::MessageCreated(Box::new(message(10, id, "text")))
    }

    fn ids(cache: &Cache) -> Vec<u64> {
        let messages = cache.messages(channel_id(10)).unwrap();
        messages.iter().map(|message| message.id.get()).collect()
    }

    #[test]
    fn survives_a_restart() {
        let directory = tempfile::tempdir().unwrap();
        let mut guild = guild(1);
        guild.channels = vec![channel(1, 10)];
        {
            let mut cache = Cache::open(directory.path()).unwrap();
            assert!(cache.load().unwrap().is_none());
            cache.set_account(&user(ME)).unwrap();
            cache
                .apply(&Event::GuildAvailable(Box::new(guild.clone())), |_| false)
                .unwrap();
            let renamed = Event::GuildChanged {
                guild: guild.id,
                name: "New name".into(),
                owner: guild.owner,
                icon: None,
                upload_limit: guild.upload_limit,
            };
            cache.apply(&renamed, |_| false).unwrap();
            cache
                .replace_messages(channel_id(10), &[message(10, 5, "Привет")])
                .unwrap();
        }
        let cache = Cache::open(directory.path()).unwrap();
        let snapshot = cache.load().unwrap().unwrap();
        guild.name = "New name".into();
        assert_eq!(snapshot.me, user(ME));
        assert_eq!(snapshot.guilds, [guild]);
        assert_eq!(
            cache.messages(channel_id(10)).unwrap(),
            [message(10, 5, "Привет")]
        );
    }

    #[test]
    fn keeps_a_limited_number_of_messages_without_gaps() {
        let directory = tempfile::tempdir().unwrap();
        let mut cache = Cache::open(directory.path()).unwrap();
        cache.apply(&created(1), |_| false).unwrap();
        assert!(ids(&cache).is_empty(), "the channel is not live");
        for id in 1..=150 {
            cache.apply(&created(id), |_| true).unwrap();
        }
        assert_eq!(ids(&cache), (51..=150).collect::<Vec<_>>());
        let removed = Event::MessagesRemoved {
            channel: channel_id(10),
            messages: vec![MessageId::new(150).unwrap()],
        };
        cache.apply(&removed, |_| true).unwrap();
        assert_eq!(ids(&cache).last(), Some(&149));
    }

    #[test]
    fn another_account_and_lost_servers_leave_nothing_behind() {
        let directory = tempfile::tempdir().unwrap();
        let mut cache = Cache::open(directory.path()).unwrap();
        let mut guild = guild(1);
        guild.channels = vec![channel(1, 10)];
        cache.set_account(&user(ME)).unwrap();
        let fill = |cache: &mut Cache| {
            cache
                .apply(&Event::GuildAvailable(Box::new(guild.clone())), |_| true)
                .unwrap();
            cache.apply(&created(5), |_| true).unwrap();
        };

        fill(&mut cache);
        let session = Event::SessionStarted {
            me: user(ME),
            guilds: Vec::new(),
        };
        cache.apply(&session, |_| true).unwrap();
        assert!(cache.load().unwrap().unwrap().guilds.is_empty());
        assert!(ids(&cache).is_empty());

        fill(&mut cache);
        cache.set_account(&user(3)).unwrap();
        assert!(cache.load().unwrap().unwrap().guilds.is_empty());
        assert!(ids(&cache).is_empty());
    }

    #[test]
    fn signing_out_removes_texts_from_the_disk() {
        let directory = tempfile::tempdir().unwrap();
        let mut cache = Cache::open(directory.path()).unwrap();
        cache
            .replace_messages(channel_id(10), &[message(10, 5, "a private sentence")])
            .unwrap();
        cache.clear().unwrap();
        for file in fs::read_dir(directory.path()).unwrap() {
            let data = fs::read(file.unwrap().path()).unwrap();
            let text = String::from_utf8_lossy(&data);
            assert!(!text.contains("a private sentence"));
        }
    }

    #[test]
    fn replaces_damaged_and_outdated_files() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join(FILE), "this is not a database").unwrap();
        let cache = Cache::open(directory.path()).unwrap();
        cache.db.pragma_update(None, "user_version", 999).unwrap();
        cache
            .db
            .execute("INSERT INTO account (data) VALUES ('?')", [])
            .unwrap();
        drop(cache);
        assert!(
            Cache::open(directory.path())
                .unwrap()
                .load()
                .unwrap()
                .is_none()
        );
    }
}
