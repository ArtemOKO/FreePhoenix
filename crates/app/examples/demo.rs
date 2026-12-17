//! The real window and core with a fake Discord, for looking at the interface
//! without an account:
//!
//! ```sh
//! cargo run -p freephoenix --example demo
//! ```
//!
//! Nothing is stored and nothing goes to the network. With `-- --sign-in` it
//! starts with the sign-in form; the token is `mock-token-for-tests`.

use std::{env, error::Error, io::Cursor, sync::Arc, time::Duration, time::Instant};

use freephoenix_api::{
    Files,
    mock::{self, MockDiscord},
};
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
const PICTURES: u64 = 105;
const EMOJI: u64 = 106;
const FORUM: u64 = 104;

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
        files: Files::new(&server.endpoints()),
    })?;

    let server = Arc::new(server);
    runtime.spawn(chat(server.clone()));
    let success = window::run(bridge, started, false);
    core.wait_until_stopped();
    directory.close()?;
    Ok(exit_without_handlers(success))
}

const ANNA_AVATAR: &str = "a0e09d6697b11e9c79a89e5e3756ddee";
const ICON: &str = "b0e09d6697b11e9c79a89e5e3756ddee";

fn anna() -> Value {
    let mut anna = mock::person(2, "anna", "Anna");
    anna["avatar"] = json!(ANNA_AVATAR);
    anna
}

/// A PNG file with stripes and a gradient.
fn picture(width: u32, height: u32, blue: u8) -> Vec<u8> {
    let image = image::RgbImage::from_fn(width, height, |x, y| {
        let shade = |at: u32, side: u32| (at * 255 / side.max(1)) as u8;
        let stripe = if (x + y) / 24 % 2 == 0 {
            blue
        } else {
            blue / 2
        };
        image::Rgb([shade(x, width), shade(y, height), stripe])
    });
    let mut bytes = Cursor::new(Vec::new());
    if let Err(error) = image.write_to(&mut bytes, image::ImageFormat::Png) {
        eprintln!("cannot make a picture: {error}");
    }
    bytes.into_inner()
}

/// A message with files: name, content, and the kind that Discord reports.
fn post_files(server: &MockDiscord, text: &str, files: Vec<(&str, Vec<u8>, &str)>) {
    server.post_with(PICTURES, &anna(), text, |message| {
        let list = files.into_iter().zip(1..).map(|((name, bytes, kind), id)| {
            let path = format!("attachments/{PICTURES}/{}/{id}/{name}", message["id"]);
            let path = path.replace('"', "");
            let mut file = mock::attachment(id, &path, name, bytes.len(), mock::png_size(&bytes));
            file["content_type"] = json!(kind);
            server.add_file(&format!("https://media.discordapp.net/{path}"), bytes);
            file
        });
        message["attachments"] = list.collect();
    });
}

fn fill_pictures(server: &MockDiscord) {
    let cdn = "https://cdn.discordapp.com";
    server.add_file(
        &format!("{cdn}/avatars/2/{ANNA_AVATAR}.webp"),
        picture(128, 128, 200),
    );
    server.add_file(&format!("{cdn}/icons/1/{ICON}.webp"), picture(128, 128, 90));
    post_files(
        server,
        "Large, tall and tiny",
        vec![
            ("large.png", picture(2400, 1200, 220), "image/png"),
            ("tall.png", picture(200, 900, 120), "image/png"),
            ("tiny.png", picture(40, 30, 250), "image/png"),
        ],
    );
    post_files(
        server,
        "Under a spoiler, animated, a video and a file",
        vec![
            ("SPOILER_secret.png", picture(300, 200, 10), "image/png"),
            ("moving.gif", picture(300, 200, 160), "image/gif"),
            ("film.mp4", picture(320, 180, 60), "video/mp4"),
            ("notes.txt", b"hello".to_vec(), "text/plain"),
        ],
    );
    server.post_with(PICTURES, &boris(), "Нет на сервере", |message| {
        message["attachments"] = json!([mock::attachment(
            9,
            "attachments/1/2/gone.png",
            "gone.png",
            9,
            Some((300, 80))
        )]);
    });
    let proxy = "https://images-ext-1.discordapp.net/external/demo/https/example.com/a.png";
    server.add_file(proxy, picture(1200, 630, 180));
    server.post_with(
        PICTURES,
        &boris(),
        "https://example.com/article",
        |message| {
            message["embeds"] = json!([{
                "type": "article",
                "url": "https://example.com/article",
                "provider": { "name": "Example" },
                "title": "An article about **phoenixes**",
                "description": "They live long.",
                "color": 0x3498db,
                "thumbnail": { "url": "https://example.com/a.png", "proxy_url": proxy,
                               "width": 1200, "height": 630 },
            }]);
        },
    );
    server.post_with(PICTURES, &boris(), "", |message| {
        message["embeds"] = json!([{
            "type": "rich",
            "title": "Отчёт бота",
            "description": "С *разметкой*, `кодом` и ||спойлером||\n- пункт",
            "color": 0x2ecc71,
            "author": { "name": "Build bot", "icon_url": proxy, "proxy_icon_url": proxy },
            "thumbnail": { "url": proxy, "proxy_url": proxy, "width": 1200, "height": 630 },
            "fields": [
                { "name": "Linux", "value": "**passed**", "inline": true },
                { "name": "Windows", "value": "**passed**", "inline": true },
                { "name": "Notes", "value": "One field on a line of its own", "inline": false },
            ],
            "footer": { "text": "Footer" },
            "timestamp": "2026-01-01T12:00:00.000000+00:00",
        }]);
    });
    server.post_with(PICTURES, &anna(), "https://example.com/a.png", |message| {
        message["embeds"] = json!([{
            "type": "image",
            "url": "https://example.com/a.png",
            "thumbnail": { "url": "https://example.com/a.png", "proxy_url": proxy,
                           "width": 1200, "height": 630 },
        }]);
    });
}

fn fill_emoji(server: &MockDiscord) {
    let cdn = "https://cdn.discordapp.com";
    server.add_file(&format!("{cdn}/emojis/901.webp"), picture(128, 128, 220));
    server.add_file(&format!("{cdn}/emojis/902.webp"), picture(128, 64, 120));
    server.add_file(&format!("{cdn}/stickers/7.png"), picture(320, 320, 40));
    server.post(EMOJI, &anna(), "<:ember:901> <:wide:902> 🔥❤️");
    server.post(
        EMOJI,
        &boris(),
        "В тексте <:ember:901><:ember:901> и **жирном <:wide:902>**, \
         пропавшая <:missing:903>, ||<:ember:901>||\n# Заголовок <:ember:901>\n-# мелко <:ember:901>",
    );
    server.post_with(EMOJI, &anna(), "", |message| {
        message["sticker_items"] = json!([
            { "id": "7", "name": "Wave", "format_type": 1 },
            { "id": "8", "name": "Dance", "format_type": 3 },
        ]);
    });
    let id = server.post(EMOJI, &boris(), "Реакции");
    let ember = mock::emoji("ember", Some(901));
    for (user, emoji) in [(2, &ember), (3, &ember), (3, &mock::emoji("👍", None))] {
        server.react(EMOJI, id, user, emoji, true);
    }
}

fn fill_threads(server: &MockDiscord) {
    server.add_member(&mock::person(4, "anatoly", "Анатолий"), Some("Толя"));
    server.add_member(&anna(), None);
    let question = server.post(RULES, &anna(), "Кто соберёт правила в один список?");
    let mut thread = mock::thread(question, RULES, "Правила списком");
    thread["message_count"] = json!(1);
    server.add_thread(&thread);
    server.post(question, &boris(), "Я могу");
    let posts = [
        "Как собрать клиент на Arch",
        "Идеи для тем",
        "Ошибка при входе",
    ];
    for (index, name) in (1_u64..).zip(posts) {
        let id = 1_300_000_000_000_000_000 + (index << 50);
        let mut post = mock::thread(id, FORUM, name);
        post["message_count"] = json!(1);
        server.add_thread(&post);
        server.post(id, &anna(), &format!("{name}: подробности"));
        server.post(id, &boris(), "Ответ");
    }
    for index in (1_u64..=70).rev() {
        let id = 1_200_000_000_000_000_000 + (index << 45);
        server.add_archived_thread(mock::thread(id, FORUM, &format!("Старая тема {index}")));
    }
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
    let mut guild = mock::guild(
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
            mock::channel(PICTURES, 0, "pictures", 2, Some(100)),
            mock::channel(EMOJI, 0, "emoji", 3, Some(100)),
            mock::channel(FORUM, 15, "forum", 4, Some(100)),
            mock::channel(110, 4, "Voice channels", 1, None),
            mock::channel(111, 2, "Lounge", 0, Some(110)),
        ],
    );
    guild["icon"] = json!(ICON);
    guild["emojis"] = json!([
        { "id": "901", "name": "ember", "available": true },
        { "id": "902", "name": "wide", "available": true },
        { "id": "903", "name": "missing", "available": true },
    ]);
    // Add reactions, attach files and call everyone, besides the usual ones.
    let permissions: u64 = 101_440 | (1 << 17) | (1 << 35) | (1 << 38);
    guild["roles"][0]["permissions"] = json!(permissions.to_string());
    let mut role = guild["roles"][0].clone();
    role["id"] = json!("50");
    role["name"] = json!("Модераторы");
    if let Some(roles) = guild["roles"].as_array_mut() {
        roles.push(role);
    }
    server.add_guild(guild);
    fill_pictures(server);
    fill_emoji(server);
    fill_threads(server);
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
            _ => (EMOJI, anna()),
        };
        server.type_in(channel, &author);
        tokio::time::sleep(Duration::from_secs(2)).await;
        server.post(channel, &author, &format!("Live message {index}"));
    }
}
