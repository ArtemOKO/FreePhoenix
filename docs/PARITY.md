# Feature parity with Discord

Statuses: **done** (готово), **in progress** (в работе), **planned** (план),
**impossible** (невозможно). A feature is done only after it was checked on that
system. Stages are described in [ROADMAP.md](ROADMAP.md).

## Sign-in

| Feature | Windows | Linux | Note |
| --- | --- | --- | --- |
| Bot token | planned | planned | Stage 1 |
| User token, typed by hand | planned | planned | Stage 4, off by default, breaks Discord's terms |
| QR code or password sign-in | impossible | impossible | Needs the official client's private flow and its captcha |

## Reading and writing

| Feature | Windows | Linux | Note |
| --- | --- | --- | --- |
| Server and channel list | planned | planned | Stage 1 |
| Message history | planned | planned | Stage 1 |
| Sending text | planned | planned | Stage 1 |
| Live updates | planned | planned | Stage 1 |
| Markdown | planned | planned | Stage 2 |
| Replies, editing, deleting | planned | planned | Stage 2 |
| Reactions, emoji, stickers | planned | planned | Stage 2 |
| Attachments and embeds | planned | planned | Stage 2 |
| Mentions and typing indicator | planned | planned | Stage 2 |
| Threads and forums | planned | planned | Stage 2 |

## Servers

| Feature | Windows | Linux | Note |
| --- | --- | --- | --- |
| Members, roles, profiles | planned | planned | Stage 3 |
| Pins and moderation | planned | planned | Stage 3 |
| Server and channel settings | planned | planned | Stage 3 |

## Social

| Feature | Windows | Linux | Note |
| --- | --- | --- | --- |
| Direct messages and groups | planned | planned | Stage 4 |
| Friends and presence | planned | planned | Stage 4 |
| Unread state and search | planned | planned | Stage 4 |
| Notifications | planned | planned | Stage 4 |

## Voice and video

| Feature | Windows | Linux | Note |
| --- | --- | --- | --- |
| Voice channels with DAVE | planned | planned | Stage 5 |
| Noise suppression | planned | planned | Stage 5, our own, not Discord's Krisp |
| Video | planned | planned | Stage 6 |
| Screen sharing | planned | planned | Stage 6: PipeWire on Linux, Windows Graphics Capture on Windows |

## App

| Feature | Windows | Linux | Note |
| --- | --- | --- | --- |
| Main window | in progress | in progress | Opens on Arch. On Windows only seen in CI with software rendering |
| Installer or package | in progress | in progress | Built and tested in CI, waiting for the maintainer's check |
| Portable version | in progress | in progress | Built and tested in CI, waiting for the maintainer's check |
| Themes and customization | planned | planned | Stage 7, theme tokens exist |
| Hotkeys, tray, autostart | planned | planned | Stage 7 |

## Paid and protected

| Feature | Windows | Linux | Note |
| --- | --- | --- | --- |
| Nitro features without Nitro | impossible | impossible | We do not bypass paid limits |
