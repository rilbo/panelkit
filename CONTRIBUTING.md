# Contributing to PanelKit

Thanks for helping. Bug reports, ideas, translations and pull requests are
all welcome.

## Before you start

- **Bugs and ideas:** open an [issue](https://github.com/rilbo/panelkit/issues/new/choose).
  The templates ask for what we need.
- **Bigger changes** (a new screen, a new dependency, a change to how PanelKit
  talks to AMP): open an issue first so we can agree on the approach.
- **Security problems:** never in a public issue. See [SECURITY.md](SECURITY.md).
- **Never commit or paste** passwords, tokens, panel addresses or server IPs,
  not even in screenshots. Use `srvXXXXXX.hstgr.cloud` and `203.0.113.10`.

## Set up

You need Rust 1.94+ and Xcode (macOS) or MSVC/MinGW (Windows).

```sh
git clone https://github.com/rilbo/panelkit
cd panelkit
cargo install prismsdk-cli --version 0.7.4 --locked   # the `prism` command
prism run macos                                       # build and run (debug)
```

On Windows, `cargo run` starts the app (the build copies the WinUI runtime
next to it). For `prism build windows`, point Prism at the runtime the build
downloaded first, in PowerShell:
`$env:PRISM_WINAPPSDK_DIR = "$PWD\target\debug\winappsdk\2.7.0"`.
Windows support is a preview.

## Before you open a pull request

```sh
cargo fmt
cargo clippy --workspace
cargo test --workspace
```

CI runs the same checks on every pull request.

- Keep a pull request about one thing. Small is easier to review.
- For UI changes, add screenshots in light and dark mode.
- New user-facing text goes in **every** file under `locales/` (a test fails
  otherwise). English is the reference.

## Project layout

| Path | What it is |
|---|---|
| `crates/amp-client` | A small blocking client for the AMP API. No UI code. |
| `src/lib.rs` | App entry: language, theme, routes. |
| `src/theme.rs` | Colours, radius, text sizes, restyled buttons, switches and fields. |
| `src/login.rs`, `instances.rs`, `create.rs` | Sign in, the instance list, a new instance. |
| `src/instance.rs` | One instance, with `console.rs`, `files.rs`, `settings.rs`, `backups.rs`. |
| `src/state.rs` | Shared pieces: connection, status pills, gauges, formatting. |
| `locales/*.yml` | Every text the app shows, one file per language. |

The UI is built with [Prism](https://github.com/0xtlt/prismsdk) 0.7.4,
pinned on purpose because its API still moves between minor versions.

## Translations

Every text lives in `locales/<language>.yml`. To add a language:

1. Copy `locales/en.yml` to `locales/<code>.yml`, where `<code>` is the
   two-letter ISO 639-1 code (`de`, `es`, `pt`…).
2. Translate the values. Keep the keys, keep `%{placeholders}` as they are,
   and fill both forms of `*_one` / `*_other` pairs (singular and plural).
3. Check it: `PANELKIT_LANG=<code> prism run macos`, then
   `cargo test --workspace` (it checks that every file has the same keys).

The app picks the language from the system automatically once the file
exists. `PANELKIT_LANG` forces one.

## Working on the UI

Debug builds can sign in and open a screen on their own, to iterate quickly:

| Variable | Effect |
|---|---|
| `PANELKIT_DEV_URL`, `PANELKIT_DEV_USER`, `PANELKIT_DEV_PASSWORD_FILE` | Sign in automatically (the password is read from a file, never passed on the command line). |
| `PANELKIT_DEV_OPEN=/servers/<instance id>` | Open a screen right away. |
| `PANELKIT_DEV_SECTION=0..3` | Console, Files, Settings or Backups. |
| `PANELKIT_DEV_THEME=light\|dark` | Force a theme. |
| `PANELKIT_DEV_SIZE=1440x900` | Window size. |
| `PANELKIT_LANG=en\|fr` | Force a language (also works in release builds). |

Release builds ignore the `PANELKIT_DEV_*` variables.

### Without a window (headless)

Prism can also serve the app to a browser, LiveView-style (the Rust code
still runs on your machine). Handy for screenshots and UI checks without a
window popping up:

```sh
PRISM_PORT=4100 cargo run --no-default-features --features web
# then open http://127.0.0.1:4100, or drive it with Playwright in headless mode
```

Native controls (pickers, search fields, SF Symbols) look slightly different
on the web, so check the final look in the macOS app.

## Releases (maintainers)

1. Bump `version` in `Prism.toml` and `Cargo.toml`, and commit.
2. Tag it: `git tag v0.2.0 && git push origin v0.2.0`.
3. The **Release** workflow builds a universal macOS app and publishes the
   `.dmg`, the `.zip` and their checksums on the Releases page.

## Code of conduct

By taking part you agree to the [code of conduct](CODE_OF_CONDUCT.md).
