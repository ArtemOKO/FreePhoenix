# FreePhoenix

[Русская версия](README.ru.md)

A native, unofficial, open source Discord client written in Rust. No Electron,
no web interface: the window is drawn on the GPU with
[GPUI](https://github.com/zed-industries/gpui).

**Not affiliated with Discord.** Discord is a trademark of its owner.

## Status

Early development. You can sign in with the token of a bot, read the text
channels of its servers with their history, send messages and see new ones as
they arrive. Markdown, replies, editing, deleting, pictures, files, embeds,
reactions and emoji are being tested; threads, forums and the rest come next.
Voice and direct messages do not work yet.

- [Roadmap](docs/ROADMAP.md)
- [Feature parity with Discord](docs/PARITY.md)
- [Measurements](docs/PERFORMANCE.md)

## Account risk

FreePhoenix signs in with a bot token, which Discord allows.

Signing in with a personal account is planned as a separate mode that is off by
default. **Third-party clients break Discord's Terms of Service, and Discord may
ban an account that uses one.** FreePhoenix will not pretend to be the official
client, and it does not bypass captchas, anti-spam measures or Nitro limits.

## First start

You need a bot of your own:

1. Create an application in the
   [Discord Developer Portal](https://discord.com/developers/applications).
2. On its **Bot** page turn on **Message Content Intent**. Without it Discord
   hides the texts of other people's messages.
3. On the **Installation** page add the `bot` scope with the permissions View
   Channels, Send Messages and Read Message History, then open the link from that
   page and add the bot to a server that you manage.
4. Copy the token from the **Bot** page and paste it into FreePhoenix. Never show
   it to anyone: it gives full control over the bot. If it leaked, reset it on the
   same page.

## Install

Every release will have four files and `SHA256SUMS`. Until then, the same files
are attached to each pull request as build artifacts; GitHub asks you to sign in
to download those.

Check a download with `sha256sum --check --ignore-missing SHA256SUMS`, or on
Windows with `Get-FileHash <file>`.

### Windows 10 and 11, installer

Run `FreePhoenix-<version>-windows-x64-setup.exe`. It installs for the current
user without administrator rights. To update, run the installer of the newer
version. To remove it, use Settings → Apps.

### Windows 10 and 11, portable

Unpack `FreePhoenix-<version>-windows-x64-portable.zip` and run
`freephoenix.exe`. Settings, cache and logs stay in the `data` folder next to it.
The empty file `portable` turns this mode on, so keep it.

### Windows SmartScreen

The Windows files are not signed, because a certificate costs money. SmartScreen
will therefore warn about an unknown publisher. Do not turn SmartScreen off.
Compare the file with `SHA256SUMS` first, and if you would rather not trust the
file, build the app from source.

### Arch Linux

```sh
sudo pacman -U freephoenix-<version>-1-x86_64.pkg.tar.zst
```

Remove it with `sudo pacman -R freephoenix`. The package is not in the AUR.

### Other Linux, AppImage

```sh
chmod +x FreePhoenix-<version>-x86_64.AppImage
./FreePhoenix-<version>-x86_64.AppImage
```

It needs glibc 2.35 or newer and a graphics driver with Vulkan or OpenGL from
your system. Data stays in the `FreePhoenix-data` folder next to the file. If
FUSE is not available, add `--appimage-extract-and-run`.

## Where your data is kept

**The token** is stored only in the system keyring: Secret Service on Linux and
Credential Manager on Windows. On Linux this needs a running keyring, such as
KWallet or GNOME Keyring; without one you have to sign in at each start. The
same is true for the portable versions. A token in the `data` folder could be
copied or leaked together with it, so after you move a portable copy to another
computer you have to sign in again.

**Servers, recent messages**, up to 100 per channel, **and pictures**, up to
256 MB, are cached unencrypted, so that the window is not empty while the app
connects and pictures are not downloaded again.
Signing out deletes the token and this cache.

## Build from source

You need the current stable Rust.

| System | Also needed |
| --- | --- |
| Arch | `base-devel fontconfig libxcb libxkbcommon libxkbcommon-x11 wayland vulkan-icd-loader` |
| Ubuntu 22.04+ | `build-essential pkg-config libfontconfig-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev` |
| Windows | Visual Studio Build Tools with the C++ workload and the Windows SDK |

```sh
cargo run --release
```

How to build the packages is described in [docs/PACKAGING.md](docs/PACKAGING.md).

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. Licenses of the libraries are in
[THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

Unless you state otherwise, any contribution you submit for inclusion in this
project is dual licensed as above, without additional terms.
