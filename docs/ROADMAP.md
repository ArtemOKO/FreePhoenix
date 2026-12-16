# Roadmap

Start here in a new session. A box is ticked only when the item was checked.

**Current stage: 0, waiting for the maintainer's review.**

## Stage 0: foundation

- [x] Cargo workspace, pinned dependencies, lints
- [x] Empty GPUI window with theme tokens, icon, log file, portable mode
- [x] Window opens on Arch with KDE, Wayland and XWayland, NVIDIA
- [x] Window opens on a real Windows 10 computer (checked by a tester, 2026-12-16)
- [ ] Window opens on a real Windows 11 computer
- [x] CI builds the four release files, installs or unpacks them, opens the window
  with software rendering and removes them
- [x] README in two languages, parity table, measurements

The release workflow itself runs for the first time with the first tag.

## Stage 1: MVP with a bot token

Servers, channels, a virtualized message list with history, sending, live
updates. Ends with release v0.1.0.

Known before starting:

- twilight 0.18.0 needs a running tokio context to create its HTTP client, and a
  rustls crypto provider installed by hand (`ring`), or it panics.
- Planned versions, not added until used: tokio 1.54, twilight 0.18,
  rusqlite 0.44 (bundled SQLite), keyring 4.2, wiremock 0.6.
- Check keyring on both systems first; it was not tried in stage 0.

## Later stages

- **2. Messages:** markdown, replies, editing, deleting, reactions, emoji,
  stickers, attachments, embeds, mentions, threads, forums, typing.
- **3. Servers:** members, roles, permissions, profiles, pins, moderation, server
  and channel settings.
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
- GPUI logs two font warnings at start on Linux. They are harmless.
