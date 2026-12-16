# Packaging

CI builds all files in `.github/workflows/packages.yml`, on every pull request
and for every release. The version lives in the root `Cargo.toml` and, by hand,
in `pkgver` of `packaging/arch/PKGBUILD`; the build fails if they differ.

| File | Recipe | Built on |
| --- | --- | --- |
| `FreePhoenix-<v>-windows-x64-setup.exe` | `packaging/windows/installer.iss` | Windows runner |
| `FreePhoenix-<v>-windows-x64-portable.zip` | `packaging/windows/build.ps1` | Windows runner |
| `freephoenix-<v>-1-x86_64.pkg.tar.zst` | `packaging/arch/PKGBUILD` | `archlinux:base-devel` |
| `FreePhoenix-<v>-x86_64.AppImage` | `packaging/appimage/build.sh` | `ubuntu:22.04` |

## Build locally

Arch, from the current commit, as a normal user:

```sh
packaging/arch/build.sh
```

AppImage, on Ubuntu 22.04 (a newer system makes a file that older ones cannot
start):

```sh
cargo build --release --locked && packaging/appimage/build.sh
```

Windows, with [Inno Setup 7](https://jrsoftware.org/isinfo.php):

```powershell
cargo build --release --locked
packaging\windows\build.ps1 -Iscc "C:\Program Files\Inno Setup 7\ISCC.exe"
```

## Decisions

- **Inno Setup, not NSIS.** Per-user installation, updates over an older version
  and the entry in Settings are built in. NSIS needs a script for each of them.
- **No cross-compilation to Windows.** The Windows build needs the MSVC linker
  and the Windows SDK.
- **The C runtime is linked statically on Windows**, so a clean system does not
  need the Visual C++ redistributable.
- **The AppImage contains no graphics driver, Vulkan loader, Wayland or libxcb**:
  they must match the driver of the system. It carries libxkbcommon and
  libxcb-xkb and uses them only where the system has none.
- **namcap warns that `wayland` and `vulkan-icd-loader` may not be needed.** They
  are loaded at run time, which namcap cannot see.

## Third-party licenses

After a dependency change run `scripts/licenses.sh` and commit the result. CI
fails if the file is out of date or a library has a license that is not listed
in `about.toml`.

## Release

1. Set the version in `Cargo.toml` and `PKGBUILD`, merge.
2. The maintainer pushes the tag `v<version>`.
3. `.github/workflows/release.yml` builds the files and makes a **draft** release.
4. The maintainer checks the files and publishes the draft by hand.
