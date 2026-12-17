//! Measures scrolling through 10 000 messages in the real window:
//!
//! ```sh
//! cargo run --release -p freephoenix-ui --example scroll
//! ```
//!
//! Turns the wheel once per frame, up to the first message and back, and
//! prints how long the frames took. Keep the window visible. The numbers go to
//! `docs/PERFORMANCE.md`.

use std::{
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use freephoenix_media::Bitmap;
use freephoenix_model::{
    Attachment, Channel, ChannelId, ChannelKind, Embed, Guild, GuildId, Message, MessageId,
    MessageKind, Permissions, Picture, PictureKind, Reply, ReplyPreview, Role, User, UserId,
};
use freephoenix_platform::exit_without_handlers;
use freephoenix_ui::{Bridge, Command, Page, PictureId, Shell, Update};
use gpui_kit::{prelude::*, *};

const MESSAGES: u64 = 10_000;

/// A fast spin of the wheel: about a third of the window per frame.
const STEP: f32 = 240.;

/// Stops the measurement if the first message is never reached.
const MAX_FRAMES: usize = 20_000;

/// Time for the first layout before the measurement starts.
const WARM_UP: Duration = Duration::from_secs(2);

fn main() -> ExitCode {
    let (commands, requests) = async_channel::unbounded();
    let (answers, updates) = async_channel::unbounded();
    let bridge = Bridge { commands, updates };
    // The view asks for older messages when the first row comes near.
    let at_top = Arc::new(AtomicBool::new(false));

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            freephoenix_ui::init(cx);
            let reached = at_top.clone();
            cx.spawn(async move |_| {
                if let Some((me, guild)) = account() {
                    let guilds = vec![guild];
                    let _ = answers.send(Update::Restored { me, guilds }).await;
                }
                while let Ok(request) = requests.recv().await {
                    if let Command::LoadOlder { .. } = request {
                        reached.store(true, Ordering::Relaxed);
                    }
                    if let Command::LoadPicture(id) = &request {
                        let result = Ok(bitmap(id));
                        let id = id.clone();
                        let _ = answers.send(Update::Picture { id, result }).await;
                    }
                    if let Command::LoadNewest(channel) = request {
                        let messages = (1..=MESSAGES).filter_map(message).collect();
                        let page = Page {
                            messages,
                            has_older: true,
                        };
                        let result = Ok(page);
                        let _ = answers.send(Update::Newest { channel, result }).await;
                    }
                }
            })
            .detach();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1280.), px(800.)), cx)),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                let wait = cx.background_executor().timer(WARM_UP);
                window
                    .spawn(cx, async move |cx| {
                        wait.await;
                        let _ = cx.update(|window, _| {
                            turn_wheel(Run::new("up", STEP, MAX_FRAMES, at_top), window);
                        });
                    })
                    .detach();
                cx.new(|cx| Shell::new(bridge, "measurement", window, cx))
            })
            .detach();
        });
    exit_without_handlers(true)
}

struct Run {
    name: &'static str,
    step: f32,
    left: usize,
    at_top: Arc<AtomicBool>,
    last: Instant,
    frames: Vec<Duration>,
}

impl Run {
    fn new(name: &'static str, step: f32, steps: usize, at_top: Arc<AtomicBool>) -> Self {
        Self {
            name,
            step,
            left: steps,
            at_top,
            last: Instant::now(),
            frames: Vec::new(),
        }
    }

    fn report(&mut self) {
        // The first frame includes the wait before the run.
        self.frames.drain(..1.min(self.frames.len()));
        println!("{}: {} frames", self.name, self.frames.len());
        self.frames.sort();
        let at = |part: f64| {
            let index = (self.frames.len().saturating_sub(1) as f64 * part) as usize;
            let frame = self.frames.get(index);
            frame.map_or(0., |time| time.as_secs_f64() * 1000.)
        };
        println!(
            "  median {:.2} ms, 99% {:.2} ms, worst {:.2} ms",
            at(0.5),
            at(0.99),
            at(1.)
        );
        let slow = |limit: u64| {
            let limit = Duration::from_millis(limit);
            self.frames.iter().filter(|time| **time > limit).count()
        };
        println!(
            "  longer than 17 ms: {}, than 34 ms: {}",
            slow(17),
            slow(34)
        );
    }
}

fn turn_wheel(mut run: Run, window: &mut Window) {
    window.on_next_frame(move |window, cx| {
        let now = Instant::now();
        run.frames.push(now - run.last);
        run.last = now;
        let is_up = run.name == "up";
        let at_top = run.at_top.load(Ordering::Relaxed);
        if run.left == 0 || (is_up && at_top) {
            run.report();
            if is_up {
                println!("the first message was reached: {at_top}");
                let steps = run.frames.len();
                turn_wheel(Run::new("down", -STEP, steps, run.at_top), window);
                window.refresh();
            } else {
                cx.quit();
            }
            return;
        }
        run.left -= 1;
        window.dispatch_event(
            PlatformInput::Scroll(ScrollEvent {
                position: point(px(800.), px(400.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(run.step))),
                ..Default::default()
            }),
            cx,
        );
        turn_wheel(run, window);
    });
    window.refresh();
}

/// A picture of the wanted size, with other colors for every address.
fn bitmap(id: &PictureId) -> Bitmap {
    let shade = id
        .url
        .bytes()
        .fold(0_u8, |sum, it| sum.wrapping_mul(31) ^ it);
    let pixel = |index: u32| {
        [
            (index % id.width) as u8,
            shade,
            (index / id.width) as u8,
            255,
        ]
    };
    Bitmap {
        width: id.width,
        height: id.height,
        pixels: (0..id.width * id.height).flat_map(pixel).collect(),
    }
}

fn picture(name: &str, width: u32, height: u32) -> Picture {
    Picture {
        url: format!("https://media.discordapp.net/{name}.png"),
        width,
        height,
        kind: PictureKind::Still,
    }
}

/// Every tenth message has a picture of its own.
fn attachments(index: u64) -> Vec<Attachment> {
    if !index.is_multiple_of(10) {
        return Vec::new();
    }
    vec![Attachment {
        file_name: "picture.png".to_owned(),
        size: 100_000,
        url: String::new(),
        description: None,
        picture: Some(picture(&index.to_string(), 1600, 900)),
        spoiler: false,
    }]
}

/// Every 25th message has a card with a small picture.
fn embeds(index: u64) -> Vec<Embed> {
    if !index.is_multiple_of(25) {
        return Vec::new();
    }
    vec![Embed {
        title: Some("The preview of a link".to_owned()),
        url: Some("https://example.com".to_owned()),
        description: Some("A few **words** about the page.".to_owned()),
        thumbnail: Some(picture(&format!("small-{index}"), 80, 80)),
        ..Embed::default()
    }]
}

fn user(id: u64, name: &str) -> Option<User> {
    Some(User {
        id: UserId::new(id)?,
        name: name.to_owned(),
        global_name: None,
        bot: false,
        avatar: Some(format!("https://cdn.discordapp.com/avatars/{id}/a.webp")),
    })
}

fn account() -> Option<(User, Guild)> {
    let guild = GuildId::new(1)?;
    let channel = Channel {
        id: ChannelId::new(10)?,
        guild,
        kind: ChannelKind::Text,
        name: "measurement".to_owned(),
        topic: None,
        position: 0,
        parent: None,
        overwrites: Vec::new(),
        thread: None,
    };
    let guild = Guild {
        id: guild,
        name: "Measurement".to_owned(),
        owner: UserId::new(2)?,
        icon: None,
        upload_limit: 0,
        roles: vec![Role {
            id: guild.everyone_role(),
            name: "@everyone".to_owned(),
            permissions: Permissions::ALL,
            mentionable: false,
        }],
        channels: vec![channel],
        my_roles: Vec::new(),
        emojis: Vec::new(),
    };
    Some((user(1, "me")?, guild))
}

/// Short and long texts, several people, Cyrillic, emoji, markdown, replies and
/// pictures.
fn message(index: u64) -> Option<Message> {
    let content = match index % 7 {
        0 => format!("Message {index} 🔥"),
        1 => "A sentence of usual length, as people write them in a chat.".to_owned(),
        2 => format!("{index}: ") + &"довольно длинный текст, ".repeat(15),
        3 => "First line\nSecond line\nThird line".to_owned(),
        4 => {
            "**Bold**, *italic*, `code`, ||spoiler||, <@2> and https://example.com/page".to_owned()
        }
        5 => "- one\n- two\n> quote\n```rust\nfn main() {}\n```".to_owned(),
        _ => "ok".to_owned(),
    };
    Some(Message {
        thread: None,
        id: MessageId::new(index)?,
        channel: ChannelId::new(10)?,
        author: user(2 + index / 3 % 4, "person")?,
        nick: None,
        kind: MessageKind::Regular,
        content,
        sent_at_ms: 1_767_225_600_000 + index as i64 * 60_000,
        edited: false,
        attachments: attachments(index),
        stickers: Vec::new(),
        reactions: Vec::new(),
        embeds: embeds(index),
        reply_to: index
            .is_multiple_of(11)
            .then(|| MessageId::new(index - 5))
            .flatten()
            .map(|message| Reply {
                message,
                preview: Some(ReplyPreview {
                    author_name: "person".to_owned(),
                    content: "**The** text that is answered".to_owned(),
                }),
            }),
        mentions: Vec::new(),
        mentioned_roles: Vec::new(),
        mentions_everyone: false,
    })
}
