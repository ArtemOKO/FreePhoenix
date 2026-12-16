# FreePhoenix

[Русская версия](README.ru.md)

A native, unofficial, open source Discord client written in Rust. No Electron,
no web interface: the window is drawn on the GPU with
[GPUI](https://github.com/zed-industries/gpui).

**Not affiliated with Discord.** Discord is a trademark of its owner.

## Status

Early development. The app opens a window and nothing more: you cannot sign in
or read messages yet. There is no release to download yet either.

- [Roadmap](docs/ROADMAP.md)
- [Feature parity with Discord](docs/PARITY.md)
- [Measurements](docs/PERFORMANCE.md)

## Account risk

The first usable version will sign in with a bot token, which Discord allows.

Signing in with a personal account is planned as a separate mode that is off by
default. **Third-party clients break Discord's Terms of Service, and Discord may
ban an account that uses one.** FreePhoenix will not pretend to be the official
client, and it does not bypass captchas, anti-spam measures or Nitro limits.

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

## Where your token is kept

Sign-in is not implemented yet. When it is, the token will be stored only in the
system keyring: Secret Service on Linux and Credential Manager on Windows. This
is also true for the portable versions. A token in the `data` folder could be
copied or leaked together with it, so after you move a portable copy to another
computer you will have to sign in again.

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
