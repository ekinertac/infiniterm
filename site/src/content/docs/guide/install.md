---
title: Install and first launch
description: Download the app, put ift on your PATH, and wire up agent state.
---

infiniterm runs on Apple Silicon Macs with macOS 13 or later. It is free for personal use; paid work, freelance included, needs a [commercial licence](https://infiniterm.lemonsqueezy.com/checkout/buy/0b6837dd-c037-493e-a530-72f6273fdf3c), $29 per person, one time.

There is also a free [iPhone app](https://apps.apple.com/app/id6833690789). It shows the cards of your Mac with their agent state and lets you answer an agent when you are away from the Mac. See [iPhone app](../phone/) to set it up.

## Install

```sh
curl -fsSL https://infiniterm.app/install.sh | sh
```

It downloads the latest release, checks its checksum, its signature and its notarization the way the app's own updater does, copies it into `/Applications`, and puts `ift` on your PATH. An app already installed is left alone, since it updates itself. [Read the script](/install.sh) first if you like.

Agent hooks edit the agent's config, so the script asks before wiring them, and only for the agents it finds (Claude Code, Pi, Codex, OpenCode, Cursor, Antigravity). With nobody at a terminal to answer (an agent running the install, a CI job) it skips them and prints the commands. To decide up front, end the line with `| sh -s -- --hooks claude,pi,codex,opencode,cursor,antigravity` (any of them) or `| sh -s -- --no-hooks`.

## Homebrew

```sh
brew install --cask ekinertac/tap/infiniterm
```

The cask links `ift` onto your PATH too. The app updates itself, so `brew upgrade` leaves it alone. If you installed the app from the DMG before, add `--adopt` so Homebrew takes over the copy you have.

## Download by hand

The app is signed and notarized, so Gatekeeper opens it without a warning, and it updates itself.

1. Download the `.dmg` from the [latest release](https://github.com/ekinertac/infiniterm/releases/latest).
2. Open it and drag infiniterm into Applications, then launch it once.
3. In any card, put `ift` on your PATH:

   ```sh
   /Applications/infiniterm.app/Contents/MacOS/ift install
   ```

   This symlinks `ift` into `~/.local/bin` and writes its zsh completion. If either directory is not on your `PATH` or `fpath`, it prints the line to add. The completion knows the commands, the cards and sessions of the running app, and hosts: `ift join <Tab>` and `ift connect <Tab>` offer the Host names of `~/.ssh/config` (and the files it includes) and your known hosts, with `user@` too. Run `ift install` again after an update to refresh it.

On Windows `ift` already works inside every card, with no setup: the app puts its own folder first on that card's `PATH` when the card starts. Your own `PATH` and the registry are not changed. To run `ift` in a terminal outside the app, add the app's folder to your `PATH` yourself; `ift install` prints which folder.

## Windows (experimental)

There is a Windows download for people who want to try it. Windows is experimental and not a supported platform: infiniterm is macOS only for now.

With [Scoop](https://scoop.sh):

```powershell
scoop bucket add infiniterm https://github.com/ekinertac/scoop-bucket
scoop install infiniterm/infiniterm
```

This adds an infiniterm shortcut to the Start menu and puts `ift` on your `PATH`. To update, close the app and run `scoop update`, then `scoop update infiniterm`.

Without Scoop:

1. Download the zip with `x86_64` in its name from the [latest release](https://github.com/ekinertac/infiniterm/releases/latest). The zip with `arm64` in its name is for the Mac.
2. Unzip it and run `infiniterm.exe`.
3. The build is not signed, so Windows SmartScreen warns on the first run. Choose "More info", then "Run anyway".

It was tested on Windows 11 only. The app does not update itself on Windows: use Scoop, or download the next zip. It needs no Visual C++ Redistributable. There is no browser card yet; a browser card says so. `ift serve` does not run on Windows. A Mac can join the app's terminal cards with `ift join <host> --ift C:/path/ift.exe`, see [Servers](../servers/#joining-a-canvas-that-already-exists).

## Linux (experimental)

Linux is experimental and not a supported platform yet. The installer works on Ubuntu 24.04 on x86_64, where it was run:

```sh
curl -fsSL https://infiniterm.app/install.sh | sh
```

The desktop app has only been tried on a machine with no screen. Expect gaps: Wayland, a real graphics card, input methods and the clipboard are untested, there is no browser card, and the build is not signed. A stock Ubuntu desktop lacks one library, `libxkbcommon-x11-0`. The installer names it and prints the `sudo apt install` line that adds it. To update, run the installer again. An arm64 build is on the release, but nobody has installed it yet.

## Build from source

The source is public. You need Rust; the README has the steps. Builds are yours to use, not to hand to anyone else.

## Agent hooks

Card borders show what an agent in the card is doing. Each agent reports through hooks, installed once from any shell:

```sh
ift install-claude-hooks      # Claude Code: edits ~/.claude/settings.json
ift install-pi-hooks          # Pi: installs an extension into ~/.pi/agent
ift install-codex-hooks       # Codex: edits ~/.codex/hooks.json (or $CODEX_HOME)
ift install-opencode-hooks    # OpenCode: writes a plugin to ~/.config/opencode/plugins
ift install-cursor-hooks      # Cursor: ~/.cursor/hooks.json and hooks/infiniterm-cursor-hook.sh
ift install-antigravity-hooks # Antigravity CLI: ~/.gemini/hooks and ~/.gemini/config/hooks.json
```

Codex asks you to approve new hooks once: run `/hooks` inside Codex after installing. `ift install-pi-hooks DIR` takes a different agent directory, for a wrapper that runs Pi against its own. The Cursor hook is a small script that needs `python3` on the Mac; it covers Cursor's agent CLI and the IDE's agent, and the card shows violet while a turn runs but never yellow, since Cursor has no hook while an approval dialog is open. It has not been tried on a live Cursor session yet, because the CLI needs a subscription: the hook path, the payload names and the resume command come from Cursor's documentation. If a Cursor card shows the wrong colour, please open an issue. The first Cursor hook script reported nothing, so if you installed it before this version, run `ift install-cursor-hooks` again to replace it.

Antigravity CLI (`agy`) loads hooks when a session starts, so start a new `agy` session after installing. The card is violet while a turn runs, green when it finishes and red when it ends in an error. Antigravity has no event for a permission prompt, so a turn waiting for your approval shows violet, never yellow. All six accept `--dry-run`, which prints what would change and changes nothing.

They are safe to run again, after an update or from a dotfiles script: they add nothing the second time. `install-claude-hooks` merges eight hook entries into your `settings.json` and leaves everything else in it alone (permissions, env, other hooks), and it refuses to touch a file that does not parse. If `settings.json` (or the Codex, OpenCode or Pi file) is a symlink into a dotfiles repo, the installer writes the file it points at and keeps the link. Each prints the file it changed.

An agent session that was already running keeps the settings it started with, so start a new session to see its card change colour. To check it works, give the agent a prompt: the card's border goes violet. If it does not, `agent.log` in `~/Library/Application Support/dev.ekinertac.infiniterm/` shows whether any hook event arrived.

To remove them: delete the entries whose command runs `infiniterm-hook` from `~/.claude/settings.json` and `~/.codex/hooks.json`, delete `~/.pi/agent/extensions/infiniterm.ts` and `~/.config/opencode/plugins/infiniterm.js`, and remove infiniterm's entries from `~/.cursor/hooks.json` plus `~/.cursor/hooks/infiniterm-cursor-hook.sh`.

Other commands need no setup: a zsh or PowerShell started in a card reports each command's start and exit status to the app. See [Card states](../card-states/).

## Shell history per card

This is for zsh and PowerShell. PowerShell needs no setup: a card's `pwsh` saves to the card's own file through PSReadLine. Other shells keep their usual history, see [Which shell](../terminal/#which-shell).

Each card gets its own zsh history file, so a new card does not open with every other card's past, and after a reboot a card that ran Claude has `claude --resume <id>` as its last history entry. macOS sets `HISTFILE` before your `.zshrc` runs, so add one line to `.zshrc`:

```zsh
HISTFILE="${INFINITERM_HISTFILE:-$HOME/.zsh_history}"
```

Outside infiniterm the variable is unset and your usual history file is used.

That keeps each card's history in its own file, and zsh writes it when the shell exits. A card you leave open for days has not written yet, and `~/.zsh_history` (or a tool that reads it) never sees what you typed in a card. To copy each command to your main history as you enter it, add this to `.zshrc` as well:

```zsh
autoload -Uz add-zsh-hook
zmodload zsh/datetime
_ift_copy_history() {
  [[ -n $INFINITERM_HISTFILE ]] || return 0
  local nl=$'\n' line=": ${EPOCHSECONDS}:0;${1%$'\n'}"
  line=${line//$nl/\\$nl}
  print -r -- $line >> ~/.zsh_history
  return 0
}
add-zsh-hook zshaddhistory _ift_copy_history
```

It does nothing outside infiniterm, because `INFINITERM_HISTFILE` is unset there.

mcfly keeps its own database and records commands with its own hook, so the hook above adds nothing for it. If you want mcfly's `Ctrl R` to read `~/.zsh_history` as well, set `export MCFLY_HISTFILE=~/.zsh_history`; to do that only inside infiniterm, guard it with `[[ -n $INFINITERM_HISTFILE ]]`.

## Registering a licence

Optional. The app never asks for the key and works the same without it; the key in your receipt email is your proof of purchase either way. To have the About window say who the Mac is licensed to:

```sh
ift licence you@example.com XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX
```

It asks Lemon Squeezy once whether the key is an infiniterm licence bought with that email, and saves it in `licence.json` beside the canvas. Nothing re-checks it later. Bare `ift licence` says whether this Mac is registered. It exits 3 when the key or email is refused and 4 when Lemon Squeezy cannot be reached.

## Updates

The app checks for a new build at launch and every hour. A newer build is downloaded, its signature and notarization are checked, and it is installed the next time the app restarts. The status bar says "update N ready" until then. "Check for Updates…" in the app menu checks now. "About infiniterm" in the app menu (or "App: about infiniterm" in the palette) shows the version and build you are running; `Enter`, `Escape` or a click outside closes it.

The check is a plain GET of `latest.json` with nothing about you in it.

### What's new after an update

The first time you open a newer version after an update, the changelog appears in a sheet over the canvas, newest release first, without the days not yet released. `Escape` or the × in its top right corner closes it. The arrows, `Page Up`, `Page Down`, `Home`, `End` and the wheel scroll it. Any other key, or a click outside, only makes the sheet flash: nothing is typed anywhere. It does not appear on a first install.

"Help: show what's new" in the palette opens it at any time. To stop it opening by itself, set `"ui.showWhatsNew": false`. The app keeps the version it last ran in `last_version` in its data folder.

## Your first minute

- `Cmd T` opens a terminal card. `Cmd W` closes it.
- `Cmd Shift P` is the command palette: everything the app does is in it.
- A first launch opens a "Start here" page and nothing else: `Cmd T` makes the first terminal beside it, and `Cmd Alt ←` comes back to it. "Help: open the welcome card" opens it again later.
- `Cmd /` lists every shortcut, searchable.
- "Help: open the docs" in the palette opens these pages inside the app, as a card with the page list beside it.
- "Help: open the changelog" in the palette shows what changed in each release, newest first, as a page card beside the one you are on. It is the same text as the what's-new sheet, in a card you can keep.
- `Cmd` + scroll zooms, `Cmd` + drag pans. Bare scroll and drag belong to the card under the pointer.
- `Cmd 2` fits every card in the window, `Cmd 1` fits the focused one.
- To answer an agent from your phone, install the [iPhone app](https://apps.apple.com/app/id6833690789) and run `ift phone add iphone` on the Mac. It prints a QR code the app scans. See [iPhone app](../phone/).
