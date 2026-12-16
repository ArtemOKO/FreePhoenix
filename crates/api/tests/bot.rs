//! The whole bot connection against the fake Discord. Never the real one.

// Clippy lets only the test functions themselves use these, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use freephoenix_api::{
    ApiError, Session, Update, bot,
    mock::{self, MockDiscord},
};
use freephoenix_model::{ChannelId, Connection, Event, Guild, Message, MessageId};
use serde_json::json;
use tokio::time::timeout;

const GUILD: u64 = 10;
const CHANNEL: u64 = 20;

fn channel() -> ChannelId {
    ChannelId::new(CHANNEL).unwrap()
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
        .send_message(channel(), "hello".to_owned(), None)
        .await
        .unwrap();
    assert_eq!(sent.content, "hello");
    assert_eq!(sent.author.id, session.me.id);

    server.fail_sending(true);
    let refused = session
        .rest
        .send_message(channel(), "again".to_owned(), None);
    assert_eq!(refused.await, Err(ApiError::Forbidden));
    let too_long = session.rest.send_message(channel(), "x".repeat(4001), None);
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
        .send_message(channel(), "an answer".to_owned(), Some(question))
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
