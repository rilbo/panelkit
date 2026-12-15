# PanelKit

A friendly desktop app to manage the **Hostinger VPS Game Panel** — the
CubeCoders AMP panel Hostinger installs on its game VPS plans — without the
web interface.

<p align="center"><img src="icon.png" width="128" alt="PanelKit icon"></p>

> Unofficial. Not affiliated with Hostinger or CubeCoders. It talks to your
> panel through AMP's own API, with your panel account.

## What it does

- **Sign in** with your Game Panel address (`srvXXXXXX.hstgr.cloud`), user and
  password (two-factor codes supported). "Stay signed in" keeps AMP's
  *remember token* in the system's secure storage (Keychain on macOS,
  Credential Manager on Windows), never your password.
- **Servers**: every instance with its state, address (one click to copy),
  CPU, RAM, players; start, stop, restart. Refreshed every 5 seconds.
- **New server**: search the ~300 games the panel supports (Minecraft,
  Palworld, Valheim, Terraria…), name it, create it.
- **One server**:
  - **Console**: live log (the end of `logs/latest.log` on open), commands
    with history (↑/↓), one-click shortcuts (`list`, `save-all`, whitelist).
  - **Files**: browse, **drag files from your desktop to upload them**
    (chunked, 4 at a time), download (with a save dialog), rename, delete
    (to the panel's trash), new folder, unzip archives.
  - **Settings**: all of AMP's settings by page and group, searchable; edits
    are kept as a draft and saved together.
  - **Backups**: take, restore, delete.
  - Update the game, kill a stuck server, delete the server.

## Download / build

PanelKit is written in Rust with [Prism](https://github.com/0xtlt/prismsdk)
(native AppKit on macOS, WinUI on Windows).

```sh
cargo install prismsdk-cli --version 0.7.4   # the `prism` command
prism run macos                               # run (debug)
prism build macos                             # release .app
prism build windows                           # a zip for Windows (see Prism's Windows docs)
```

Rust 1.94+ and Xcode (macOS) or MSVC/MinGW (Windows) are needed.

## Project layout

| Path | |
|---|---|
| `crates/amp-client` | A small blocking client for the AMP API. No UI code: usable on its own. |
| `src/` | The app: `login.rs`, `instances.rs` (list), `create.rs`, `instance.rs` (one server) with `console.rs`, `files.rs`, `settings.rs`, `backups.rs`. |

The AMP calls follow what the panel's own web client does: one-time token to
open an instance (`ADSModule/ManageInstance` → `Core/Login` on the instance),
`Core/GetUpdates` polling for the console, `FileManagerPlugin` chunked
transfers (512 KiB up, 1 MiB down, base64).

## Development

```sh
cargo test --workspace
```

Read-only check against a real panel (lists instances, opens one, changes
nothing):

```sh
AMP_URL=srvXXXXXX.hstgr.cloud AMP_USER=admin AMP_PASSWORD_FILE=/path/to/file \
  cargo run -p amp-client --example smoke
```

Debug builds can sign in and open a screen on their own, to iterate on the UI:
`PANELKIT_DEV_URL`, `PANELKIT_DEV_USER`, `PANELKIT_DEV_PASSWORD_FILE`,
`PANELKIT_DEV_OPEN=/servers/<instance id>`, `PANELKIT_DEV_SECTION=0..3`.
Release builds ignore them.

## Status

0.1, tested against AMP 2.8 on a Hostinger VPS Game Panel, on macOS.
Windows builds are next. The interface is in French for now; English and
other languages are planned (contributions welcome).

## License

MIT — see [LICENSE](LICENSE).
