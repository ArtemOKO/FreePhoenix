//! Draws the real views without a window system and checks what they ask for.

// No `gpui_kit::*`: its `test` would shadow the standard `#[test]` that the
// GPUI macro expands to.
use std::time::Duration;

use async_channel::{Receiver, Sender};
use freephoenix_media::Bitmap;
use freephoenix_model::{
    Attachment, Channel, ChannelId, ChannelKind, Connection, Embed, EmbedField, Emoji, Event,
    Guild, GuildId, Member, Message, MessageId, MessageKind, Permissions, Picture, PictureKind,
    Role, Thread, ThreadStart, User, UserId,
};
use gpui_kit::{
    AppContext as _, ClipboardItem, Image, ImageFormat, Modifiers, TestAppContext,
    VisualTestContext, base::Root, point, px,
};

use crate::{Bridge, Command, Page, PictureError, Shell, ThreadPage, Update};

struct Core {
    updates: Sender<Update>,
    commands: Receiver<Command>,
}

impl Core {
    fn send(&self, update: Update, cx: &mut VisualTestContext) {
        self.updates.try_send(update).unwrap();
        cx.run_until_parked();
    }

    /// The next command, except that the user is writing.
    fn next(&self) -> Option<Command> {
        loop {
            match self.next_of_all()? {
                Command::Typing(_) => {}
                command => return Some(command),
            }
        }
    }

    fn next_of_all(&self) -> Option<Command> {
        self.commands.try_recv().ok()
    }
}

fn open(cx: &mut TestAppContext) -> (Core, &mut VisualTestContext) {
    cx.update(crate::init);
    let (commands, command_receiver) = async_channel::unbounded();
    let (update_sender, updates) = async_channel::unbounded();
    let bridge = Bridge { commands, updates };
    // The same as in the program: dialogs are drawn by the root view.
    let (_, cx) = cx.add_window_view(|window, cx| {
        let shell = cx.new(|cx| Shell::new(bridge, "1.2.3", window, cx));
        Root::new(shell, window, cx)
    });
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
        avatar: None,
    }
}

fn guild(id: u64, channels: &[u64]) -> Guild {
    let id = GuildId::new(id).unwrap();
    Guild {
        id,
        name: format!("Server {id}"),
        owner: user(9).id,
        icon: None,
        upload_limit: 1024,
        roles: vec![Role {
            id: id.everyone_role(),
            name: "@everyone".to_owned(),
            permissions: Permissions::ALL,
            mentionable: false,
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
                thread: None,
            })
            .collect(),
        my_roles: Vec::new(),
        emojis: Vec::new(),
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
        reactions: Vec::new(),
        embeds: Vec::new(),
        reply_to: None,
        thread: None,
        mentions: Vec::new(),
        mentioned_roles: Vec::new(),
        mentions_everyone: false,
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

/// Opens a channel with messages 50 and 51 of somebody and 52 of our own.
fn open_channel(core: &Core, cx: &mut VisualTestContext) -> ChannelId {
    restore(core, vec![guild(1, &[10])], cx);
    core.next();
    let channel = ChannelId::new(10).unwrap();
    let result = Ok(Page {
        messages: vec![message(50, 2), message(51, 2), message(52, 1)],
        has_older: false,
    });
    core.send(Update::Newest { channel, result }, cx);
    channel
}

#[gpui_kit::test]
fn edits_the_last_own_message(cx: &mut TestAppContext) {
    let (core, cx) = open(cx);
    open_channel(&core, cx);
    cx.simulate_keystrokes("up");
    cx.simulate_input(" more");
    cx.simulate_keystrokes("enter");
    let Some(Command::Edit {
        message, content, ..
    }) = core.next()
    else {
        panic!("nothing was changed");
    };
    assert_eq!((message.get(), content.as_str()), (52, "text 52 more"));
    cx.simulate_keystrokes("enter");
    assert!(core.next().is_none(), "already on its way");

    // After an error the text is still there.
    let result = Err("offline".to_owned());
    core.send(Update::Edited { message, result }, cx);
    cx.simulate_keystrokes("enter");
    assert!(matches!(core.next(), Some(Command::Edit { .. })));
    let result = Ok(());
    core.send(Update::Edited { message, result }, cx);
    cx.simulate_input("new");
    cx.simulate_keystrokes("enter");
    assert!(matches!(core.next(), Some(Command::Send { content, .. }) if content == "new"));
}

#[gpui_kit::test]
fn mentions_are_chosen_from_a_list(cx: &mut TestAppContext) {
    let (core, cx) = open(cx);
    open_channel(&core, cx);
    cx.simulate_input("hi @us");
    assert!(cx.debug_bounds("mention-1").is_some());
    // The newest author is the account itself.
    cx.simulate_keystrokes("down enter");
    assert!(core.next().is_none(), "Enter only chose a name");
    cx.simulate_input("#ch");
    cx.simulate_keystrokes("tab enter");
    assert!(
        matches!(core.next(), Some(Command::Send { content, .. }) if content == "hi <@2> <#10>")
    );

    // Others are found by the server, after a pause.
    cx.simulate_input("@Об");
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let Some(Command::FindMembers { guild, name }) = core.next() else {
        panic!("nobody was looked for");
    };
    assert_eq!(name, "об");
    let members = vec![Member {
        user: user(7),
        nick: Some("Облако".to_owned()),
    }];
    core.send(
        Update::Members {
            guild,
            name,
            members,
        },
        cx,
    );
    let place = cx.debug_bounds("mention-0").unwrap().center();
    cx.simulate_click(place, Modifiers::default());
    cx.simulate_keystrokes("enter");
    assert!(matches!(core.next(), Some(Command::Send { content, .. }) if content == "<@7>"));

    // Escape closes the list and leaves the text.
    cx.simulate_input("@us");
    cx.simulate_keystrokes("escape enter");
    assert!(matches!(core.next(), Some(Command::Send { content, .. }) if content == "@us"));
}

fn thread(id: u64, parent: u64) -> Channel {
    let mut thread = guild(1, &[id]).channels.remove(0);
    thread.kind = ChannelKind::Thread;
    thread.parent = ChannelId::new(parent);
    thread.thread = Some(Thread {
        archived: false,
        archived_at_ms: 0,
        locked: false,
        message_count: 2,
        last_message: None,
    });
    thread
}

#[gpui_kit::test]
fn a_message_begins_a_thread(cx: &mut TestAppContext) {
    let (core, cx) = open(cx);
    let channel = open_channel(&core, cx);
    cx.simulate_input("draft");
    // After "Reply" and "React".
    let buttons = cx.debug_bounds("actions-51").unwrap();
    cx.simulate_mouse_move(buttons.center(), None, Modifiers::default());
    cx.simulate_click(buttons.center(), Modifiers::default());
    cx.simulate_input("talk");
    cx.simulate_keystrokes("enter");
    let Some(Command::CreateThread { name, start, .. }) = core.next() else {
        panic!("no thread was created");
    };
    assert_eq!(name, "talk", "the suggested name was selected");
    assert_eq!(start, ThreadStart::Message(MessageId::new(51).unwrap()));

    let thread = thread(51, 10);
    let id = thread.id;
    core.send(Update::Event(Event::ChannelChanged(thread)), cx);
    let result = Ok(id);
    core.send(Update::ThreadCreated { channel, result }, cx);
    assert!(matches!(core.next(), Some(Command::LoadNewest(it)) if it == id));
    cx.simulate_input("inside");
    cx.simulate_keystrokes("enter");
    assert!(matches!(core.next(), Some(Command::Send { channel, .. }) if channel == id));
}

#[gpui_kit::test]
fn a_forum_shows_posts_and_makes_new_ones(cx: &mut TestAppContext) {
    let (core, cx) = open(cx);
    let mut guild = guild(1, &[10]);
    guild.channels[0].kind = ChannelKind::Forum;
    guild.channels.push(thread(60, 10));
    restore(&core, vec![guild], cx);
    let channel = ChannelId::new(10).unwrap();
    let Some(Command::LoadThreads { before_ms, .. }) = core.next() else {
        panic!("archived posts were not requested");
    };
    assert_eq!(before_ms, None);
    let archived = (100..150).rev().map(|id| {
        let mut thread = thread(id, 10);
        if let Some(thread) = &mut thread.thread {
            thread.archived = true;
        }
        thread
    });
    let result = Ok(ThreadPage {
        threads: archived.collect(),
        has_more: true,
    });
    core.send(Update::Threads { channel, result }, cx);
    assert!(cx.debug_bounds("thread-row-149").is_some());

    cx.simulate_input("the text");
    cx.simulate_keystrokes("enter");
    assert!(
        core.next().is_none(),
        "the title is missing and gets the focus"
    );
    cx.simulate_input("the title");
    cx.simulate_keystrokes("enter enter");
    let Some(Command::CreateThread { name, start, .. }) = core.next() else {
        panic!("no post was created");
    };
    assert_eq!(name, "the title");
    assert_eq!(start, ThreadStart::Post("the text".to_owned()));
    cx.simulate_keystrokes("enter");
    assert!(core.next().is_none(), "already on its way");
    let result = Err("offline".to_owned());
    core.send(Update::ThreadCreated { channel, result }, cx);
    cx.simulate_keystrokes("enter");
    assert!(matches!(core.next(), Some(Command::CreateThread { .. })));

    let row = cx.debug_bounds("thread-row-60").unwrap();
    assert!(row.size.width > px(300.), "the whole line can be clicked");
    let row = row.center();
    cx.simulate_click(row, Modifiers::default());
    assert!(matches!(core.next(), Some(Command::LoadNewest(it)) if it.get() == 60));
}

#[gpui_kit::test]
fn escape_cancels_an_edit(cx: &mut TestAppContext) {
    let (core, cx) = open(cx);
    open_channel(&core, cx);
    cx.simulate_keystrokes("up");
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("enter");
    assert!(core.next().is_none(), "the field is empty again");
    cx.simulate_input("draft");
    cx.simulate_keystrokes("up enter");
    assert!(matches!(core.next(), Some(Command::Send { content, .. }) if content == "draft"));
}

#[gpui_kit::test]
fn asks_before_deleting(cx: &mut TestAppContext) {
    let (core, cx) = open(cx);
    open_channel(&core, cx);
    // Saving an empty text means deleting.
    cx.simulate_keystrokes("up ctrl-a backspace enter");
    assert!(core.next().is_none(), "not before the question");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    assert!(matches!(core.next(), Some(Command::Delete { message, .. }) if message.get() == 52));

    cx.simulate_keystrokes("up ctrl-a backspace enter");
    cx.simulate_keystrokes("shift-tab enter");
    assert!(core.next().is_none(), "Cancel had the focus");
}

#[gpui_kit::test]
fn the_mouse_opens_spoilers_and_replies(cx: &mut TestAppContext) {
    let (core, cx) = open(cx);
    open_channel(&core, cx);
    // The first of the buttons.
    let place = cx.debug_bounds("actions-51").unwrap().origin + point(px(12.), px(12.));
    cx.simulate_mouse_move(place, None, Modifiers::default());
    cx.simulate_click(place, Modifiers::default());
    cx.simulate_input("answer");
    cx.simulate_keystrokes("enter");
    let Some(Command::Send { reply_to, .. }) = core.next() else {
        panic!("nothing was sent");
    };
    assert_eq!(reply_to.map(MessageId::get), Some(51));
}

fn picture(width: u32, height: u32) -> Picture {
    Picture {
        url: "https://media.discordapp.net/attachments/1/2/cat.png".to_owned(),
        width,
        height,
        kind: PictureKind::Still,
    }
}

#[gpui_kit::test]
fn shows_and_opens_pictures(cx: &mut TestAppContext) {
    let (core, cx) = open(cx);
    let channel = open_channel(&core, cx);
    let mut message = message(60, 2);
    message.author.avatar = Some("https://cdn.discordapp.com/avatars/2/a.webp".to_owned());
    message.attachments = vec![Attachment {
        file_name: "cat.png".to_owned(),
        size: 100,
        url: "https://cdn.discordapp.com/attachments/1/2/cat.png".to_owned(),
        description: None,
        picture: Some(picture(1600, 1200)),
        spoiler: true,
    }];
    message.embeds = vec![Embed {
        title: Some("A card".to_owned()),
        description: Some("||secret||".to_owned()),
        fields: vec![EmbedField {
            name: "Name".to_owned(),
            value: "Value".to_owned(),
            inline: true,
        }],
        thumbnail: Some(picture(10, 10)),
        ..Embed::default()
    }];
    core.send(Update::Event(Event::MessageCreated(Box::new(message))), cx);
    let mut wanted = Vec::new();
    while let Some(Command::LoadPicture(id)) = core.next() {
        wanted.push(id);
    }
    assert_eq!(wanted.len(), 2, "not the covered one: {wanted:?}");

    let place = cx.debug_bounds("file-0").unwrap().center();
    cx.simulate_click(place, Modifiers::default());
    let Some(Command::LoadPicture(id)) = core.next() else {
        panic!("the picture was not requested");
    };
    let scale = id.width as f32 / 400.;
    assert_eq!(id.height as f32, 300. * scale);
    // Too many requests: it is asked for again.
    let result = Err(PictureError::Dropped);
    core.send(Update::Picture { id, result }, cx);
    let Some(Command::LoadPicture(id)) = core.next() else {
        panic!("the picture was given up");
    };
    let result = Ok(Bitmap {
        width: 4,
        height: 3,
        pixels: vec![0; 48],
    });
    core.send(Update::Picture { id, result }, cx);
    assert!(core.next().is_none());

    // A larger one opens over the window, and Escape closes it.
    cx.simulate_click(place, Modifiers::default());
    cx.run_until_parked();
    assert!(
        matches!(core.next(), Some(Command::LoadPicture(id)) if id.width as f32 > 400. * scale)
    );
    cx.simulate_keystrokes("escape");
    cx.simulate_input("text");
    cx.simulate_keystrokes("enter");
    assert!(matches!(core.next(), Some(Command::Send { channel: it, .. }) if it == channel));
}

#[gpui_kit::test]
fn sends_pasted_files(cx: &mut TestAppContext) {
    let (core, cx) = open(cx);
    open_channel(&core, cx);
    let mut paste = |size: usize| {
        let image = Image::from_bytes(ImageFormat::Png, vec![0; size]);
        cx.write_to_clipboard(ClipboardItem::new_image(&image));
        cx.simulate_keystrokes("ctrl-v");
        cx.run_until_parked();
    };
    paste(100);
    paste(2000);
    cx.simulate_keystrokes("enter");
    let Some(Command::Send { files, content, .. }) = core.next() else {
        panic!("nothing was sent");
    };
    assert_eq!(content, "");
    assert_eq!(files.len(), 1, "the other one is over the limit");
    assert_eq!(
        (files[0].name.as_str(), files[0].size),
        ("picture.png", 100)
    );
    cx.simulate_keystrokes("enter");
    assert!(core.next().is_none(), "the files are gone");

    // Windows gives pictures as bitmap files.
    let mut bitmap = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(8, 4)
        .write_to(&mut bitmap, image::ImageFormat::Bmp)
        .unwrap();
    let picture = Image::from_bytes(ImageFormat::Bmp, bitmap.into_inner());
    cx.write_to_clipboard(ClipboardItem::new_image(&picture));
    cx.simulate_keystrokes("ctrl-v");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    let Some(Command::Send { files, .. }) = core.next() else {
        panic!("the bitmap was not sent");
    };
    assert_eq!(files[0].name, "picture.png");
}

#[gpui_kit::test]
fn reacts_and_writes_emoji(cx: &mut TestAppContext) {
    let (core, cx) = open(cx);
    let channel = open_channel(&core, cx);
    let message = MessageId::new(51).unwrap();
    let fire = Emoji::Unicode("🔥".to_owned());
    let reacted = |by_me| {
        Update::Event(Event::ReactionAdded {
            channel,
            message,
            emoji: Emoji::Unicode("🔥".to_owned()),
            by_me,
        })
    };
    core.send(reacted(false), cx);
    let chip = |cx: &mut VisualTestContext| {
        let place = cx.debug_bounds("reaction-51-0").unwrap().center();
        cx.simulate_click(place, Modifiers::default());
    };
    chip(cx);
    let Some(Command::React { emoji, add, .. }) = core.next() else {
        panic!("no reaction");
    };
    assert_eq!((emoji, add), (fire.clone(), true));
    core.send(reacted(true), cx);
    chip(cx);
    assert!(matches!(
        core.next(),
        Some(Command::React { add: false, .. })
    ));

    // From the list, with the second of the buttons.
    let bounds = cx.debug_bounds("actions-52").unwrap();
    let place = point(bounds.origin.x + px(70.), bounds.center().y);
    cx.simulate_mouse_move(place, None, Modifiers::default());
    cx.simulate_click(place, Modifiers::default());
    cx.simulate_input("crab");
    cx.simulate_keystrokes("enter");
    let Some(Command::React { emoji, message, .. }) = core.next() else {
        panic!("nothing was chosen");
    };
    assert_eq!(
        (emoji, message.get()),
        (Emoji::Unicode("🦀".to_owned()), 52)
    );

    // The field has the focus again.
    cx.simulate_input("ok");
    assert!(matches!(core.next_of_all(), Some(Command::Typing(it)) if it == channel));
    cx.simulate_input("!");
    assert!(core.next_of_all().is_none(), "not for every letter");
    cx.simulate_keystrokes("enter");
    assert!(matches!(core.next(), Some(Command::Send { content, .. }) if content == "ok!"));
}

#[gpui_kit::test]
fn shows_who_is_writing(cx: &mut TestAppContext) {
    let (core, cx) = open(cx);
    let channel = open_channel(&core, cx);
    let typing = |user: u64, name: &str| {
        Update::Event(Event::Typing {
            channel,
            user: UserId::new(user).unwrap(),
            name: name.to_owned(),
        })
    };
    assert!(cx.debug_bounds("typing").is_none());
    core.send(typing(2, "Anna"), cx);
    assert!(cx.debug_bounds("typing").is_some());
    core.send(
        Update::Event(Event::MessageCreated(Box::new(message(60, 2)))),
        cx,
    );
    assert!(cx.debug_bounds("typing").is_none(), "the message is here");

    core.send(typing(3, "Boris"), cx);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(11));
    cx.run_until_parked();
    assert!(cx.debug_bounds("typing").is_none(), "gave up");
}
