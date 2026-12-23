<p align="center">
  <img src="assets/icon.png" width="128" height="128" alt="infiniterm's icon: four cards in a grid, bordered violet, yellow, red and green">
</p>

<h1 align="center">infiniterm</h1>

<p align="center">Terminal cards on an infinite canvas, with the state of every coding agent visible at a glance.</p>

<p align="center"><a href="https://infiniterm.app">infiniterm.app</a> &nbsp;&nbsp; <a href="https://infiniterm.app/guide/install/">Docs</a> &nbsp;&nbsp; <a href="https://github.com/ekinertac/infiniterm/releases/latest">Download</a></p>

![An infiniterm window with six cards: vim, an editor with a file tree and four agent sessions, their borders coloured by state: yellow for the one asking you something, violet for the one working, green and red](site/public/canvas.png)

## Setup

```sh
curl -fsSL https://infiniterm.app/install.sh | sh
```

Or with Homebrew:

```sh
brew install --cask ekinertac/tap/infiniterm
```

Or [download the DMG](https://github.com/ekinertac/infiniterm/releases/latest). macOS 13 or later on Apple Silicon. Free for personal use; paid work needs a licence, $29 per person, one time. Docs at [infiniterm.app](https://infiniterm.app).

## What it is

It started as a way out of iTerm2: fifteen tabs with splits in each, and finding one session among thirty meant opening them one by one. Here every session is a card on one canvas and keeps its place. With coding agents in those cards, you also could not tell which were working, which were waiting on you and which had finished, so each card's border says it: violet working, yellow waiting on you, red failed, green done. Claude Code, Codex, OpenCode, Pi and Cursor report through hooks; any zsh command reports too.

Nothing flashes, nothing steals focus, nothing sends a notification. You switch when you are ready.

- Terminal, editor, diff, transcript and browser cards on the same canvas, in groups and workspaces.
- Keyboard-first: `Cmd` is the app's, everything else goes to the shell untouched. Every action is a command in the palette.
- A native right-click menu on terminals, cards, the canvas, tabs, editors, the file tree and browser pages, with each shortcut at the right edge. Hold `Shift` to open it over a program that uses the mouse.
- Keybindings take a `when`, as in VS Code: `{"cmd+shift+e": {"command": "browser.leave", "when": "editorTextFocus"}}` binds a chord only while an editor is locked.
- Shells outlive the window: each card's shell runs under its own small daemon, so quitting the app keeps your work running.
- `ift`, the command line side: `ift file.rs` edits a file over the terminal you are in, `ift diff` opens your changes, `ift attach 7` reaches card #7's shell from any terminal, and `ift send 7 "ls" --enter` and `ift read 7` type into a card and read what it shows, so a script can drive your cards.
- Servers: `ift connect user@host` opens a second window whose terminal cards run on that server over ssh. The shells keep running when you close the window and come back when you connect again. Each host has its own canvas, settings and colour (a tinted title bar and a badge on its Dock icon). Terminal cards only so far; `--install` puts the server half on a Linux host.
- Joining: `ift join user@host` opens a window on the canvas another Mac already has, over ssh, with full control: you see its cards, agent colours and live terminals, and what you do happens there. It works when the host's app is closed (`ift serve` holds the canvas) and on a Linux server, and ssh asks its own fingerprint and password questions once.

Native Rust: gpui draws the canvas, `alacritty_terminal` parses the shells, and the system's own web view (WebKit) runs the browser cards. No Electron, no account, no telemetry; the one request the app makes on its own is the update check. Early, and in active development.

## Known issues

- **Claude Code's `/tui fullscreen` mode does not work properly here;** most of it misbehaves, and there is no fix planned. Use `/tui default`, which is the way to run Claude Code in infiniterm.

## Roadmap

Big items only, in rough order. No dates.

- **Done in 0.6.0:** `ift join`, a window on another Mac's running canvas, also with its app closed and for Linux hosts.
- **Done in 0.5.3:** `ift connect` for servers: terminals, colours, `--install` for Linux hosts, agent hooks over the connection.
- **Light mode:** the chrome follows a light theme. Today a light theme gives light cards on a dark chrome.
- **More agents:** Cursor (`ift install-cursor-hooks`) and Antigravity CLI (`ift install-antigravity-hooks`) are in.
- **Remote files:** editor and diff cards on a server's files, so `ift file` and `EDITOR=ift` work in a remote window.
- **Windows and Linux:** both build from the same source, with known gaps. Windows has an experimental download (`scoop bucket add infiniterm https://github.com/ekinertac/scoop-bucket`, then `scoop install infiniterm/infiniterm`, or the zip; not signed, tested on Windows 11 only, no in-app updates), and a Mac can join its terminal cards. Linux has an installer that works on Ubuntu 24.04 (x86_64), but the app has only been run on a machine with no screen. Neither has a browser card yet. Windows servers for `ift connect` wait for a session daemon there. macOS is the supported platform.
- **Editor palette:** go to file and pick a syntax from inside an editor card.
- **Done: an iPhone app.** [infiniterm for iPhone](https://apps.apple.com/app/id6833690789) is free on the App Store: see your cards and their agent state, and answer an agent from your phone. See [the guide](https://infiniterm.app/guide/phone/).

## Building from source

Needs Rust.

```sh
make run          # build, bundle, launch on a scratch data dir
make run-clean    # the same with empty settings, as a new user sees it
make check        # fmt, clippy, tests
make release      # optimised bundle in target/bundle/infiniterm.app
```

See `CONTRIBUTING.md` before a pull request, and `CLAUDE.md` for how the code is laid out and why.

## License

Source-available, not open source. You can read, build and change it and run it on your own machines for free for personal use. Using it for work, freelance included, needs a licence, $29 per person. You cannot hand a build to anyone else; the official builds and the `ekinertac/tap` cask are the only ones. Full terms in `LICENSE.txt`.

The bundled `assets/fonts/SymbolsNerdFontMono-Regular.ttf` is from [Nerd Fonts](https://github.com/ryanoasis/nerd-fonts), MIT, licence beside it.
