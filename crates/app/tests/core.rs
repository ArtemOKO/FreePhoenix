//! The core with everything except the window, against the fake Discord.

// Clippy lets only the test functions themselves use these, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{path::Path, sync::Arc, time::Duration};

use freephoenix_api::{
    Files,
    mock::{self, MockDiscord},
};
use freephoenix_app::core::{Core, Options};
use freephoenix_auth::{BotSignIn, MemoryStore, SecretToken, TokenStore};
use freephoenix_model::{ChannelId, Connection, Event, Upload, UploadSource};
use freephoenix_store::{State, Timeline};
use freephoenix_ui::{Bridge, Command, PictureError, PictureId, Update};
use tokio::time::timeout;

const CHANNEL: u64 = 20;

fn channel() -> ChannelId {
    ChannelId::new(CHANNEL).unwrap()
}

async fn server() -> MockDiscord {
    let server = MockDiscord::start().await.unwrap();
    server.add_guild(mock::guild(
        10,
        "Test server",
        vec![mock::channel(CHANNEL, 0, "general", 0, None)],
    ));
    let anna = mock::person(2, "anna", "Anna");
    server.add_history(CHANNEL, &anna, (0..80).map(|index| format!("old {index}")));
    server
}

fn start(server: &MockDiscord, tokens: &Arc<MemoryStore>, directory: &Path) -> (Core, Bridge) {
    Core::start(Options {
        sign_in: BotSignIn {
            endpoints: server.endpoints(),
        },
        tokens: tokens.clone(),
        cache_directory: directory.to_owned(),
        files: Files::new(&server.endpoints()),
    })
    .unwrap()
}

fn sign_in(bridge: &Bridge, token: &str, remember: bool) {
    let token = SecretToken::new(token.to_owned()).unwrap();
    bridge
        .commands
        .try_send(Command::SignIn { token, remember })
        .unwrap();
}

async fn wait_for<T>(bridge: &Bridge, mut pick: impl FnMut(Update) -> Option<T>) -> T {
    timeout(Duration::from_secs(20), async {
        loop {
            if let Some(found) = pick(bridge.updates.recv().await.unwrap()) {
                return found;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no such update in time"))
}

async fn wait_for_guild(bridge: &Bridge) {
    wait_for(bridge, |update| {
        matches!(update, Update::Event(Event::GuildAvailable(_))).then_some(())
    })
    .await;
}

async fn signed_out_reason(bridge: &Bridge) -> Option<String> {
    wait_for(bridge, |update| match update {
        Update::SignedOut { reason } => Some(reason),
        _ => None,
    })
    .await
}

#[tokio::test]
async fn signs_in_loads_and_sends() {
    let (server, directory) = (server().await, tempfile::tempdir().unwrap());
    let tokens = Arc::new(MemoryStore::default());
    let (core, bridge) = start(&server, &tokens, directory.path());
    assert_eq!(signed_out_reason(&bridge).await, None);

    sign_in(&bridge, mock::TOKEN, true);
    wait_for_guild(&bridge).await;

    let mut timeline = Timeline::default();
    timeline.start_loading_newest();
    let send = |command| bridge.commands.try_send(command).unwrap();
    send(Command::LoadNewest(channel()));
    let page = wait_for(&bridge, |update| match update {
        Update::Newest { result, .. } => Some(result.unwrap()),
        _ => None,
    })
    .await;
    assert!(page.has_older);
    assert_eq!(page.messages.last().unwrap().content, "old 79");
    timeline.newest_loaded(page.messages, page.has_older);

    send(Command::LoadOlder {
        channel: channel(),
        before: timeline.start_loading_older().unwrap(),
    });
    let page = wait_for(&bridge, |update| match update {
        Update::Older { result, .. } => Some(result.unwrap()),
        _ => None,
    })
    .await;
    assert!(!page.has_older);
    assert_eq!(page.messages.len(), 30);

    let (pending, _) = timeline.add_pending("hello".to_owned(), None, Vec::new());
    send(Command::Send {
        channel: channel(),
        pending,
        content: "hello".to_owned(),
        reply_to: None,
        files: Vec::new(),
    });
    let sent = wait_for(&bridge, |update| match update {
        Update::Sent { result, .. } => Some(result.unwrap()),
        _ => None,
    })
    .await;
    assert_eq!(sent.content, "hello");

    send(Command::Edit {
        channel: channel(),
        message: sent.id,
        content: "bye".to_owned(),
    });
    let edited = wait_for(&bridge, |update| match update {
        Update::Edited { message, result } => Some((message, result)),
        _ => None,
    })
    .await;
    assert_eq!(edited, (sent.id, Ok(())));
    let delete = || Command::Delete {
        channel: channel(),
        message: sent.id,
    };
    send(delete());
    wait_for(&bridge, |update| match update {
        Update::Event(Event::MessagesRemoved { messages, .. }) => {
            assert_eq!(messages, [sent.id]);
            Some(())
        }
        _ => None,
    })
    .await;
    send(delete());
    let notice = wait_for(&bridge, |update| match update {
        Update::Notice(text) => Some(text),
        _ => None,
    })
    .await;
    assert!(notice.contains("not deleted"), "{notice}");

    drop(bridge);
    core.wait_until_stopped();
    assert_eq!(tokens.load().unwrap().unwrap().expose(), mock::TOKEN);
}

#[tokio::test]
async fn shows_the_last_run_while_offline_and_reconnects() {
    let (server, directory) = (server().await, tempfile::tempdir().unwrap());
    let tokens = Arc::new(MemoryStore::default());
    {
        let (core, bridge) = start(&server, &tokens, directory.path());
        sign_in(&bridge, mock::TOKEN, true);
        wait_for_guild(&bridge).await;
        bridge
            .commands
            .try_send(Command::LoadNewest(channel()))
            .unwrap();
        wait_for(&bridge, |update| {
            matches!(update, Update::Newest { .. }).then_some(())
        })
        .await;
        drop(bridge);
        core.wait_until_stopped();
    }

    // Nothing listens on this address.
    let endpoints = freephoenix_api::Endpoints {
        rest: Some("127.0.0.1:9".to_owned()),
        gateway: Some("ws://127.0.0.1:9".to_owned()),
        files: Some("127.0.0.1:9".to_owned()),
    };
    let (_core, bridge) = Core::start(Options {
        files: Files::new(&endpoints),
        sign_in: BotSignIn { endpoints },
        tokens: tokens.clone(),
        cache_directory: directory.path().to_owned(),
    })
    .unwrap();
    let state = wait_for(&bridge, |update| match update {
        Update::Restored { me, guilds } => Some(State::restore(me, guilds)),
        _ => None,
    })
    .await;
    assert_eq!(state.guilds()[0].name, "Test server");
    bridge
        .commands
        .try_send(Command::LoadNewest(channel()))
        .unwrap();
    let mut cached = None;
    let mut reconnecting = false;
    wait_for(&bridge, |update| {
        match update {
            Update::Cached { messages, .. } => cached = Some(messages),
            Update::Event(Event::Connection(Connection::Reconnecting)) => reconnecting = true,
            _ => {}
        }
        (cached.is_some() && reconnecting).then_some(())
    })
    .await;
    assert_eq!(cached.unwrap().last().unwrap().content, "old 79");
    assert!(tokens.load().unwrap().is_some(), "the token stays");
}

#[tokio::test]
async fn refused_token_is_forgotten() {
    let (server, directory) = (server().await, tempfile::tempdir().unwrap());
    let tokens = Arc::new(MemoryStore::default());
    tokens
        .save(&SecretToken::new("revoked-token".to_owned()).unwrap())
        .unwrap();
    let (core, bridge) = start(&server, &tokens, directory.path());
    let reason = signed_out_reason(&bridge).await.unwrap();
    assert_eq!(reason, "Discord did not accept the token.");

    sign_in(&bridge, "another-wrong-token", true);
    assert!(signed_out_reason(&bridge).await.is_some());
    drop(bridge);
    core.wait_until_stopped();
    assert!(tokens.load().unwrap().is_none());
}

#[tokio::test]
async fn signing_out_leaves_nothing_behind() {
    let (server, directory) = (server().await, tempfile::tempdir().unwrap());
    let tokens = Arc::new(MemoryStore::default());
    let (core, bridge) = start(&server, &tokens, directory.path());
    sign_in(&bridge, mock::TOKEN, true);
    wait_for_guild(&bridge).await;
    bridge.commands.try_send(Command::SignOut).unwrap();
    assert_eq!(signed_out_reason(&bridge).await, None);
    drop(bridge);
    core.wait_until_stopped();

    assert!(tokens.load().unwrap().is_none());
    let cache = freephoenix_store::Cache::open(directory.path()).unwrap();
    assert!(cache.load().unwrap().is_none());
}

#[tokio::test]
async fn loads_pictures_and_keeps_them_on_the_disk() {
    let (server, directory) = (server().await, tempfile::tempdir().unwrap());
    let url = "https://media.discordapp.net/attachments/1/2/cat.png";
    server.add_file(url, picture(64, 32));
    let load = |name: &str| {
        Command::LoadPicture(PictureId {
            url: name.into(),
            width: 16,
            height: 16,
        })
    };
    let tokens = Arc::new(MemoryStore::default());
    let (core, bridge) = start(&server, &tokens, directory.path());
    let next = async |command| {
        bridge.commands.try_send(command).unwrap();
        wait_for(&bridge, |update| match update {
            Update::Picture { result, .. } => Some(result),
            _ => None,
        })
        .await
    };
    let first = next(load(url)).await.unwrap();
    assert_eq!((first.width, first.height), (16, 8));
    // The signature of the address changed, the picture did not.
    let again = next(load(&format!("{url}?ex=2"))).await.unwrap();
    assert_eq!(again, first);
    let missing = load("https://media.discordapp.net/missing.png");
    assert_eq!(next(missing).await, Err(PictureError::Failed));
    let downloads = |name: &str| {
        let log = server.log();
        log.iter().filter(|line| line.contains(name)).count()
    };
    assert_eq!(downloads("cat.png"), 1);

    bridge.commands.try_send(Command::SignOut).unwrap();
    wait_for(&bridge, |update| {
        matches!(update, Update::SignedOut { .. }).then_some(())
    })
    .await;
    assert!(!directory.path().join("pictures").exists());
    drop(bridge);
    core.wait_until_stopped();
}

#[tokio::test]
async fn gives_up_old_requests_for_pictures() {
    let (server, directory) = (server().await, tempfile::tempdir().unwrap());
    let tokens = Arc::new(MemoryStore::default());
    let (_core, bridge) = start(&server, &tokens, directory.path());
    let count = 300;
    for index in 0..count {
        let id = PictureId {
            url: format!("https://media.discordapp.net/{index}.png").into(),
            width: 16,
            height: 16,
        };
        bridge.commands.try_send(Command::LoadPicture(id)).unwrap();
    }
    // Every request gets an answer, whatever it is.
    let mut answers = 0;
    wait_for(&bridge, |update| {
        answers += usize::from(matches!(update, Update::Picture { .. }));
        (answers == count).then_some(())
    })
    .await;
}

#[tokio::test]
async fn sends_files_from_the_disk() {
    let (server, directory) = (server().await, tempfile::tempdir().unwrap());
    let tokens = Arc::new(MemoryStore::default());
    let (_core, bridge) = start(&server, &tokens, directory.path());
    sign_in(&bridge, mock::TOKEN, false);
    wait_for_guild(&bridge).await;
    let path = directory.path().join("cat.png");
    std::fs::write(&path, picture(64, 32)).unwrap();
    let send = |path: &Path| {
        let files = vec![Upload {
            name: "cat.png".to_owned(),
            size: 0,
            source: UploadSource::File(path.to_owned()),
        }];
        let (pending, _) = Timeline::default().add_pending(String::new(), None, files.clone());
        let command = Command::Send {
            channel: channel(),
            pending,
            content: String::new(),
            reply_to: None,
            files,
        };
        bridge.commands.try_send(command).unwrap();
    };
    let answer = async || {
        wait_for(&bridge, |update| match update {
            Update::Sent { result, .. } => Some(result),
            _ => None,
        })
        .await
    };
    send(&path);
    let message = answer().await.unwrap();
    let picture = message.attachments[0].picture.as_ref().unwrap();
    assert_eq!((picture.width, picture.height), (64, 32));
    send(&directory.path().join("missing"));
    let error = answer().await.unwrap_err();
    assert!(error.contains("cannot read cat.png"), "{error}");
}

fn picture(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(width, height, image::Rgb([9, 9, 9]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}
