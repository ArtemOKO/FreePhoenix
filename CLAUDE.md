# FreePhoenix

Native unofficial Discord client in Rust with GPUI, for Windows 10/11 x64 and
Arch Linux x86_64. Read `docs/ROADMAP.md` first: it holds the current stage, the
progress and the known problems.

Talk to the maintainer in Russian. Code, comments and commits are in English.

## Commands

```sh
cargo run                                   # debug build
cargo run -- --smoke-test                   # open the window, time it, quit
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
packaging/arch/build.sh                     # Arch package of the current commit
scripts/licenses.sh                         # after every dependency change
```

Run fmt, clippy and the tests before every pull request.

## Layout

`crates/`: `model` (types), `api` (REST, gateway), `auth` (sign-in, secrets),
`store` (state, cache), `media`, `platform` (OS differences), `ui` (views,
theme), `app` (the `freephoenix` binary). `packaging/` is described in
`docs/PACKAGING.md`.

- `api` and `store` never depend on the UI.
- Code for one operating system lives only in `platform` and `media`. The one
  exception is the X11 window icon in `app`.
- Colors, spacing and font sizes come from the tokens in `crates/ui/src/theme.rs`.
- Network, disk and decoding never block the interface thread.
- No `unwrap` or `expect` outside tests, no stubs presented as finished work.
- `gpui-kit` is pinned exactly; upgrade it in a commit of its own.
- Main flow ends with `exit_without_handlers`: save everything before it.

## Never

- Pretend to be the official client, copy its fingerprint, or bypass captchas,
  anti-spam or Nitro limits.
- Read tokens from Discord, browsers or other programs.
- Add mass messaging, self-bots, auto-replies or bulk data collection.
- Use Discord's logo, icons, fonts or code.
- Put a token in logs, tests, configs, git or chat. Tokens live in the system
  keyring only, also in portable mode. The user types them in the app.

## Git

- One branch and one pull request per stage, small Conventional Commits.
- Check the diff for secrets before each push.
- Never force-push, merge a pull request or create a release tag without the
  maintainer's permission. Nothing goes to the AUR.
- API tests use a mock server, never the real Discord.
- Do not mark a feature done in `docs/PARITY.md` or write a number in
  `docs/PERFORMANCE.md` that was not checked.
