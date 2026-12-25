# Magic Island — a Dynamic Island for your AI coding agents

**See what Claude Code, Codex, OpenCode, Grok Build and Antigravity are doing, how fast, how much they cost and how much
of your limits is left — in a small island at the top of the screen, for all your computers. macOS and Windows, with a server
for Linux.**

[![macOS, Apple silicon](https://img.shields.io/badge/macOS-Apple%20silicon-000000?style=for-the-badge&logo=apple&logoColor=white)](#install) [![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=for-the-badge&logo=data:image/svg%2bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI+PHBhdGggZmlsbD0id2hpdGUiIGQ9Ik0xIDMuNWw5LTEuMnY5SDF6TTExIDIuMkwyMyAuNXYxMC44SDExek0xIDEyLjdoOXY5TDEgMjAuNXpNMTEgMTIuN2gxMnYxMC44bC0xMi0xLjd6Ii8+PC9zdmc+)](#install)

![Magic Island demo](docs/images/demo.gif)

## Why

You run several coding agents at once. Is one still working? How much did today cost? Are you about to hit the
5-hour limit? Magic Island answers all three without switching windows: a pill at the top of the screen (on a Mac
it can sit in the menu bar, around the camera notch) that never takes focus and gets out of the way over full-screen
apps.

## What it shows

| | |
|---|---|
| ![Island while agents run](docs/images/02-running.png) | **Live.** How many agents are working (`×3`), their speed in tokens per second, cost and the limit rings of the agent you choose. |
| ![Expanded panel](docs/images/03-panel.png) | **Hover for details.** Every working session with its cost; a click opens its agents and the sessions that are done. Limits of every agent, with the reset time under the cursor, shares by model and agent, totals for today, 7 days and 30 days. |
| ![Panel with two machines](docs/images/05-machines.png) | **All your machines.** Agents, limits and totals of your other computers, a [Linux server](#a-server-without-a-window) too, next to the local ones. See [Several machines](#several-machines). |
| ![Usage window](docs/images/04-usage.png) | **Usage history.** 24 hours, 7 days or 30 days: daily cost chart by agent, tokens, cache savings, cost by type and by model. **Compare** shows what the same tokens would cost at other models' prices. |

- **Agents:** Claude Code (with subagents), Codex, OpenCode, Grok Build (formerly Cursor), Antigravity, T3 Code.
  **Appearance** can switch the sessions or the limits of any agent off, and show Grok Build as Cursor.
- **Money:** built-in prices for Claude, OpenAI, Gemini and Grok models, or your own per model (long-context tier too).
  A model group gives several models one name and one price. Choose the period the island sums: today, last 24 hours,
  7 days or 30 days.
- **Limits:** the limits of Claude, Codex, Antigravity and Grok Build (experimental, needs the `grok` CLI 2.x signed in)
  as rings and bars, coloured by risk: green on pace, yellow when little is left, orange when you spend faster than time
  passes, red under 10 %. When limits cannot be read, a line under the agent says why.
- **Looks:** island size, any system font, limit colours, the colour of overrun stripes.
- **Move it:** hold **Ctrl** (on a Mac **Ctrl** or **⌘**) and drag the island. It snaps to the corners and edges
  of any monitor. On a Mac, **Settings › Island position** can put it in the menu bar instead.
- **Updates:** checks GitHub for a new release at start and every 3 hours; installs a signed update in one click, on your
  other machines too.

## Install

Download the latest file from [Releases](https://github.com/snatvb/magic-island/releases).

- **macOS (Apple silicon):** unzip `Magic-Island-X.Y.Z-mac.zip`, move **Magic Island** to Applications and open it.
  The app is not notarized, so the first time macOS blocks it: open **System Settings › Privacy & Security** and press
  **Open Anyway**. Settings: `~/Library/Application Support/magic-island/settings.toml`.
- **Windows 10/11:** run `Magic-Island-X.Y.Z-win-setup.exe`. It installs for your user only, adds a Start menu entry
  and offers **Start with Windows**. SmartScreen may warn about an unknown publisher: **More info › Run anyway**.
  Settings: `%APPDATA%\magic-island\settings.toml`.
- **Windows portable:** run `magic-island-X.Y.Z-win.exe` without installing. To start it with Windows, tick **Start with
  Windows** in the tray menu.
- **Linux:** there is no island, only a [server without a window](#a-server-without-a-window) that shows its agents on
  your other machines.

## Several machines

Magic Island can show the agents of your other machines next to the local ones: their sessions, limits and usage. It is off
by default and needs [Tailscale](https://tailscale.com) on both machines.

![Machines on the Labs page: a server that can be updated and a laptop with the list of icons open](docs/images/06-labs.png)

1. Open **Labs › Machines** on each of them, name the machine and add the other one by its Tailscale name
   (`tailscale status` lists them).
2. On at least one of the two, turn on **Let other machines connect to this one**. The system may ask about the firewall.
3. The other machine becomes **Connected**, or the page says why it cannot connect.

In the panel the sessions stand in groups by machine, or in one list with an icon per machine. **Labs › What to count**
decides whether the other machines count in the island, the sessions, the totals and the limits. **Usage** shows one machine
or all of them together. Each island counts the other machine's sessions with its own period, prices and model groups; one
account used on two machines has its limits shown once. Compare stays local.

The button to the left of each name picks the icon of that machine. It works for a connected machine too: the icon is saved
there, and all your machines show it. An older Magic Island on the other side keeps its icon until you update it.
The pencil after its name renames it the same way, a server without a window too.

When a machine has an older version, its row says which one and shows **Update to X**: that machine downloads the release from
GitHub, checks its signature and restarts. The row follows the steps, and if something goes wrong, it says what and offers
**Try again**. With two or more such machines there is also **Update all** above them.

Two more switches in **Labs › Machines** keep the machines alike: one for settings, one for prices and model groups. Turn
a switch on on every machine; if they differ, the page asks whose to start with. After that the latest change wins, model by
model, and a machine that was offline catches up when it connects. While a row on the Prices page is not finished, the
prices of the other machines wait. The island's place, size and font, the machine's name and the list of machines always
stay its own. **Take its prices** copies the prices of one machine once, without the switch.

The same settings are in `settings.toml`:

```toml
[sync]
name = "work-pc"
icon = "desktop"
connect = ["macbook-pro"]     # machines this one connects to
accept = []                   # machines that may connect to this one
share_settings = true         # keep settings the same on my machines
share_prices = true           # keep prices and model groups the same
```

One connection serves both directions. The port is 47615; set `port` on both machines to change it. Both machines need the
same or a close version of Magic Island; the page says which one to update.

## A server without a window

Agents that work on a Linux machine, say a mini-PC at home, can be on the island too. `magic-island-server` reads their logs there
and shows them to your other machines over Tailscale. It needs x86-64 Linux with systemd and glibc 2.35 or newer (Ubuntu
22.04, Debian 12) and takes about 6 MB on the disk. Run it as the user who runs the agents, without `sudo`:

```
curl -fLo magic-island-server https://github.com/snatvb/magic-island/releases/download/vX.Y.Z/magic-island-server-X.Y.Z-linux-x64
chmod +x magic-island-server
./magic-island-server install --name mini --accept macbook-pro --accept work-pc
```

`--name` is what the island shows, and any of your machines can change it later; `--accept` is the Tailscale name of a machine
that may connect. Then add the server in **Labs › Machines** on each of those machines, by its Tailscale name: `install` prints
it at the end. The server starts with the system and only answers: it never collects the sessions of the others. While no
machine is connected, it does not ask the agents for limits. Your other machines can also ask it to update itself.

| Command | What it does |
|---|---|
| `magic-island-server check` | Shows what works: Tailscale, the machines, the agents, the service |
| `magic-island-server update` | Installs the newest signed release and goes back if it does not start. Add `--prerelease` for pre-releases, or `--to X.Y.Z` for exactly that version |
| `magic-island-server install --accept NAME` | Lets one more machine connect |
| `magic-island-server uninstall` | Removes the server, keeps its settings and history |

The program goes to `~/.local/bin`; right after the first install the shell may find it only after you log in again.
The settings are in `~/.config/magic-island/settings.toml`, the log is in the journal:
`journalctl --user-unit magic-island-server`. The day starts by the clock of the server: set its time zone if "today" looks wrong.
The service looks for `claude`, `codex` and the others where the terminal did when you ran `install`: run it again after moving
one of them.

On Windows and macOS the same is `magic-island --headless`: no window, no tray icon, the settings of the island. It does not run
together with the island, and tells why it does not start in the log: `%LOCALAPPDATA%\magic-island\logs\magic-island.log`, on a Mac
`~/Library/Logs/magic-island/magic-island.log`.

## Privacy

- Your session logs stay on your machine. Magic Island reads the agents' local logs and databases; nothing from them
  is sent anywhere, unless you connect your own machines.
- With other machines connected, the ones you list, and only they, get what the panel and Usage show: session titles and
  ids, models, tokens, cost, speed, times, how much of your limits is left, your prices and model groups, and the rest of
  the settings if you turn that on. Prompts, answers, code, folder names, subagent tasks and accounts are not sent. The app listens and connects only inside your Tailscale network, which
  encrypts the traffic.
- Limits come from the agents' own CLIs (`claude`, `codex`, `agy`, `grok`). Magic Island never reads their
  tokens, credentials or cookies.
- One exception you turn on yourself: a Cursor API key pasted in **Settings › Appearance**. It splits the Cursor limit
  into Cursor Models and Other Models. The key stays in its own file on your computer (`cursor-api-key` next to the
  settings) and is sent only to Cursor (`api2.cursor.sh`), through an interface Cursor does not document. Without a key
  nothing is asked.
- The only other network requests: the public model price table, and the GitHub releases of this repository (update
  check).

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

Pushing a tag `v*` makes GitHub Actions build the macOS (arm64) app, the Windows exe and the Linux server, sign them with
minisign and create a **draft** release (`.github/workflows/release.yml`). Each file comes with a `.minisig`; the symbol files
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

Dependencies point down the table (inside one row, `engine` uses `limit-fetch`; `ui-island` and `ui-app` use `ui-kit`, not each other; `marketing` uses both), so a change
rebuilds only what sits above it and each crate's tests run on their own (`cargo test -p magic-island-<name>`).

| Layer | Crate (`crates/…`) | What |
|---|---|---|
| base | `shared`, `update`, `motion`, `pricing`, `tail`, `log`, `testkit` | Screen geometry, self-update, animation curves, prices, file tailing, the log file; test-only time zones. |
| domain | `domain` | Sessions, turns, limits, the agent interface, calendar periods. |
| data | `ledger`, `settings` | Day ledger, settings file format. |
| agents | `agent-claude`, `agent-codex`, `agent-opencode`, `agent-antigravity`, `agent-grok` | Reading each agent's logs and limits. |
| platform | `win`, `mac`, `linux`, `unix`, `platform` | Win32, AppKit and Linux wrappers, `unix` is shared by the last two; `platform` picks the one for the OS. |
| view | `island`, `store`, `protocol` | What the island shows; settings and ledger on disk; messages between the UI and the data thread. |
| threads | `limit-fetch`, `engine`, `sync` | Limits from the agent CLIs; the data thread; the links to your other machines. No Slint. |
| UI | `ui-kit`, `ui-island`, `ui-app`, `marketing` | Shared Slint components (`crates/ui-kit/ui`); the island and tray; the settings, usage and about window; README image renderer. |
| no window | `headless`, `server` (`magic-island-server`) | The engine and the links without a UI; the commands of the Linux server. |
| app | `app` (`magic-island`) | `main.rs`: wires the engine to the UI. |

## License

MIT, see [LICENSE](LICENSE).

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev)
