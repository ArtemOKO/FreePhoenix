use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

use freephoenix_model::{
    Channel, ChannelId, ChannelKind, Connection, Event, Guild, GuildId, Message, MessageKind,
    Permissions, User,
};

use crate::{Splice, Timeline, channel_permissions};

/// Active threads shown under a channel, besides the unread and the open one.
const LISTED_THREADS: usize = 5;

/// Messages kept for a channel that is not open.
const CLOSED_TIMELINE_LEN: usize = 100;

/// Everything the client knows in this run.
#[derive(Debug, Default)]
pub struct State {
    me: Option<User>,
    connection: Option<Connection>,
    /// Sorted by name: bots do not get the order that people choose.
    guilds: Vec<Guild>,
    timelines: HashMap<ChannelId, Timeline>,
    open: Option<ChannelId>,
    unread: HashSet<ChannelId>,
}

/// What has to be drawn again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Nothing,
    Connection,
    /// Servers, channels, roles or unread marks.
    Structure,
    /// The same, and the timelines are stale: load the open one again.
    Session,
    /// Rows of the open channel.
    Rows(Option<Splice>),
}

/// A line of the channel list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelRow<'a> {
    Category(&'a Channel),
    Channel(&'a Channel),
    /// Follows its channel.
    Thread(&'a Channel),
}

impl State {
    /// Starts with the servers from the last run.
    pub fn restore(me: User, guilds: Vec<Guild>) -> Self {
        let mut state = Self {
            me: Some(me),
            guilds,
            ..Self::default()
        };
        state.sort_guilds();
        state
    }

    pub fn me(&self) -> Option<&User> {
        self.me.as_ref()
    }

    pub fn set_me(&mut self, me: User) {
        self.me = Some(me);
    }

    /// `None` before the first attempt.
    pub fn connection(&self) -> Option<Connection> {
        self.connection
    }

    pub fn guilds(&self) -> &[Guild] {
        &self.guilds
    }

    pub fn guild(&self, id: GuildId) -> Option<&Guild> {
        self.guilds.iter().find(|guild| guild.id == id)
    }

    pub fn channel(&self, id: ChannelId) -> Option<&Channel> {
        self.guilds
            .iter()
            .flat_map(|guild| &guild.channels)
            .find(|channel| channel.id == id)
    }

    pub fn permissions(&self, channel: ChannelId) -> Permissions {
        let (Some(me), Some(channel)) = (&self.me, self.channel(channel)) else {
            return Permissions::NONE;
        };
        self.guild(channel.guild)
            .map(|guild| channel_permissions(guild, me.id, channel))
            .unwrap_or_default()
    }

    pub fn can_edit(&self, message: &Message) -> bool {
        self.is_mine(message) && message.kind == MessageKind::Regular
    }

    pub fn can_delete(&self, message: &Message) -> bool {
        // The original is in another channel.
        message.kind != MessageKind::ThreadStarter
            && (self.is_mine(message)
                || self
                    .permissions(message.channel)
                    .contains(Permissions::MANAGE_MESSAGES))
    }

    fn is_mine(&self, message: &Message) -> bool {
        self.me
            .as_ref()
            .is_some_and(|me| me.id == message.author.id)
    }

    /// Whether the message calls the signed-in account.
    pub fn mentions_me(&self, message: &Message) -> bool {
        let Some(me) = &self.me else { return false };
        message.mentions_everyone
            || message.mentions.iter().any(|it| it.user == me.id)
            || self
                .channel(message.channel)
                .and_then(|channel| self.guild(channel.guild))
                .is_some_and(|guild| {
                    message
                        .mentioned_roles
                        .iter()
                        .any(|role| guild.my_roles.contains(role))
                })
    }

    /// The channels that the account can see, in the order of the official
    /// client: first those without a category, then category by category, and
    /// voice channels after the others.
    pub fn channel_rows(&self, guild: GuildId) -> Vec<ChannelRow<'_>> {
        let (Some(me), Some(guild)) = (&self.me, self.guild(guild)) else {
            return Vec::new();
        };
        let order = |channel: &&Channel| {
            (
                channel.kind == ChannelKind::Voice,
                channel.position,
                channel.id,
            )
        };
        let mut categories: Vec<&Channel> = Vec::new();
        let mut channels: Vec<&Channel> = Vec::new();
        for channel in &guild.channels {
            if channel.kind == ChannelKind::Category {
                categories.push(channel);
            } else if channel.kind == ChannelKind::Thread {
                // Added to the rows of their channels.
            } else if channel_permissions(guild, me.id, channel).contains(Permissions::VIEW_CHANNEL)
            {
                channels.push(channel);
            }
        }
        categories.sort_by_key(order);
        channels.sort_by_key(order);

        let known = |channel: &Channel| {
            channel
                .parent
                .filter(|parent| categories.iter().any(|it| it.id == *parent))
        };
        let mut rows = Vec::new();
        for channel in channels.iter().filter(|it| known(it).is_none()) {
            self.add_rows(&mut rows, channel);
        }
        for category in &categories {
            let mut children = channels
                .iter()
                .filter(|channel| channel.parent == Some(category.id))
                .peekable();
            if children.peek().is_some() {
                rows.push(ChannelRow::Category(category));
                for channel in children {
                    self.add_rows(&mut rows, channel);
                }
            }
        }
        rows
    }

    fn add_rows<'a>(&'a self, rows: &mut Vec<ChannelRow<'a>>, channel: &'a Channel) {
        rows.push(ChannelRow::Channel(channel));
        if !channel.kind.has_threads() {
            return;
        }
        // A forum has a list of its posts already.
        let is_forum = channel.kind == ChannelKind::Forum;
        for (index, thread) in self.threads(channel).into_iter().enumerate() {
            if self.open == Some(thread.id)
                || !is_forum
                    && (index < LISTED_THREADS && !thread.is_archived()
                        || self.is_unread(thread.id))
            {
                rows.push(ChannelRow::Thread(thread));
            }
        }
    }

    /// The loaded threads of a channel: the active ones first, then by the last
    /// message.
    pub fn threads(&self, channel: &Channel) -> Vec<&Channel> {
        let Some(guild) = self.guild(channel.guild) else {
            return Vec::new();
        };
        let mut threads: Vec<_> = guild
            .channels
            .iter()
            .filter(|it| it.kind == ChannelKind::Thread && it.parent == Some(channel.id))
            .collect();
        threads.sort_by_key(|it| (it.is_archived(), Reverse(it.last_activity())));
        threads
    }

    /// New messages came to the channel since it was open. A forum has them in
    /// its posts.
    pub fn is_unread(&self, channel: ChannelId) -> bool {
        self.unread.contains(&channel)
            || self
                .channel(channel)
                .filter(|channel| channel.kind == ChannelKind::Forum)
                .is_some_and(|channel| {
                    let posts = self.threads(channel);
                    posts.iter().any(|it| self.unread.contains(&it.id))
                })
    }

    pub fn is_guild_unread(&self, guild: &Guild) -> bool {
        guild.channels.iter().any(|it| self.is_unread(it.id))
    }

    pub fn open_channel(&self) -> Option<ChannelId> {
        self.open
    }

    pub fn open(&mut self, channel: Option<ChannelId>) {
        if let Some(old) = self.open
            && self.open != channel
            && let Some(timeline) = self.timelines.get_mut(&old)
        {
            timeline.trim(CLOSED_TIMELINE_LEN);
        }
        self.open = channel;
        if let Some(channel) = channel {
            self.unread.remove(&channel);
            self.timelines.entry(channel).or_default();
        }
    }

    pub fn timeline(&self, channel: ChannelId) -> Option<&Timeline> {
        self.timelines.get(&channel)
    }

    pub fn timeline_mut(&mut self, channel: ChannelId) -> &mut Timeline {
        self.timelines.entry(channel).or_default()
    }

    pub fn apply(&mut self, event: Event) -> Change {
        match event {
            Event::Connection(connection) => {
                self.connection = Some(connection);
                Change::Connection
            }
            Event::SessionStarted { me, guilds } => {
                self.me = Some(me);
                // The rest stays until its fresh data arrives.
                self.guilds.retain(|guild| guilds.contains(&guild.id));
                self.timelines.values_mut().for_each(Timeline::mark_stale);
                Change::Session
            }
            Event::GuildAvailable(mut guild) => {
                if let Some(index) = self.guilds.iter().position(|it| it.id == guild.id) {
                    // Discord sends only the active threads.
                    let old = self.guilds.remove(index).channels;
                    let is_new = |id| guild.channels.iter().all(|it| it.id != id);
                    let archived: Vec<_> = old
                        .into_iter()
                        .filter(|it| it.is_archived() && is_new(it.id))
                        .collect();
                    guild.channels.extend(archived);
                }
                self.guilds.push(*guild);
                self.sort_guilds();
                Change::Structure
            }
            Event::GuildChanged {
                guild,
                name,
                owner,
                icon,
                upload_limit,
            } => {
                let changed = self.change_guild(guild, |guild| {
                    guild.name = name;
                    guild.owner = owner;
                    guild.icon = icon;
                    guild.upload_limit = upload_limit;
                });
                self.sort_guilds();
                changed
            }
            Event::GuildRemoved(id) => {
                if let Some(index) = self.guilds.iter().position(|guild| guild.id == id) {
                    let guild = self.guilds.remove(index);
                    for channel in guild.channels {
                        self.forget_channel(channel.id);
                    }
                }
                Change::Structure
            }
            Event::MyRolesChanged { guild, roles } => {
                self.change_guild(guild, |guild| guild.my_roles = roles)
            }
            Event::RoleChanged { guild, role } => self.change_guild(guild, |guild| {
                guild.roles.retain(|it| it.id != role.id);
                guild.roles.push(role);
            }),
            Event::RoleRemoved { guild, role } => self.change_guild(guild, |guild| {
                guild.roles.retain(|it| it.id != role);
                guild.my_roles.retain(|it| *it != role);
            }),
            Event::ChannelChanged(channel) => self.change_guild(channel.guild, |guild| {
                guild.channels.retain(|it| it.id != channel.id);
                guild.channels.push(channel);
            }),
            Event::ThreadsSynced {
                guild,
                parents,
                threads,
            } => self.change_guild(guild, |guild| {
                guild.channels.retain(|it| {
                    let is_synced = it.kind == ChannelKind::Thread
                        && (parents.is_empty()
                            || it.parent.is_some_and(|it| parents.contains(&it)));
                    !is_synced || it.is_archived() && threads.iter().all(|new| new.id != it.id)
                });
                guild.channels.extend(threads);
            }),
            Event::ChannelRemoved { guild, channel } => {
                let is_gone = |it: &Channel| {
                    it.id == channel || it.kind == ChannelKind::Thread && it.parent == Some(channel)
                };
                let gone: Vec<_> = self
                    .guild(guild)
                    .map(|guild| &guild.channels)
                    .into_iter()
                    .flatten()
                    .filter(|it| is_gone(it))
                    .map(|it| it.id)
                    .collect();
                for channel in gone {
                    self.forget_channel(channel);
                }
                self.change_guild(guild, |guild| guild.channels.retain(|it| !is_gone(it)))
            }
            Event::MessageCreated(message) => {
                let channel = message.channel;
                self.count_in_thread(&message);
                let me = self.me.as_ref().map(|me| me.id);
                let is_mine = me == Some(message.author.id);
                let is_open = self.open == Some(channel);
                let splice = self.timelines.get_mut(&channel).and_then(|timeline| {
                    let splice = timeline.insert(*message, me);
                    if !is_open {
                        timeline.trim(CLOSED_TIMELINE_LEN);
                    }
                    splice
                });
                if is_open {
                    Change::Rows(splice)
                } else if !is_mine && self.unread.insert(channel) {
                    Change::Structure
                } else {
                    Change::Nothing
                }
            }
            Event::MessageChanged(message) => {
                let channel = message.channel;
                self.change_rows(channel, |timeline| timeline.replace(*message))
            }
            Event::GuildEmojisChanged { guild, emojis } => {
                self.change_guild(guild, |guild| guild.emojis = emojis)
            }
            Event::ReactionAdded {
                channel,
                message,
                emoji,
                by_me,
            } => self.change_rows(channel, |timeline| {
                timeline.change(message, |it| it.add_reaction(&emoji, by_me))
            }),
            Event::ReactionRemoved {
                channel,
                message,
                emoji,
                by_me,
            } => self.change_rows(channel, |timeline| {
                timeline.change(message, |it| it.remove_reaction(&emoji, by_me))
            }),
            Event::ReactionsCleared {
                channel,
                message,
                emoji,
            } => self.change_rows(channel, |timeline| {
                timeline.change(message, |it| it.clear_reactions(emoji.as_ref()))
            }),
            // The view keeps this for a few seconds.
            Event::Typing { .. } => Change::Nothing,
            Event::MessagesRemoved { channel, messages } => {
                // Usually one. For more the list is simply built again.
                if let [message] = messages[..] {
                    return self.change_rows(channel, |timeline| timeline.remove(message));
                }
                self.change_rows(channel, |timeline| {
                    let old_len = timeline.len();
                    for message in messages {
                        timeline.remove(message);
                    }
                    (timeline.len() != old_len).then(|| Splice {
                        range: 0..old_len,
                        count: timeline.len(),
                    })
                })
            }
        }
    }

    /// Discord does not report this in another way.
    fn count_in_thread(&mut self, message: &Message) {
        let thread = self
            .guilds
            .iter_mut()
            .flat_map(|guild| &mut guild.channels)
            .find(|channel| channel.id == message.channel)
            .and_then(|channel| channel.thread.as_mut());
        if let Some(thread) = thread
            && thread.last_message < Some(message.id)
        {
            thread.last_message = Some(message.id);
            thread.message_count += 1;
        }
    }

    fn change_rows(
        &mut self,
        channel: ChannelId,
        change: impl FnOnce(&mut Timeline) -> Option<Splice>,
    ) -> Change {
        let splice = self.timelines.get_mut(&channel).and_then(change);
        if self.open == Some(channel) && splice.is_some() {
            Change::Rows(splice)
        } else {
            Change::Nothing
        }
    }

    fn change_guild(&mut self, id: GuildId, change: impl FnOnce(&mut Guild)) -> Change {
        match self.guilds.iter_mut().find(|guild| guild.id == id) {
            Some(guild) => {
                change(guild);
                Change::Structure
            }
            None => Change::Nothing,
        }
    }

    fn forget_channel(&mut self, channel: ChannelId) {
        self.timelines.remove(&channel);
        self.unread.remove(&channel);
        if self.open == Some(channel) {
            self.open = None;
        }
    }

    fn sort_guilds(&mut self) {
        self.guilds
            .sort_by_cached_key(|guild| (guild.name.to_lowercase(), guild.id));
    }
}

#[cfg(test)]
mod tests {
    use freephoenix_model::{Emoji, Overwrite, OverwriteTarget};

    use super::*;
    use crate::fixtures::{ME, channel, channel_id, guild, message, thread, user};

    fn state(guild: Guild) -> State {
        State::restore(user(ME), vec![guild])
    }

    #[test]
    fn knows_whose_message_it_is() {
        let mut guild = guild(1);
        guild.channels = vec![channel(1, 10)];
        for role in &mut guild.roles {
            role.permissions = Permissions::VIEW_CHANNEL;
        }
        let state = state(guild);
        let mut message = message(10, 1, "text");
        message.author = user(ME);
        assert!(state.can_edit(&message) && state.can_delete(&message));
        message.kind = MessageKind::Pinned;
        assert!(!state.can_edit(&message));

        message.author = user(ME + 1);
        assert!(!state.can_delete(&message) && !state.mentions_me(&message));
        message.mentions = vec![freephoenix_model::Mention {
            user: user(ME).id,
            nick: None,
            user_name: "me".to_owned(),
        }];
        assert!(state.mentions_me(&message));
    }

    #[test]
    fn threads_are_listed_under_their_channels() {
        let mut guild = guild(1);
        let id = guild.id;
        let mut archived = thread(1, 30, 10);
        if let Some(thread) = &mut archived.thread {
            thread.archived = true;
        }
        let forum = Channel {
            kind: ChannelKind::Forum,
            position: 1,
            ..channel(1, 20)
        };
        guild.channels = vec![channel(1, 10), forum.clone(), archived];
        guild.channels.extend((11..=17).map(|id| thread(1, id, 10)));
        guild.channels.push(thread(1, 21, 20));
        let mut state = state(guild.clone());
        let rows = |state: &State| {
            let rows = state.channel_rows(id).into_iter();
            rows.map(|row| match row {
                ChannelRow::Category(it) | ChannelRow::Channel(it) | ChannelRow::Thread(it) => {
                    it.id.get()
                }
            })
            .collect::<Vec<_>>()
        };
        assert_eq!(rows(&state), [10, 17, 16, 15, 14, 13, 20]);

        state.apply(created(11, 1_000));
        state.apply(created(21, 1_001));
        assert_eq!(
            rows(&state),
            [10, 11, 17, 16, 15, 14, 20],
            "the newest first"
        );
        assert!(state.is_unread(forum.id));
        let first = state.threads(&forum)[0].thread.clone().unwrap();
        assert_eq!(first.message_count, 1);

        // A new connection tells only about active threads.
        guild.channels.retain(|it| !it.is_archived());
        state.apply(Event::GuildAvailable(Box::new(guild)));
        assert!(state.channel(channel_id(30)).is_some());
        state.apply(Event::ThreadsSynced {
            guild: id,
            parents: vec![channel_id(10)],
            threads: vec![thread(1, 12, 10)],
        });
        assert_eq!(rows(&state), [10, 12, 20]);
        assert!(
            state.channel(channel_id(21)).is_some(),
            "of another channel"
        );

        state.open(Some(channel_id(21)));
        assert_eq!(rows(&state), [10, 12, 20, 21]);
        state.open(Some(channel_id(12)));
        state.apply(Event::ChannelRemoved {
            guild: id,
            channel: channel_id(10),
        });
        assert!(state.channel(channel_id(12)).is_none());
        assert_eq!((state.open_channel(), rows(&state)), (None, vec![20]));
    }

    #[test]
    fn reactions_are_counted() {
        let mut guild = guild(1);
        guild.channels = vec![channel(1, 10)];
        let mut state = state(guild);
        let channel = channel_id(10);
        state.open(Some(channel));
        let timeline = state.timeline_mut(channel);
        timeline.start_loading_newest();
        timeline.newest_loaded(vec![message(10, 5, "text")], false);
        let message = freephoenix_model::MessageId::new(5).unwrap();
        let emoji = |text: &str| Emoji::Unicode(text.to_owned());
        let mut react = |text: &str, by_me: bool, add: bool| {
            let emoji = emoji(text);
            let change = state.apply(match add {
                true => Event::ReactionAdded {
                    channel,
                    message,
                    emoji,
                    by_me,
                },
                false => Event::ReactionRemoved {
                    channel,
                    message,
                    emoji,
                    by_me,
                },
            });
            assert!(matches!(change, Change::Rows(Some(_))));
            let (_, message) = state.timeline(channel).unwrap().find(message).unwrap();
            let list = message.reactions.iter();
            list.map(|it| {
                format!(
                    "{}{}{}",
                    it.emoji,
                    it.count,
                    if it.by_me { "!" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join(" ")
        };
        assert_eq!(react("a", false, true), "a1");
        assert_eq!(react("a", true, true), "a2!");
        assert_eq!(react("a", true, true), "a2!", "reported twice");
        assert_eq!(react("b", false, true), "a2! b1");
        assert_eq!(react("a", true, false), "a1 b1");
        assert_eq!(react("a", false, false), "b1");
        assert_eq!(react("unknown", false, false), "b1");
        state.apply(Event::ReactionsCleared {
            channel,
            message,
            emoji: None,
        });
        let (_, message) = state.timeline(channel).unwrap().find(message).unwrap();
        assert!(message.reactions.is_empty());
    }

    fn created(channel: u64, id: u64) -> Event {
        Event::MessageCreated(Box::new(message(channel, id, "text")))
    }

    #[test]
    fn channels_are_ordered_and_hidden_ones_left_out() {
        let mut guild = guild(1);
        let everyone = guild.id.everyone_role();
        let with = |id, kind, position, parent: Option<u64>| Channel {
            kind,
            position,
            parent: parent.map(channel_id),
            ..channel(1, id)
        };
        let mut hidden = with(16, ChannelKind::Text, 0, Some(20));
        hidden.overwrites = vec![Overwrite {
            target: OverwriteTarget::Role(everyone),
            allow: Permissions::NONE,
            deny: Permissions::VIEW_CHANNEL,
        }];
        guild.channels = vec![
            with(20, ChannelKind::Category, 1, None),
            with(21, ChannelKind::Category, 0, None),
            with(22, ChannelKind::Category, 2, None),
            with(11, ChannelKind::Voice, 0, Some(20)),
            with(12, ChannelKind::Text, 5, Some(20)),
            with(13, ChannelKind::Text, 4, Some(20)),
            with(14, ChannelKind::Text, 9, None),
            with(15, ChannelKind::Text, 9, Some(21)),
            hidden,
            with(17, ChannelKind::Text, 10, Some(404)),
        ];
        let id = guild.id;
        let state = state(guild);
        let rows: Vec<_> = state
            .channel_rows(id)
            .into_iter()
            .map(|row| match row {
                ChannelRow::Category(it) | ChannelRow::Channel(it) | ChannelRow::Thread(it) => {
                    it.id.get()
                }
            })
            .collect();
        assert_eq!(rows, [14, 17, 21, 15, 20, 13, 12, 11]);
    }

    #[test]
    fn unread_marks_come_and_go() {
        let mut guild = guild(1);
        guild.channels = vec![channel(1, 10), channel(1, 11)];
        let mut state = state(guild);
        state.open(Some(channel_id(10)));

        assert_eq!(state.apply(created(11, 5)), Change::Structure);
        assert_eq!(state.apply(created(11, 6)), Change::Nothing);
        assert!(state.is_unread(channel_id(11)));
        assert!(state.is_guild_unread(&state.guilds()[0]));
        state.apply(created(10, 7));
        assert!(!state.is_unread(channel_id(10)), "it is open");
        state.open(Some(channel_id(11)));
        assert!(!state.is_unread(channel_id(11)));
    }

    #[test]
    fn new_session_keeps_the_view_and_asks_to_reload() {
        let mut first = guild(1);
        first.channels = vec![channel(1, 10)];
        let mut state = State::restore(user(ME), vec![first, guild(2)]);
        state.open(Some(channel_id(10)));
        state.timeline_mut(channel_id(10)).start_loading_newest();
        state
            .timeline_mut(channel_id(10))
            .newest_loaded(vec![message(10, 5, "text")], false);

        let change = state.apply(Event::SessionStarted {
            me: user(ME),
            guilds: vec![GuildId::new(1).unwrap()],
        });
        assert_eq!(change, Change::Session);
        assert_eq!(state.guilds().len(), 1, "left the second server");
        let timeline = state.timeline_mut(channel_id(10));
        assert_eq!(timeline.len(), 1);
        assert!(timeline.start_loading_newest());
    }

    #[test]
    fn removing_the_open_channel_closes_it() {
        let mut guild = guild(1);
        guild.channels = vec![channel(1, 10)];
        let id = guild.id;
        let mut state = state(guild);
        state.open(Some(channel_id(10)));
        state.apply(Event::ChannelRemoved {
            guild: id,
            channel: channel_id(10),
        });
        assert_eq!(state.open_channel(), None);
        assert!(state.channel(channel_id(10)).is_none());
    }

    #[test]
    fn bulk_removal_is_one_change() {
        let mut state = state(guild(1));
        state.open(Some(channel_id(10)));
        let timeline = state.timeline_mut(channel_id(10));
        timeline.start_loading_newest();
        timeline.newest_loaded((1..6).map(|id| message(10, id, "text")).collect(), false);
        let change = state.apply(Event::MessagesRemoved {
            channel: channel_id(10),
            messages: [2, 3, 99]
                .map(|id| freephoenix_model::MessageId::new(id).unwrap())
                .to_vec(),
        });
        let splice = Splice {
            range: 0..5,
            count: 3,
        };
        assert_eq!(change, Change::Rows(Some(splice)));
    }
}
