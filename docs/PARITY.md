# Feature parity with Discord

Statuses: **done** (готово), **in progress** (в работе), **planned** (план),
**impossible** (невозможно). A feature is done only after it was checked on that
system. Stages are described in [ROADMAP.md](ROADMAP.md).

## Sign-in

| Feature | Windows | Linux | Note |
| --- | --- | --- | --- |
| Bot token | done | done | Checked with a real bot on Arch and by a tester on Windows 10 |
| User token, typed by hand | planned | planned | Stage 4, off by default, breaks Discord's terms |
| QR code or password sign-in | impossible | impossible | Needs the official client's private flow and its captcha |

## Reading and writing

| Feature | Windows | Linux | Note |
| --- | --- | --- | --- |
| Server and channel list | done | done | Checked with a real bot on Arch and by a tester on Windows 10. Initials instead of pictures until stage 2 |
| Message history | done | done | Checked with a real bot on Arch and by a tester on Windows 10. Plain text until stage 2 |
| Sending text | done | done | Checked with a real bot on Arch and by a tester on Windows 10 |
| Live updates | done | done | Checked with a real bot on Arch and by a tester on Windows 10 |
| Markdown | in progress | in progress | Checked only with the demo on Linux. Emoji of servers are shown by name |
| Replies, editing, deleting | in progress | in progress | Checked only with the demo on Linux |
| Reactions, emoji, stickers | planned | planned | Stage 2 |
| Attachments and embeds | planned | planned | Stage 2 |
| Mentions | in progress | in progress | Names are shown; choosing one while writing is still to come |
| Typing indicator | planned | planned | Stage 2 |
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
