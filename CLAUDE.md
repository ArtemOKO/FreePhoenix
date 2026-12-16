# FreePhoenix

Native unofficial Discord client in Rust with GPUI, for Windows 10/11 x64 and
Arch Linux x86_64. Read `docs/ROADMAP.md` first: it holds the current stage, the
progress and the known problems.

Talk to the maintainer in Russian. Code, comments and commits are in English.

## Commands

```sh
cargo run                                   # debug build
cargo run -- --smoke-test                   # open the window, time it, quit
cargo run -p freephoenix --example demo     # the real window with a fake Discord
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
- Other server addresses exist only for tests and the demo. Never add an option
  for them to the release: it would send tokens there.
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

## graphify

This project has a knowledge graph at graphify-out/ with god nodes, community structure, and cross-file relationships.

Rules:
- When graphify-out/graph.json exists, use the graph before your first grep, search or source-file read for a codebase question, and put this rule in every subagent prompt that explores code. For a precise structural lookup, run a terse `file:line` command — `graphify def NAME`, `graphify callers NAME` / `graphify callees NAME` (add `--depth 3` for callers of callers), `graphify chain FROM TO`, `graphify importers FILE`, `graphify tests NAME`, or `graphify outline FILE`; `callers` already cross-checks with rg, so do not grep again to confirm. Use `graphify query "<question>"` for a broad question about how a feature spans files. Read raw files only for the lines these commands point to. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts. When the answer is under a Markdown heading, `graphify section "<heading>"` prints that section's text, so the .md need not be opened. These return a scoped subgraph, usually much smaller than GRAPH_REPORT.md or raw grep output.
- If graphify-out/wiki/index.md exists, use it for broad navigation instead of raw source browsing.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost).
- A committed graphify-out/graph.json is rewritten whole on every build, so a large diff to it in a pull request is expected. Do not flag it as churn or suggest skipping the graph rebuild or its hooks.
