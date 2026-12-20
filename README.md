# PanelKit

A friendly desktop app to manage the **Hostinger VPS Game Panel** — the
CubeCoders AMP panel Hostinger installs on its game VPS plans — without the
web interface.

<p align="center"><img src="docs/social-preview.png" width="800" alt="PanelKit: the instance list with six game servers"></p>

<p align="center"><a href="https://raw.githubusercontent.com/rilbo/panelkit/media/panelkit-en.mp4">▶ Watch the 40-second tour</a> · <a href="https://raw.githubusercontent.com/rilbo/panelkit/media/panelkit-fr.mp4">version française</a></p>

> Unofficial. Not affiliated with Hostinger or CubeCoders. It talks to your
> panel through AMP's own API, with your panel account.

## What it does

- **Sign in** with your Game Panel address (`srvXXXXXX.hstgr.cloud`), user and
  password (two-factor codes supported). "Stay signed in" keeps AMP's
  *remember token* in the system's secure storage (Keychain on macOS,
  Credential Manager on Windows), never your password.
- **Instances**: every instance with its state, address (one click to copy),
  CPU, RAM, players; start, stop, restart. Refreshed every 5 seconds.
- **New instance**: search the ~300 games the panel supports (Minecraft,
  Palworld, Valheim, Terraria…), name it, create it.
- **One instance**:
  - **Console**: live log (the end of `logs/latest.log` on open), commands
    with history (↑/↓), one-click shortcuts (`list`, `save-all`, whitelist).
  - **Files**: browse, **drag files from your desktop to upload them**
    (chunked, 4 at a time), download (with a save dialog), rename, delete
    (to the panel's trash), new folder, unzip archives.
  - **Settings**: all of AMP's settings by page and group, searchable; edits
    are kept as a draft and saved together.
  - **Backups**: take, restore, delete.
  - Update the game, kill a stuck instance, delete the instance.
- **English and French**, following the system language.

## Install

Downloads are on the [Releases](https://github.com/rilbo/panelkit/releases)
page.

### macOS

1. Download `PanelKit-<version>-macos.dmg` (one universal build for Apple
   silicon and Intel Macs, macOS 13 or later).
2. Open it and drag **PanelKit** to **Applications**.
3. First launch: the app is not notarized by Apple yet, so macOS blocks it
   once. Open **System Settings → Privacy & Security**, scroll down and click
   **Open Anyway** next to PanelKit. (Or, in Terminal:
   `xattr -dr com.apple.quarantine /Applications/PanelKit.app`.)

### Windows (preview)

1. Download `PanelKit-<version>-windows-x64.zip` (Windows 11, 64-bit).
2. Right-click it, **Extract All…**, and keep the **PanelKit** folder
   wherever you like: `panelkit.exe` needs the files next to it.
3. Open `panelkit.exe`. First launch: the app is not signed yet, so
   SmartScreen may say *Windows protected your PC*. Click **More info**, then
   **Run anyway**.

## Build from source

PanelKit is written in Rust with [Prism](https://github.com/0xtlt/prismsdk)
(native AppKit on macOS, WinUI on Windows).

```sh
cargo install prismsdk-cli --version 0.7.5   # the `prism` command
prism run macos                               # run (debug)
prism build macos                             # release .app
prism build windows                           # a zip for Windows (preview, see CONTRIBUTING.md)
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

## Languages

The interface follows the system language: English and French today.
`PANELKIT_LANG=fr` (or `en`) forces one. Adding a language is one file:
see [CONTRIBUTING.md](CONTRIBUTING.md#translations).

## Contributing

Bug reports, ideas, translations and pull requests are welcome: start with
[CONTRIBUTING.md](CONTRIBUTING.md). Please report security problems privately
(see [SECURITY.md](SECURITY.md)).

## Status

0.1, tested against AMP 2.8 on a Hostinger VPS Game Panel, on macOS.
Windows 11 runs it as a preview, so far checked against a mock panel only.

## License

MIT — see [LICENSE](LICENSE).
