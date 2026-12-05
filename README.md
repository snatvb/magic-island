# Magic Island

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev)

A Dynamic Island for Windows 11 that shows what your AI coding agents are doing.

A small pill sits at the top of the screen, above all windows. At a glance it shows whether your agents are working,
how fast they are going, how much they have spent today and how much of your limits is left. Hover over it for the
details. It has no frame, no taskbar button, and it never steals keyboard focus.

## Features

- **Live activity.** Every running agent across Claude Code, OpenCode and T3 Code, subagents included. The pill
  shows how many are working (`×N`) and their combined speed in tokens per second.
- **Money.** Cost of the running sessions, today and this month, by model and by session type. Prices are built in;
  you can set your own price for any model, including a long-context tier.
- **Limits.** Claude 5-hour and weekly limits as a ring around the pill. An optional time mark shows whether you are
  spending faster than time passes.
- **Usage window.** History for 24 hours, 7 days or 30 days: a cost chart with hover details, per-agent lines, totals,
  tokens processed and cache savings.
- **Stays out of the way.** Hides over full-screen apps. Ctrl+drag moves it, and it snaps to screen edges and
  corners. Tray icon to show, hide, refresh, open settings and start with Windows.

## Install

1. Build `magic-island.exe` (see below) or take it from a release.
2. Put it anywhere, for example `%LOCALAPPDATA%\Programs\magic-island\`, and run it.
3. To start it with Windows, tick **Start with Windows** in the tray menu.

Settings live in `%APPDATA%\magic-island\settings.toml`. The settings window edits the same file.

## Privacy

- Everything stays on your machine. Magic Island reads the agents' local session logs and databases, and nothing
  from them leaves your computer.
- Limits come from the `claude` CLI itself. Magic Island never reads tokens, credentials or cookies.

## Build

You need stable Rust with the MSVC toolchain and the Windows 10/11 SDK (for `rc.exe`).

```
cargo build --release -p magic-island
```

The result is `target\release\magic-island.exe`.

## macOS

```
scripts/bundle-mac.sh
```

Builds `target/release/bundle/Magic Island.app` (no Dock icon, macOS 12 or later). Needs `rsvg-convert` (from librsvg)
for the icon, plus `iconutil` and `codesign` from the Xcode command line tools.

The app is ad-hoc signed only. Notarization is not done: it needs an Apple Developer ID. The bundle identifier
`com.magicisland.app` is a placeholder.

Before sending a change:

```
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test --workspace
```

## Releases

Pushing a tag `v*` makes GitHub Actions build the macOS (arm64) app and the Windows exe, sign them with minisign and
create a **draft** release (`.github/workflows/release.yml`). Each file comes with a `.minisig`; the symbol files
(`-mac-dSYM.zip`, `-win-pdb.zip`) are for crash reports.

To cut a release:

1. Set `version` under `[workspace.package]` in `Cargo.toml` and commit it.
2. Tag and push: `git tag vX.Y.Z && git push origin vX.Y.Z`. The tag must equal the Cargo version.
3. Open the draft under **Releases** on GitHub, check the files and notes, then publish it.

To verify a download, with [minisign](https://jedisct1.github.io/minisign/) and `packaging/minisign.pub` from this repo:

```
minisign -Vm Magic-Island-X.Y.Z-mac.zip -p packaging/minisign.pub
```

## Project structure

| Crate | Folder | What |
|---|---|---|
| `magic-island-core` | `crates/core` | Pure logic: log parsing, sessions, prices, limits, usage history. No UI, no Win32. |
| `magic-island-win` | `crates/win` | Win32 wrappers: window placement, no-focus windows, monitors, autostart. |
| `magic-island` | `crates/app` | The app: Slint UI (`crates/app/ui`), tray, data sources, settings and usage windows. |

## License

MIT, see [LICENSE](LICENSE).
