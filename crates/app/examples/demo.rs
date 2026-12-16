//! The real window and core with a fake Discord, for looking at the interface
//! without an account:
//!
//! ```sh
//! cargo run -p freephoenix --example demo
//! ```
//!
//! Nothing is stored and nothing goes to the network. With `-- --sign-in` it
//! starts with the sign-in form; the token is `mock-token-for-tests`.

use std::{env, error::Error, sync::Arc, time::Duration, time::Instant};

use freephoenix_api::mock::{self, MockDiscord};
use freephoenix_app::{
    core::{Core, Options},
    window,
};
use freephoenix_auth::{BotSignIn, MemoryStore, SecretToken, TokenStore};
use freephoenix_platform::exit_without_handlers;
use serde_json::{Value, json};

const GENERAL: u64 = 101;
const RULES: u64 = 102;
const RUST: u64 = 103;

const FORMATTING: &str = "**bold** *italic* ***both*** __underline__ ~~strike~~ `code` \
    ||a secret 🔥 spoiler|| and https://example.com/a_b_c, \
    [a masked link](https://example.com/hidden), <#101>, <#999>, <@42>, @everyone, \
    <:fire:123>, <t:1767225600:F>";

const LISTS: &str = "# Heading\n## Smaller\n### Smallest\n-# a small note\n\
    - one **bold** item\n  - an inner item\n1. first\n2. second\n\
    > a quote\n> with `code`\n\
    ```rust\nfn main() {\n    println!(\"Привет\");\n}\n```\nafter the code";

fn main() -> Result<std::process::ExitCode, Box<dyn Error>> {
    let started = Instant::now();
    let runtime = tokio::runtime::Runtime::new()?;
    let server = runtime.block_on(MockDiscord::start())?;
    fill(&server);

    let tokens = MemoryStore::default();
    if !env::args().any(|argument| argument == "--sign-in")
        && let Some(token) = SecretToken::new(mock::TOKEN.to_owned())
    {
        tokens.save(&token)?;
    }
    let directory = tempfile::tempdir()?;
    let (core, bridge) = Core::start(Options {
        sign_in: BotSignIn {
            endpoints: server.endpoints(),
        },
        tokens: Arc::new(tokens),
        cache_directory: directory.path().to_owned(),
    })?;

    let server = Arc::new(server);
    runtime.spawn(chat(server.clone()));
    let success = window::run(bridge, started, false);
    core.wait_until_stopped();
    directory.close()?;
    Ok(exit_without_handlers(success))
}

fn anna() -> Value {
    mock::person(2, "anna", "Anna")
}

fn boris() -> Value {
    mock::person(3, "boris", "Борис")
}

fn fill(server: &MockDiscord) {
    let mut general = mock::channel(GENERAL, 0, "general", 0, Some(100));
    general["topic"] = json!("Everything that has no channel of its own");
    let mut read_only = mock::channel(RULES, 0, "rules", 0, None);
    read_only["permission_overwrites"] =
        json!([{ "id": "1", "type": 0, "allow": "0", "deny": "2048" }]);
    server.add_guild(mock::guild(
        1,
        "FreePhoenix test",
        vec![
            mock::channel(100, 4, "Text channels", 0, None),
            general,
            read_only,
            mock::channel(
                RUST,
                0,
                "a-channel-with-a-very-long-name-that-does-not-fit",
                1,
                Some(100),
            ),
            mock::channel(104, 15, "forum", 2, Some(100)),
            mock::channel(110, 4, "Voice channels", 1, None),
            mock::channel(111, 2, "Lounge", 0, Some(110)),
        ],
    ));
    server.add_guild(mock::guild(
        2,
        "Игры и музыка",
        vec![mock::channel(201, 0, "общий", 0, None)],
    ));

    server.post(RUST, &anna(), FORMATTING);
    server.post(RUST, &anna(), LISTS);
    let question = server.post(RUST, &boris(), "Как тебе **новая** разметка?");
    server.post_with(
        RUST,
        &anna(),
        "Отлично! <@1000>, посмотри",
        |message| {
            let original = mock::message(question, RUST, &boris(), "Как тебе **новая** разметка?");
            mock::make_reply(message, question, Some(original));
            let mut bot = mock::bot();
            bot["public_flags"] = json!(0);
            message["mentions"] = json!([bot]);
        },
    );
    server.post_with(
        RUST,
        &boris(),
        "Ответ на удалённое",
        |message| {
            mock::make_reply(message, 5, None);
        },
    );

    server.add_history(RULES, &anna(), ["Be kind.".to_owned()]);
    for index in 0..60 {
        let texts = [
            format!("Message {index}"),
            "Длинное сообщение, которое не помещается в одну строку: ".to_owned()
                + &"слова, слова, слова, ".repeat(12),
            "Several lines:\n  one\n  two 🔥🦀".to_owned(),
        ];
        server.add_history(GENERAL, &anna(), texts);
        server.add_history(GENERAL, &boris(), ["Ага 👍".to_owned()]);
    }
}

async fn chat(server: Arc<MockDiscord>) {
    let mut index = 0_u64;
    loop {
        index += 1;
        tokio::time::sleep(Duration::from_secs(5)).await;
        let (channel, author) = match index % 3 {
            0 => (RUST, anna()),
            1 => (GENERAL, boris()),
            _ => (201, anna()),
        };
        server.post(channel, &author, &format!("Live message {index}"));
    }
}
