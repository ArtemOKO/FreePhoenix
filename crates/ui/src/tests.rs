//! Draws the real views without a window system and checks what they ask for.

// No `gpui_kit::*`: its `test` would shadow the standard `#[test]` that the
// GPUI macro expands to.
use async_channel::{Receiver, Sender};
use freephoenix_model::{
    Channel, ChannelId, ChannelKind, Connection, Event, Guild, GuildId, Message, MessageId,
    MessageKind, Permissions, Role, User, UserId,
};
use gpui_kit::{TestAppContext, VisualTestContext};

use crate::{Bridge, Command, Page, Shell, Update};

struct Core {
    updates: Sender<Update>,
    commands: Receiver<Command>,
}

impl Core {
    fn send(&self, update: Update, cx: &mut VisualTestContext) {
        self.updates.try_send(update).unwrap();
        cx.run_until_parked();
    }

    fn next(&self) -> Option<Command> {
        self.commands.try_recv().ok()
    }
}

fn open(cx: &mut TestAppContext) -> (Core, &mut VisualTestContext) {
    cx.update(crate::init);
    let (commands, command_receiver) = async_channel::unbounded();
    let (update_sender, updates) = async_channel::unbounded();
    let bridge = Bridge { commands, updates };
    let (_, cx) = cx.add_window_view(|window, cx| Shell::new(bridge, "1.2.3", window, cx));
    let core = Core {
        updates: update_sender,
        commands: command_receiver,
    };
    (core, cx)
}

fn user(id: u64) -> User {
    User {
        id: UserId::new(id).unwrap(),
        name: format!("user-{id}"),
        global_name: None,
        bot: false,
    }
}

fn guild(id: u64, channels: &[u64]) -> Guild {
    let id = GuildId::new(id).unwrap();
    Guild {
        id,
        name: format!("Server {id}"),
        owner: user(9).id,
        roles: vec![Role {
            id: id.everyone_role(),
            name: "@everyone".to_owned(),
            permissions: Permissions::ALL,
        }],
        channels: channels
            .iter()
            .map(|channel| Channel {
                id: ChannelId::new(*channel).unwrap(),
                guild: id,
                kind: ChannelKind::Text,
                name: format!("channel-{channel}"),
                topic: Some("Topic".to_owned()),
                position: 0,
                parent: None,
                overwrites: Vec::new(),
            })
            .collect(),
        my_roles: Vec::new(),
    }
}

fn message(id: u64, author: u64) -> Message {
    Message {
        id: MessageId::new(id).unwrap(),
        channel: ChannelId::new(10).unwrap(),
        author: user(author),
        nick: None,
        kind: MessageKind::Regular,
        content: format!("text {id}"),
        sent_at_ms: id as i64 * 60_000,
        edited: false,
        attachments: Vec::new(),
        stickers: Vec::new(),
        embed_count: 0,
        reply_to: None,
    }
}

fn restore(core: &Core, guilds: Vec<Guild>, cx: &mut VisualTestContext) {
    core.send(
        Update::Restored {
            me: user(1),
            guilds,
        },
        cx,
    );
}

#[gpui_kit::test]
fn signs_in_with_a_typed_token(cx: &mut TestAppContext) {
    let (core, cx) = open(cx);
    core.send(Update::SignedOut { reason: None }, cx);
    cx.simulate_input("two words");
    cx.simulate_keystrokes("enter");
    assert!(core.next().is_none(), "not a token");

    core.send(Update::SignedOut { reason: None }, cx);
    cx.simulate_input("not-a-real-token");
    cx.simulate_keystrokes("enter");
    let Some(Command::SignIn { token, remember }) = core.next() else {
        panic!("no sign-in");
    };
    assert_eq!(token.expose(), "not-a-real-token");
    assert!(remember);
    core.send(
        Update::SignedOut {
            reason: Some("Refused.".into()),
        },
        cx,
    );
    core.send(Update::SignedIn(user(1)), cx);
}

#[gpui_kit::test]
fn opens_a_channel_loads_pages_and_sends(cx: &mut TestAppContext) {
    let (core, cx) = open(cx);
    restore(&core, vec![guild(1, &[10, 11]), guild(2, &[])], cx);
    let channel = ChannelId::new(10).unwrap();
    assert!(matches!(core.next(), Some(Command::LoadNewest(it)) if it == channel));

    // Few enough to see the first row, so the next page is wanted at once.
    let page = Page {
        messages: vec![message(50, 2), message(51, 2), message(52, 3)],
        has_older: true,
    };
    let result = Ok(page);
    core.send(Update::Newest { channel, result }, cx);
    let Some(Command::LoadOlder { before, .. }) = core.next() else {
        panic!("older messages were not requested");
    };
    assert_eq!(before.get(), 50);
    assert!(core.next().is_none(), "only one request at a time");
    let result = Ok(Page {
        messages: vec![message(49, 2)],
        has_older: false,
    });
    core.send(Update::Older { channel, result }, cx);
    assert!(core.next().is_none(), "this was the beginning");

    cx.simulate_input("  hello  ");
    cx.simulate_keystrokes("enter");
    let Some(Command::Send {
        content, pending, ..
    }) = core.next()
    else {
        panic!("nothing was sent");
    };
    assert_eq!(content, "hello");
    core.send(
        Update::Sent {
            channel,
            pending,
            result: Err("offline".into()),
        },
        cx,
    );
    cx.simulate_keystrokes("enter");
    assert!(core.next().is_none(), "the field is empty");
}

#[gpui_kit::test]
fn survives_errors_and_lost_channels(cx: &mut TestAppContext) {
    let (core, cx) = open(cx);
    restore(&core, vec![guild(1, &[10])], cx);
    let channel = ChannelId::new(10).unwrap();
    core.next();
    let result = Err("offline".to_owned());
    core.send(Update::Newest { channel, result }, cx);
    core.send(Update::Event(Event::Connection(Connection::Online)), cx);
    assert!(
        matches!(core.next(), Some(Command::LoadNewest(_))),
        "tries again when the connection is back"
    );
    core.send(Update::Notice("Something to know.".into()), cx);

    core.send(
        Update::Event(Event::GuildAvailable(Box::new(guild(2, &[20])))),
        cx,
    );
    let guild = GuildId::new(1).unwrap();
    core.send(Update::Event(Event::GuildRemoved(guild)), cx);
    let Some(Command::LoadNewest(next)) = core.next() else {
        panic!("the other server was not opened");
    };
    assert_eq!(next.get(), 20);
    core.send(
        Update::Event(Event::GuildRemoved(GuildId::new(2).unwrap())),
        cx,
    );
}
