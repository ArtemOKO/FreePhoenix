//! The whole bot connection against the fake Discord. Never the real one.

// Clippy lets only the test functions themselves use these, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use freephoenix_api::{
    ApiError, Files, NewFile, NewMessage, Session, Update, bot,
    mock::{self, MockDiscord},
};
use freephoenix_model::{
    ChannelId, ChannelKind, Connection, Emoji, EmojiId, Event, Guild, Message, MessageId, Reaction,
    ThreadStart,
};
use serde_json::json;
use tokio::time::timeout;

const GUILD: u64 = 10;
const CHANNEL: u64 = 20;

fn channel() -> ChannelId {
    ChannelId::new(CHANNEL).unwrap()
}

fn text(content: impl Into<String>) -> NewMessage {
    NewMessage {
        content: content.into(),
        ..NewMessage::default()
    }
}

async fn server() -> MockDiscord {
    let server = MockDiscord::start().await.unwrap();
    server.add_guild(mock::guild(
        GUILD,
        "Test server",
        vec![mock::channel(CHANNEL, 0, "general", 0, None)],
    ));
    server
}

async fn connect(server: &MockDiscord) -> Session {
    bot::connect(mock::TOKEN, &server.endpoints())
        .await
        .unwrap()
}

/// Skips updates until `pick` returns something.
async fn wait_for<T>(session: &mut Session, mut pick: impl FnMut(Update) -> Option<T>) -> T {
    timeout(Duration::from_secs(20), async {
        loop {
            let update = session.updates.recv().await.expect("the updates ended");
            if let Some(found) = pick(update) {
                return found;
            }
        }
    })
    .await
    .expect("no such update in time")
}

async fn wait_for_guild(session: &mut Session) -> Guild {
    wait_for(session, |update| match update {
        Update::Event(Event::GuildAvailable(guild)) => Some(*guild),
        _ => None,
    })
    .await
}

async fn wait_for_message(session: &mut Session) -> Message {
    wait_for(session, |update| match update {
        Update::Event(Event::MessageCreated(message)) => Some(*message),
        _ => None,
    })
    .await
}

#[tokio::test]
async fn receives_servers_and_new_messages() {
    let server = server().await;
    let mut session = connect(&server).await;
    assert_eq!(session.me.display_name(), "Phoenix Bot");

    assert_eq!(
        session.updates.recv().await,
        Some(Update::Event(Event::Connection(Connection::Online)))
    );
    let guild = wait_for_guild(&mut session).await;
    assert_eq!(guild.name, "Test server");
    assert_eq!(guild.channels[0].name, "general");

    let anna = mock::person(2, "anna", "Anna");
    server.post(CHANNEL, &anna, "Привет 🔥");
    let message = wait_for_message(&mut session).await;
    assert_eq!(message.content, "Привет 🔥");
    assert_eq!(message.author_name(), "Anna");
    assert_eq!(
        message.sent_at_ms as u64,
        message.id.0.created_at_ms(),
        "the time survives the conversion"
    );
}

#[tokio::test]
async fn loads_history_oldest_first_and_page_by_page() {
    let server = server().await;
    let anna = mock::person(2, "anna", "Anna");
    server.add_history(
        CHANNEL,
        &anna,
        (0..120).map(|index| format!("message {index}")),
    );
    let session = connect(&server).await;

    let newest = session.rest.messages(channel(), None, 50).await.unwrap();
    assert_eq!(newest.len(), 50);
    assert_eq!(newest[0].content, "message 70");
    assert_eq!(newest[49].content, "message 119");

    let older = session
        .rest
        .messages(channel(), Some(newest[0].id), 100)
        .await
        .unwrap();
    assert_eq!(older.len(), 70);
    assert_eq!(older[0].content, "message 0");
    assert_eq!(older[69].content, "message 69");
}

#[tokio::test]
async fn sends_messages_and_reports_refusals() {
    let server = server().await;
    let session = connect(&server).await;
    let sent = session
        .rest
        .send_message(channel(), text("hello"))
        .await
        .unwrap();
    assert_eq!(sent.content, "hello");
    assert_eq!(sent.author.id, session.me.id);

    server.fail_sending(true);
    let refused = session.rest.send_message(channel(), text("again"));
    assert_eq!(refused.await, Err(ApiError::Forbidden));
    let too_long = session.rest.send_message(channel(), text("x".repeat(4001)));
    assert!(matches!(too_long.await, Err(ApiError::Refused(_))));
}

#[tokio::test]
async fn replies_edits_and_deletes() {
    let server = server().await;
    let anna = mock::person(2, "anna", "Anna");
    let question = MessageId::new(server.post(CHANNEL, &anna, "a question")).unwrap();
    let session = connect(&server).await;
    let rest = &session.rest;

    let answer = rest
        .send_message(
            channel(),
            NewMessage {
                content: "an answer".to_owned(),
                reply_to: Some(question),
                files: Vec::new(),
            },
        )
        .await
        .unwrap();
    let reply = answer.reply_to.unwrap();
    assert_eq!(reply.message, question);
    let preview = reply.preview.unwrap();
    assert_eq!(preview.author_name, "Anna");
    assert_eq!(preview.content, "a question");

    let edited = rest
        .edit_message(channel(), answer.id, "a better answer".to_owned())
        .await
        .unwrap();
    assert_eq!(edited.content, "a better answer");
    assert!(edited.edited);
    let other = rest.edit_message(channel(), question, "mine now".to_owned());
    assert_eq!(other.await, Err(ApiError::Forbidden));

    rest.delete_message(channel(), answer.id).await.unwrap();
    let again = rest.delete_message(channel(), answer.id).await;
    assert!(matches!(again, Err(ApiError::Refused(_))), "{again:?}");
    let left = rest.messages(channel(), None, 50).await.unwrap();
    assert_eq!(left.len(), 1);
}

#[tokio::test]
async fn keeps_who_is_mentioned() {
    let server = server().await;
    let mut session = connect(&server).await;
    wait_for_guild(&mut session).await;
    let anna = mock::person(2, "anna", "Anna");
    server.post_with(CHANNEL, &anna, "<@3> <@&5>", |message| {
        let mut boris = mock::person(3, "boris", "Boris");
        boris["public_flags"] = json!(0);
        boris["member"] = json!({
            "nick": "Бо", "roles": [], "joined_at": null,
            "deaf": false, "mute": false, "flags": 0,
        });
        message["mentions"] = json!([boris]);
        message["mention_roles"] = json!(["5"]);
        mock::make_reply(message, 77, None);
    });
    let message = wait_for_message(&mut session).await;
    assert_eq!(message.mentions[0].nick.as_deref(), Some("Бо"));
    assert_eq!(message.mentioned_roles[0].get(), 5);
    assert!(!message.mentions_everyone);
    assert_eq!(message.reply_to.unwrap().preview, None, "it was deleted");
}

#[tokio::test]
async fn resumes_without_losing_messages() {
    let server = server().await;
    let mut session = connect(&server).await;
    wait_for_guild(&mut session).await;

    server.drop_connections();
    let anna = mock::person(2, "anna", "Anna");
    server.post(CHANNEL, &anna, "written while offline");

    let message = wait_for_message(&mut session).await;
    assert_eq!(message.content, "written while offline");
    assert_eq!(server.log(), ["GET me", "identify", "resume"]);
}

#[tokio::test]
async fn reports_an_outage_and_comes_back() {
    let server = server().await;
    let mut session = connect(&server).await;
    wait_for_guild(&mut session).await;

    server.set_offline(true);
    for expected in [Connection::Reconnecting, Connection::Online] {
        wait_for(&mut session, |update| {
            (update == Update::Event(Event::Connection(expected))).then_some(())
        })
        .await;
        server.set_offline(false);
    }
    let anna = mock::person(2, "anna", "Anna");
    server.post(CHANNEL, &anna, "back");
    assert_eq!(wait_for_message(&mut session).await.content, "back");
}

#[tokio::test]
async fn starts_a_new_session_when_the_old_one_is_gone() {
    let server = server().await;
    let mut session = connect(&server).await;
    wait_for_guild(&mut session).await;

    server.refuse_resume();
    server.drop_connections();
    wait_for(&mut session, |update| {
        matches!(update, Update::Event(Event::SessionStarted { .. })).then_some(())
    })
    .await;
    wait_for_guild(&mut session).await;
}

#[tokio::test]
async fn continues_without_the_message_content_intent() {
    let server = server().await;
    server.deny_message_content();
    let mut session = connect(&server).await;
    wait_for(&mut session, |update| {
        (update == Update::MessageContentDenied).then_some(())
    })
    .await;
    wait_for_guild(&mut session).await;
}

#[tokio::test]
async fn refuses_a_wrong_token() {
    let server = server().await;
    let result = bot::connect("wrong-token", &server.endpoints()).await;
    assert_eq!(result.err(), Some(ApiError::Unauthorized));
}

#[tokio::test]
async fn reports_a_missing_network() {
    let endpoints = {
        let server = server().await;
        server.endpoints()
    };
    // Dropping the server closed its port.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let result = bot::connect(mock::TOKEN, &endpoints).await;
    assert_eq!(result.err(), Some(ApiError::Network));
}

#[tokio::test]
async fn follows_changes_of_channels_and_servers() {
    let server = server().await;
    let mut session = connect(&server).await;
    wait_for_guild(&mut session).await;

    let mut renamed = mock::channel(CHANNEL, 0, "renamed", 3, None);
    renamed["guild_id"] = json!(GUILD.to_string());
    server.dispatch("CHANNEL_UPDATE", renamed);
    let changed = wait_for(&mut session, |update| match update {
        Update::Event(Event::ChannelChanged(channel)) => Some(channel),
        _ => None,
    })
    .await;
    assert_eq!((changed.name.as_str(), changed.position), ("renamed", 3));

    // An outage is not the same as being removed.
    server.dispatch("GUILD_DELETE", json!({ "id": "10", "unavailable": true }));
    server.dispatch("GUILD_DELETE", json!({ "id": "10" }));
    let removed = wait_for(&mut session, |update| match update {
        Update::Event(Event::GuildRemoved(guild)) => Some(guild),
        _ => None,
    })
    .await;
    assert_eq!(removed.get(), GUILD);
    assert!(session.updates.is_empty());
}

#[tokio::test]
async fn sends_files_and_downloads_them_as_pictures() {
    let server = server().await;
    let session = connect(&server).await;
    let file = |name: &str, bytes: &[u8]| NewFile {
        name: name.to_owned(),
        bytes: bytes.to_vec(),
    };
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend([0, 0, 1, 0, 0, 0, 0, 128]);
    let message = session
        .rest
        .send_message(
            channel(),
            NewMessage {
                files: vec![file("мой кот.png", &png), file("notes.txt", b"hello")],
                ..NewMessage::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(message.content, "");
    let [cat, notes] = &message.attachments[..] else {
        panic!("{:?}", message.attachments);
    };
    assert_eq!(cat.file_name, "мой кот.png");
    assert_eq!((notes.file_name.as_str(), notes.size), ("notes.txt", 5));
    assert_eq!(notes.picture, None);
    let picture = cat.picture.as_ref().unwrap();
    assert_eq!((picture.width, picture.height), (256, 128));

    let files = Files::new(&server.endpoints());
    let bytes = files.picture(&picture.url, 100, 50).await.unwrap();
    assert_eq!(bytes, png);
    let last = server.log().pop().unwrap();
    assert!(last.starts_with("GET file media.discordapp.net/attachments/"));
    assert!(last.ends_with("hm=3&&format=webp&width=100&height=50"));

    let missing = files.picture("https://cdn.discordapp.com/icons/1/a.webp", 9, 9);
    assert!(matches!(missing.await, Err(ApiError::Refused(_))));
    let other_site = files.picture("https://example.com/a.png", 9, 9);
    assert!(matches!(other_site.await, Err(ApiError::Refused(_))));
}

#[tokio::test]
async fn understands_embeds_and_avatars() {
    let server = server().await;
    let mut session = connect(&server).await;
    wait_for_guild(&mut session).await;
    let mut anna = mock::person(2, "anna", "Anna");
    anna["avatar"] = json!("a_b0e09d6697b11e9c79a89e5e3756ddee");
    let proxy = "https://images-ext-1.discordapp.net/external/x/https/example.com/a.png";
    server.post_with(CHANNEL, &anna, "", |message| {
        message["embeds"] = json!([
            {
                "type": "rich", "title": "Title", "color": 0xff0000,
                "url": "javascript:alert(1)",
                "image": { "url": "https://example.com/a.png", "proxy_url": proxy,
                           "width": 30, "height": 20 },
                "author": { "name": "Author", "url": "https://example.com",
                            "icon_url": "https://example.com/i.png" },
                "fields": [{ "name": "Name", "value": "Value", "inline": true }],
            },
            {
                "type": "image", "url": "https://example.com/a.png",
                "thumbnail": { "url": "https://example.com/a.png", "proxy_url": proxy,
                               "width": 30, "height": 20 },
            },
        ]);
    });
    let message = wait_for_message(&mut session).await;
    assert_eq!(
        message.author.avatar.as_deref(),
        Some("https://cdn.discordapp.com/avatars/2/a_b0e09d6697b11e9c79a89e5e3756ddee.webp")
    );
    let [card, picture] = &message.embeds[..] else {
        panic!("{:?}", message.embeds);
    };
    assert_eq!(card.url, None, "not a web address");
    assert_eq!(card.picture.as_ref().unwrap().url, proxy);
    let author = card.author.as_ref().unwrap();
    assert_eq!(author.icon, None, "the other site would see the user");
    assert!(card.fields[0].inline);
    assert!(picture.is_picture && picture.picture.is_some());
}

#[tokio::test]
async fn reacts_and_sees_who_is_writing() {
    let server = server().await;
    let mut session = connect(&server).await;
    wait_for_guild(&mut session).await;
    let anna = mock::person(2, "anna", "Anna");
    server.post(CHANNEL, &anna, "hi");
    let id = wait_for_message(&mut session).await.id;
    let fire = Emoji::Custom {
        id: EmojiId::new(77).unwrap(),
        name: "fire".to_owned(),
        animated: false,
    };
    let heart = Emoji::Unicode("❤️".to_owned());
    for emoji in [&fire, &heart] {
        for add in [true, false] {
            let request = session.rest.react(channel(), id, emoji.clone(), add);
            request.await.unwrap();
            let seen = wait_for(&mut session, |update| match update {
                Update::Event(Event::ReactionAdded { emoji, by_me, .. }) => {
                    Some((emoji, by_me, true))
                }
                Update::Event(Event::ReactionRemoved { emoji, by_me, .. }) => {
                    Some((emoji, by_me, false))
                }
                _ => None,
            })
            .await;
            assert_eq!(seen, (emoji.clone(), true, add));
        }
    }
    server.react(CHANNEL, id.get(), 2, &mock::emoji("❤️", None), true);
    let message = &session.rest.messages(channel(), None, 1).await.unwrap()[0];
    let expected = Reaction {
        emoji: heart,
        count: 1,
        by_me: false,
    };
    assert_eq!(message.reactions, [expected]);

    server.type_in(CHANNEL, &mock::bot());
    server.type_in(CHANNEL, &anna);
    let name = wait_for(&mut session, |update| match update {
        Update::Event(Event::Typing { name, .. }) => Some(name),
        _ => None,
    })
    .await;
    assert_eq!(name, "Anna", "not the account itself");
    session.rest.start_typing(channel()).await.unwrap();
    assert!(server.log().contains(&format!("POST typing {CHANNEL}")));
}

#[tokio::test]
async fn keeps_stickers_and_usable_emoji() {
    let server = MockDiscord::start().await.unwrap();
    let mut guild = mock::guild(
        GUILD,
        "Emoji",
        vec![mock::channel(CHANNEL, 0, "a", 0, None)],
    );
    guild["emojis"] = json!([
        { "id": "1", "name": "fire", "available": true, "animated": true },
        { "id": "2", "name": "lost", "available": false },
        { "id": "3", "name": "secret", "available": true, "roles": ["5"] },
    ]);
    server.add_guild(guild);
    let mut session = connect(&server).await;
    let guild = wait_for_guild(&mut session).await;
    let names: Vec<_> = guild.emojis.iter().map(ToString::to_string).collect();
    assert_eq!(names, ["<a:fire:1>"]);
    let anna = mock::person(2, "anna", "Anna");
    server.post_with(CHANNEL, &anna, "", |message| {
        message["sticker_items"] = json!([
            { "id": "7", "name": "Wave", "format_type": 1 },
            { "id": "8", "name": "Dance", "format_type": 3 },
        ]);
    });
    let stickers = wait_for_message(&mut session).await.stickers;
    let url = "https://cdn.discordapp.com/stickers/7.png";
    assert_eq!(stickers[0].picture.as_deref(), Some(url));
    assert_eq!(
        (stickers[1].name.as_str(), &stickers[1].picture),
        ("Dance", &None)
    );
}

#[tokio::test]
async fn opens_threads_and_finds_people() {
    const FORUM: u64 = 12;
    let server = MockDiscord::start().await.unwrap();
    let mut guild = mock::guild(
        GUILD,
        "Threads",
        vec![
            mock::channel(CHANNEL, 0, "a", 0, None),
            mock::channel(FORUM, 15, "forum", 1, None),
        ],
    );
    guild["threads"] = json!([mock::thread(20, CHANNEL, "old")]);
    server.add_guild(guild);
    let mut session = connect(&server).await;
    let guild = wait_for_guild(&mut session).await;
    assert_eq!(guild.channels[1].kind, ChannelKind::Forum);
    let old = &guild.channels[2];
    assert_eq!(
        (old.kind, old.parent),
        (ChannelKind::Thread, Some(channel()))
    );
    assert!(old.thread.is_some());

    // A thread from a message has the identifier of the message.
    let anna = mock::person(2, "anna", "Anna");
    server.post(CHANNEL, &anna, "let us discuss it");
    let message = wait_for_message(&mut session).await.id;
    let start = ThreadStart::Message(message);
    let request = session
        .rest
        .create_thread(channel(), "talk".to_owned(), start);
    let thread = request.await.unwrap();
    assert_eq!(
        (thread.id.get(), thread.name.as_str()),
        (message.get(), "talk")
    );
    let seen = wait_for(&mut session, |update| match update {
        Update::Event(Event::ChannelChanged(channel)) => Some(channel),
        _ => None,
    })
    .await;
    assert_eq!(seen, thread);

    let forum = ChannelId::new(FORUM).unwrap();
    let start = ThreadStart::Post("the text".to_owned());
    let request = session.rest.create_thread(forum, "post".to_owned(), start);
    let post = request.await.unwrap();
    assert_eq!(post.parent, Some(forum));
    let text = wait_for_message(&mut session).await;
    assert_eq!((text.channel, text.content.as_str()), (post.id, "the text"));

    for index in (1..=60_u64).rev() {
        server.add_archived_thread(mock::thread(index << 32, FORUM, &index.to_string()));
    }
    let first = session.rest.archived_threads(forum, None).await.unwrap();
    assert_eq!((first.threads.len(), first.has_more), (50, true));
    let last = first.threads[49].thread.as_ref().unwrap();
    assert!(last.archived);
    let request = session
        .rest
        .archived_threads(forum, Some(last.archived_at_ms));
    let rest = request.await.unwrap();
    assert_eq!(
        (rest.threads[0].name.as_str(), rest.has_more),
        ("10", false)
    );

    server.add_member(&anna, Some("Аня"));
    let request = session.rest.find_members(guild.id, "ан".to_owned());
    let found = request.await.unwrap();
    assert_eq!(found[0].display_name(), "Аня");

    server.dispatch(
        "THREAD_DELETE",
        json!({ "id": "20", "guild_id": "1", "parent_id": CHANNEL.to_string(), "type": 11 }),
    );
    let gone = wait_for(&mut session, |update| match update {
        Update::Event(Event::ChannelRemoved { channel, .. }) => Some(channel),
        _ => None,
    })
    .await;
    assert_eq!(gone.get(), 20);
}
