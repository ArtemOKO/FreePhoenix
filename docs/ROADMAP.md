# Roadmap

Start here in a new session. A box is ticked only when the item was checked.

**Current stage: 2, on the branch `stage-2-messages`.** Stages 0 and 1 were merged
on 2026-12-16.

## Stage 0: foundation

- [x] Cargo workspace, pinned dependencies, lints
- [x] Empty GPUI window with theme tokens, icon, log file, portable mode
- [x] Window opens on Arch with KDE, Wayland and XWayland, NVIDIA
- [x] Window opens on a real Windows 10 computer (checked by a tester, 2026-12-16)
- [ ] Window opens on a real Windows 11 computer
- [x] CI builds the four release files, installs or unpacks them, opens the window
  with software rendering and removes them
- [x] README in two languages, parity table, measurements

The release workflow ran for the first time with the tag v0.1.0.

## Stage 1: MVP with a bot token

- [x] Sign-in with a bot token, kept in the system keyring (round trip checked on
  Arch with KWallet; CI checks Credential Manager on Windows)
- [x] Servers and channels with permissions, unread marks for this run
- [x] Virtualized message list, history by pages, sending with retry
- [x] Live updates, resuming, reconnecting, showing the last run while offline
- [x] SQLite cache, deleted on sign-out
- [x] Scrolling through 10 000 messages measured
- [x] Everything above with a real bot on Linux (checked by the maintainer)
- [x] The same on a real Windows 10 computer (checked by a tester)
- [x] Release v0.1.0: tagged, the workflow made the draft; the maintainer publishes it

How it fits together: `app::core` runs tokio on its own threads and owns the
connection, the cache and the keyring. It talks to the views through the two
channels of `ui::Bridge`. The views own `store::State` and apply events to it.
`cargo run -p freephoenix --example demo` shows the real window with a fake
Discord (`api::mock`).

Limits to know about:

- Names set for one server show up on new messages but not in the history,
  because Discord does not send them there. Stage 3 loads members.
- Sending again after a timeout can send a message twice: we do not use Discord's
  `enforce_nonce` yet.
- Bots do not get the order of servers, so they are sorted by name.
- twilight does not report a short break when it reconnects at once, so the
  status stays "Online". No events are lost.

## Stage 2: messages

- [x] Markdown, names in mentions, spoilers, links (checked in the demo on Linux)
- [x] Replies, jumping to the original, editing, deleting (the same)
- [x] The two above on Arch (checked by the maintainer, 2026-12-17)
- [x] Pictures, avatars, files and embeds, loaded and decoded off the interface
  thread (checked in the demo on Linux)
- [x] Sending files
- [x] Reactions, emoji of fonts and of the server with a list to choose from,
  stickers, typing indicator (checked in the demo on Linux; choosing a reaction
  from the list only by a test)
- [x] Pictures, files, sending files, reactions, emoji, stickers and typing with a
  real bot on Arch (checked by the maintainer, 2026-12-17)
- [x] Choosing a person, role or channel while writing a mention (checked in the
  demo on Linux)
- [x] Threads and forums: reading, old ones, creating (checked in the demo on Linux)
- [x] Mentions, threads and forums with a real bot on Arch (checked by the maintainer,
  2026-12-17)
- [ ] All of stage 2 on Windows 10
- [x] The demo on Windows Server 2025: CI goes through it with `packaging/windows/demo.ps1`
  and keeps pictures of the screen (`windows-pictures`)
- [ ] Emoji that look like Discord's on every system: bundled Twemoji pictures
  (CC-BY 4.0, needs a notice), never Discord's files. A step of its own
- [x] Memory with pictures: every one is kept twice, so the limit was halved
- [ ] Scrolling measured again with pictures on the graphics card. The last try ended
  with the whole computer stopping, after the card had failed in other programs too

How it fits together: `model::markup` parses a text into blocks and spans without
knowing about the interface, and `ui::rich_text` draws them. Parsing happens for
every visible message in every frame, so it has to stay linear; a test feeds it
hostile texts.

Pictures: the view asks `ui::pictures` in every frame, and what is missing goes to
the core as `Command::LoadPicture`. `app::pictures` looks into the folder
`pictures` of the cache (`media::DiskCache`, up to 256 MB), or downloads with
`api::Files`, and decodes on tokio's blocking threads, six at a time, the newest
request first. Decoded pictures stay in memory up to 32 MB. `api::Files` asks only
Discord's own servers, without the token, and follows no redirects: another site
would learn the user's network address.

Emoji of servers: the text keeps a place of two wide spaces, and the picture is
painted over it (`ui::rich_text`). Who is writing is kept by the view for ten
seconds and never stored; our own writing is reported at most every eight seconds.

Mentions: the field keeps Discord's code, for example `<@123>`, and shows the name
as one piece (`InlineToken` of the component library). The list offers the authors
of the loaded messages at once and asks the server after a short pause.

Threads are channels with `Channel::thread` and live in the list of the server.
Discord sends the active ones with the server; archived ones are asked for when the
list of threads opens, and are kept only in memory. A thread takes its permissions
from its channel. A forum is a channel whose view is that list, and the field
writes a new post there.

Limits to know about:

- Posts cannot get files or tags from here yet. A forum that demands a tag refuses
  new posts with an error.
- Private threads, joining, leaving, renaming and closing threads are not there.
- Under a channel up to five active threads are listed, the others are behind
  "Threads".
- The list offers only the emoji of the open server. Their animations and the ones
  of stickers do not move, and stickers in the Lottie format show only their name.
- Emoji are found by their English names only.
- Reactions do not say who reacted. Stickers cannot be sent yet.
- A click on a reply works only if the original is already loaded.
- Discord sends user names, not display names, with mentions, so a person without
  a name of their own on the server is shown by user name.
- Texts cannot be selected with the mouse yet, only copied from the menu.
- GIFs show their first frame. A click on a video opens it in the browser, and
  files are downloaded by the browser too.
- Uploads show no progress and cannot be cancelled.
- Avatars that people set for one server are not shown.
- A reply always notifies the author of the original.

## Later stages

- **3. Servers:** members, roles, permissions, profiles, pins, moderation, creating
  channels, server and channel settings.
- **4. User sign-in:** direct messages, groups, friends, presence, unread state,
  search, notifications. Off by default, with a warning about the ban risk.
  twilight is for bots only, so this needs our own thin layer.
- **5. Voice:** Opus, device choice, noise suppression, DAVE encryption. The
  `davey` crate implements DAVE in Rust; not tried yet.
- **6. Video and screen sharing:** PipeWire and xdg-desktop-portal on Linux,
  Windows Graphics Capture on Windows.
- **7. Customization:** themes, hotkeys, tray, autostart.

## Known problems

- **GPUI 0.3.0 can crash on exit on Linux with the NVIDIA driver.** Its
  `wgpu-atlas-reclaim` thread is not joined and races with the driver's exit
  handlers: 4 crashes in 50 runs that quit after the first frame. We end the
  process without those handlers (`crates/platform/src/exit.rs`), and 120 runs
  passed. Check again after a GPUI update. Not reported upstream yet.
- GPUI 0.3.0 takes no bold letters out of a variable font on Linux. Adwaita Sans is
  one, so `theme::choose_font` looks for an installed font with a bold file. If
  there is none, bold text looks like the rest.
- GPUI 0.3.0 does not accept a font without the letter "m" as the main one on
  Linux, and Noto Color Emoji has none. Emoji that DejaVu Sans or another text font
  also has, such as the heart, are therefore black and white. Those fonts come with
  many systems, so this needs a change in GPUI.
- GPUI logs two font warnings at start on Linux. They are harmless.
- GPUI 0.3.0 cannot take pictures of its windows on Linux, so the `gpui-kit`
  driver can click and type there but not make screenshots.
