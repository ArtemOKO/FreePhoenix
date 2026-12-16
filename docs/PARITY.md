# Feature parity with Discord

Statuses: **done** (готово), **in progress** (в работе), **planned** (план),
**impossible** (невозможно). A feature is done only after it was checked on that
system. Stages are described in [ROADMAP.md](ROADMAP.md).

## Sign-in

| Feature | Windows | Linux | Note |
| --- | --- | --- | --- |
| Bot token | in progress | done | Linux checked with a real bot. Windows checked only with a fake Discord in CI |
| User token, typed by hand | planned | planned | Stage 4, off by default, breaks Discord's terms |
| QR code or password sign-in | impossible | impossible | Needs the official client's private flow and its captcha |

## Reading and writing

| Feature | Windows | Linux | Note |
| --- | --- | --- | --- |
| Server and channel list | in progress | done | Linux checked with a real bot. Windows checked only with a fake Discord in CI. Initials instead of pictures until stage 2 |
| Message history | in progress | in progress | Works with a fake Discord in tests, waits for a check with a real bot. Plain text until stage 2 |
| Sending text | in progress | in progress | Works with a fake Discord in tests, waits for a check with a real bot |
| Live updates | in progress | in progress | Works with a fake Discord in tests, waits for a check with a real bot |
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
| Main window | done | done | Windows 10 checked by a tester, Windows 11 not yet. Linux checked on Arch, KDE, NVIDIA |
| Installer or package | done | in progress | Tested in CI. Windows 10 checked by a tester, the Arch package waits for the maintainer |
| Portable version | done | in progress | Tested in CI. Windows 10 checked by a tester, the AppImage waits for the maintainer |
| Themes and customization | planned | planned | Stage 7, theme tokens exist |
| Hotkeys, tray, autostart | planned | planned | Stage 7 |

## Paid and protected

| Feature | Windows | Linux | Note |
| --- | --- | --- | --- |
| Nitro features without Nitro | impossible | impossible | We do not bypass paid limits |
