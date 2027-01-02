# Changelog

What changed, for someone who uses the app. Build numbers are commit counts, the number in the status bar.

How this file is kept: work that has shipped to `master` but not to a release goes under **Unreleased**, one section per day, newest day first, written when it ships. At a release those days fold under the version's heading. Everything before this file existed (2026-09-26) is summarised by release and then by area rather than by day, because the busiest days had forty to sixty commits.

## Unreleased

### 2027-01-02

- Swap any two cards: select both and press `Cmd Alt Shift S`, or pick Swap the Two Cards in the right-click menu. Each card takes the other's place and size, however far apart they are. `Cmd Z` undoes it.

## 0.6.25 (build 1922), 2026-12-29

### 2026-12-29

- Fixed: bold text in a terminal that had the same colour as the text before it was drawn in the normal weight, so Claude Code's bold sentences looked plain; and selecting a word inside bold text made the text after the selection bold instead. The same happened to bold words on a page card and italic words in an editor.

## 0.6.24 (build 1919), 2026-12-29

### 2026-12-29

- Shift+drag on empty canvas draws a new terminal card: a terminal opens in the rectangle when you let go, on the grid and at least the smallest card size. A rectangle over a card makes nothing. Shift+drag used to add to the selection; Cmd+click still adds a card to it or takes one out.

### 2026-12-26

- Fixed: on a Linux server, `ift serve --stop` could not find an `ift serve` that had run for weeks, and `ift serve --detach` started a second one. Its pid file and log were in `/tmp`, which the system cleans; they are in the data folder now (`~/.local/share/...`). A serve started by an older version is still found.

### 2026-12-24

- Cmd+Alt+click on a path in a terminal shows the file selected in its folder in the Finder, instead of opening it. Cmd+click still opens it.
- New palette command "Git: open the repository on GitHub": the GitHub page of the repository the focused card is in, in your default browser. Shift+Enter on it in the palette opens it in a browser card beside the card instead. A terminal in a repository also has "Open on GitHub" in its right-click menu.

### 2026-12-23

- Fixed: after Cmd+1 on a card you had made bigger than the default size and then split, moving between its halves moved the view onto the half. The view now stays on the whole card, as it already did for a card of the default size.

## 0.6.23 (build 1906), 2026-12-14

### 2026-12-14

- New palette command "UI theme: open the file, beside the defaults": the ui theme in force (for example `ui-themes/my-theme.json`) opens in an editor card next to `default.json`, which lists every key with its default. Before, the file could only be opened by its path.

### 2026-12-13

- Swift files are highlighted in an editor card, with "Swift" in the status bar and `//` for Toggle Comment. Before, a .swift file opened as plain text.
- Fixed: `--help` (or `-h`) after `ift install-skill`, `ift install` or any `ift install-*-hooks` command prints that command's help and changes nothing. Before, the flag was ignored and the command ran, installing the skill or rewriting the agent's hook settings.

### 2026-12-10

- With several terminal cards selected, what you type goes to all of them: text, Enter, the arrows, Ctrl+C and a paste. The status bar says "typing to 4 cards" while it is so. Copy and cut still act on the focused card alone, and Cmd shortcuts are the app's as before.

## 0.6.22 (build 1901), 2026-12-09

### 2026-12-08

- `ift install-skill` installs an infiniterm skill for Claude Code (and for Codex and Pi when they are set up), so a coding agent in a card knows it can list cards, read and type into other cards, and open editor, diff and browser cards with `ift`. The skill runs `ift skill`, which prints the guide from the installed ift, so it always matches that version: how to send Enter to an agent, why never to send Ctrl-D, and which commands to ask you about first.
- With more workspaces than the title bar is wide, the tabs scroll sideways: a two-finger swipe or the mouse wheel over them moves the row. The "+" stays at the row's end, and switching workspace (a click, Ctrl+digit, a new workspace) brings its tab into view. Before, the tabs past the window's edge could only be reached by making the window wider.

### 2026-12-07

- A new card (Cmd+T) goes into the group of cards you pressed it on: the cards next to each other, one gap apart, around the focused card. It fills a hole there first, then grows that group right and down. Before, it went into the first free place of the whole workspace, which after moving a group of cards around could be anywhere. With no card focused, it is placed as before.
- Right-clicking an editor tab offers Reveal in Finder, Copy Path and Copy Relative Path for that tab's file, the same rows the file tree has. They are left out for an untitled tab, and Copy Relative Path is left out for a file outside the card's folder.

### 2026-12-04

- A program that asks for every mouse movement (Claude Code in `/tui fullscreen` does) now gets the movement it asked for: the pointer dragging with a button held, so selecting text inside it works, and hovering with none. Before, only clicks and the wheel reached it. A program that asked to be told when its card gains or loses the keyboard (focus events, which Claude Code's fullscreen mode also asks for) is told now too.

## 0.6.21 (build 1884), 2026-12-02

### 2026-12-01

- Windows (experimental) installs and updates with Scoop: `scoop bucket add infiniterm https://github.com/ekinertac/scoop-bucket`, then `scoop install infiniterm/infiniterm`. This adds a Start menu shortcut and puts `ift` on your `PATH`. The build is still not code-signed.
- `ift card reopen` reopens the last closed card on the workspace it was closed from, without moving the view. The iPhone app can use it to bring back a card closed by mistake.
- Notifications (ntfy and the iPhone app) name a card you never renamed the way the card does, for example by its Claude session or its folder, instead of only by its number.

## 0.6.20 (build 1875), 2026-11-30

### 2026-11-26

- A phone or other `ift join` window no longer freezes on a card while the Mac window is minimised, on another Space or covered by other windows. Before, the card's terminal stopped updating there (and in the snapshot a rejoin received) until the Mac window came back, though its state colour still changed.

### 2026-11-25

- "Canvas: tidy the cards into a block" tidies only the selected cards when two or more are selected, and the whole workspace otherwise. The selected cards are packed starting at the selection's own top-left corner and every other card stays where it is. If the block would land on a card that is not selected, it moves to the nearest free place. A group or split cluster moves as one only when all of it is selected. Cmd+Z puts the cards back.
- Fixed: with several cards selected, the size picker (Cmd+Alt+S) rows "Full: the default size", Half, Quarter and Double resized only one card. They now resize every selected card, reflowed so nothing overlaps, and Cmd+Z puts them all back in one step.
- Fixed: after the app restarted, a card running a long Claude Code session could lose its scrollback: the mouse wheel was sent to the program as arrow keys ("scroll wheel is sending arrow keys") and PgUp/PgDn did nothing. A card now comes back in the screen mode and with the mouse reporting its program had. Cards that already have the problem get the fix when you close and reopen them.
- New debug command "Debug: scatter the cards over the canvas" throws the cards of the workspace about at random, to have a mess to tidy. Cmd+Z puts them back.
- Fixed: tidy twice swapped some cards and left others in place. The block now fills row by row in the order you read the cards, so a second tidy changes nothing.
- Fixed: tidy left too much space between cards that are not the default size. Cards are now packed exactly one gap apart (`cards.gap`).
- The Linux installer's closing message no longer tells you to run it again to update: it says the app updates itself, and that only a host running `ift serve` with no window needs the installer again.

## 0.6.19 (build 1860), 2026-11-25

### 2026-11-25

- Fixed: with a diff card open, a `git commit` or `git add` in that repository could fail now and then with "index.lock: File exists". The diff card's background check no longer locks the repository.

- The palette lists the hosts you have joined: "Join: connect to host…" shows every host `ift join` has reached, the last joined first, and joins the one you pick, as if you had typed `ift join` with the same options. "Join: forget host…" takes one off the list. Neither has a key; bind `join.connect` or `join.forget` in keybindings.json for one. A host joined before this version is listed by its folder name until you join it once more.
- On Linux, an install made with install.sh now updates itself like the Mac: a new release is downloaded and checked in the background, and a restart (or "App: install the downloaded update and restart", or Update in the iPhone app) switches to it. Your shells keep running through it. A Homebrew install still tells you to run `brew upgrade`, and a host running `ift serve` with no window is updated by running install.sh there. Restarting the app on Linux works now too. `ift update status --method` also says how the install is updated (app, install.sh, brew or none).
- A phone that opens a terminal card can size the shell to its own screen while you type on it, without changing the card on your canvas: the card shows the smaller grid inside its frame, with a thin line where it ends. A key, click or paste in the card on the Mac gives it its own size back at once, and so does the phone leaving. On a host running `ift serve`, the last phone to type keeps the size until it leaves. Needs an iPhone app update that uses it.

### 2026-11-24

- The app uses much less memory when most of your terminals are quiet. A terminal that has printed nothing for 30 seconds keeps its scrollback in a compact form and gets it back, unchanged, as soon as it prints, or you scroll, search or select in it. The copy the app keeps of every terminal for windows that may join does the same. With 27 terminals of 4,000 lines each, memory went from about 990 MB to 260 MB. The scrollback length is the same as before.
- Fixed on Windows: the editor's file tree now shows git marks (modified, new, ignored). Windows paths use backslashes and matched none of git's rows, so the tree never showed any.
- The settings window is on by default: Cmd+, opens it instead of settings.json. Set `ui.settings` to `false` to have Cmd+, open the file again. The palette has "App: open settings window" and "App: open settings.json", so either one is a command away whichever way it is set.
- Fixed: a file git ignores (a `.env`, build output) no longer shows a green "added" bar on every line in the editor's gutter. It gets no gutter, like a file outside any repository.
- Fixed: after a file open in the editor changes on disk and that change is committed (an agent's edit and its commit, for example), the gutter goes back to showing what differs from the commit. Before, the bars marking the change stayed until "Editor: accept the changes since the file changed on disk" was run.
- Fixed: a diff card (`ift diff`) keeps up with the repository. A commit takes the committed files off its list and out of the diff on show, and a file changed, staged or created elsewhere joins the list, within a couple of seconds (about ten for a host's files). Before, it only noticed a change to the file it was showing, and needed Cmd+K or reopening for anything else.

### 2026-11-22

- A terminal card opened while the window is minimised (by `ift` or from the phone) starts its shell at once, instead of waiting for the window to come back; the phone no longer shows "starting on the Mac" meanwhile.
- New setting `terminal.linkPrefixes`: hyperlinks a program prints to another app's links become clickable when they start with one of these, e.g. `["obsidian://open"]` makes links to Obsidian notes open in Obsidian on Cmd+click. The prefix decides how much is allowed: `obsidian://open` opens notes only, while `obsidian://` would allow every Obsidian action. Web addresses stay links as before, `file:` and `javascript:` links never are, and the default (empty) changes nothing.

## 0.6.18 (build 1806), 2026-11-22

### 2026-11-21

- New ui theme key `tab.separatorAroundActive`: `true` draws the workspace tab separator (`tab.separator`) on both sides of the chosen tab too. Off by default, so the look does not change; card tabs are not affected.
- A Claude Code card turns yellow the moment Claude asks for permission, instead of about 6 seconds later. Run `ift install-claude-hooks` again to add the new hook (`PermissionRequest`); it is safe to run twice and leaves your other settings alone.
- A permission prompt you answer within 6 seconds no longer sends a phone notification; one left longer still does, once. The card on the Mac still turns yellow at once.
- A settings window, off unless you turn on `ui.settings`: Cmd+, then opens a window with every setting by section, a search field across all of them, and a Reset button on the ones you changed. Tick a checkbox, pick from a list or type a number, text or colour (Enter applies it); the change lands in settings.json at once with your comments kept, and a value the app would refuse is refused with the reason. Fonts, the terminal theme and the ui theme are picked from a list you can filter by typing, the starting folder from the system's folder panel, and environment variables, rulers and your own search engines are edited one row at a time with Add and a remove button (a search engine says what it still needs before the browser uses it). The window opens where you left it. Its UI Theme page edits the look in your ui theme file (colours, bars, tabs, card header, background pictures, fonts) with the same controls, and a value the theme would refuse is refused with the reason; while the built-in look is in use, "Make a copy" makes a theme of your own and switches to it. "App: open settings.json" in the palette opens the file either way.

### 2026-11-20

- A saved workspace can keep the agent sessions running in its cards, so Claude Code (or Codex, OpenCode, Cursor, Antigravity) picks up where it was after you open the workspace again. Turn on `cards.savedWorkspaceKeepsAgentSessions` and "Workspace: save as…" keeps them. A card opened from such a workspace starts a new shell that shows the resume command, and pressing Up then Enter runs it. Nothing starts by itself.
- Fixed: a `claude -p` that a hook or script runs in the background while Claude Code is open in a card (to title the session, for example) no longer changes that card. Before, it reset the card's colour mid-turn and replaced the session the card resumes with one that cannot be resumed ("No conversation found"). A `claude -p` you run yourself at the prompt still colours its card.

### 2026-11-19

- The editor can check spelling on the Mac: turn on `editor.spellcheck` and misspelled words in plain text and Markdown files, untitled editors and the editor `EDITOR=ift` opens (Claude Code's Ctrl+G, `git commit`) get a wavy red underline. Code, Markdown code blocks and inline code, URLs, paths and identifiers are not checked. Right-click a misspelled word for suggestions, Learn Spelling and Ignore Spelling; the palette has the same as commands, plus "go to the next misspelled word". It uses the system's dictionaries and checks a text in its main language, so a Mac set up with several languages still catches typos.

### 2026-11-17

- `ift connect <host> --install` as a user other than root now puts `~/.local/bin` on the host's login PATH when the shell's profile does not already, so `ift` typed on the host (`ift phone add`, the hook installers) is found after a new login. It adds one marked line to `~/.profile`, and to `~/.bash_profile` or `~/.zprofile` if you have them, and says which files it changed. A profile that is a symlink (into a dotfiles repo, say) is left alone, and `ift` prints the line to add there yourself.
- `ift phone add` warns when the pairing code holds only this machine's bare hostname (no `--host`, no Tailscale name), which a phone usually cannot reach, and says to pair again with `--host <address>` or to join Tailscale.
- Fixed: on Linux, a phone paired with `ift phone add` keeps working after an update. It used to be tied to the `ift` of the version it was paired with, so it kept running the old one and stopped working once an update removed that version. A new pairing uses the installer's `~/.local/bin/ift`, and `ift phone list` names any phone paired the old way, with the commands that pair it again.
- Fixed: while you zoom the canvas, a browser card's page now keeps up with its border. Before, zooming in left the page drawn small in the card's top-left corner for a moment before it filled the card. During a zoom the card shows a picture of the page, and the live page is back a moment after you stop.
- Fixed: a locked browser card in the fit-all view (Cmd+2, or any zoom far enough out that the page shows as a picture) now unlocks with Escape twice, and the app's keys work there again. Before, those keys went nowhere until you clicked another card.

## 0.6.17 (build 1753), 2026-11-17

### 2026-11-17

- Chromium is gone from the app. Browser cards on the Mac use the system's own WebKit only, and the app is 317 MB smaller (about 50 MB instead of 367 MB). What you lose: the Claude in Chrome extension in browser cards (and `ift install-extension`, which now says so and exits 2), the DevTools card (the DevTools command now tells you to use Safari's Develop menu), and the Google sign-in workaround. The setting `browser.engine` is removed; a settings.json that still has it keeps working, the key is ignored.
- On Windows and Linux a browser card now says "Browser cards are not available on this system yet." Chromium was the only engine there, and there is no replacement yet.
- Fixed: on macOS 27.2 the window could not be dragged by its title bar. Dragging the empty part of the bar moves it again; dragging a workspace tab still reorders tabs and never moves the window.
- Cmd+Ctrl held with a two-finger scroll now pans the canvas, in every direction, the content following your fingers, over any card including a browser card. It is listed in the shortcuts panel (Cmd+/). Before, Cmd+Ctrl with a scroll zoomed.
- Fixed: with `browser.engine` set to `"webview"`, Cmd+click and middle-click on a `javascript:` or `data:` link no longer open a tab; only web, file and `about:` addresses do, and another app's link still asks first.
- Fixed: with `browser.engine` set to `"webview"`, Cmd+click, Cmd+Shift+click and middle-click on a link open it in a new tab of the card, as they do with Chromium (before, the page navigated in place). A drag with Cmd or the middle button still pans the canvas.
- With `browser.engine` set to `"webview"`, the status bar shows one readout for every download in progress, for example "2 downloads, 41%": the count, and the bytes received over the bytes expected across all of them. A download whose size the server did not say counts in the number and not in the percent. The readout is gone when the last download finishes, fails or is cancelled.
- Fixed: with `browser.engine` set to `"webview"`, pressing Escape twice quickly now gives the keyboard back from a focused browser card, as it does with Chromium (400 ms between the presses). One Escape still reaches the page. Cmd+Escape leaves the card too.
- On the Mac, browser cards now use the system's own WebKit by default, and the app no longer starts Chromium at all unless `browser.engine` is `"cef"` (restart after changing it). Before, Chromium started with the app even when every card used WebKit. With no browser card open the app runs no helper processes. Sign in once again on each site: WebKit keeps its own cookies. The Claude in Chrome extension does not run in WebKit cards; set `browser.engine` to `"cef"` to keep it for now.
- With `browser.engine` set to `"webview"`, pages see Safari's user agent (WebKit's own string plus `Version/N Safari/605.1.15`), and a card keeps its sign-ins, cookies and local storage across restarts in a store that belongs to that data folder, apart from Chromium's and from any other instance's. Sign in once again on each site after switching engines.
- With `browser.engine` set to `"webview"`, the page features of a browser card work: find in page (with the count and Enter to step), the right-click menu (links, copy, tabs), a link to another app asks before it opens (`slack:`, `mailto:`), a page's `window.open` opens a tab and its `window.close()` closes it, and a download is saved in Downloads under its own name (never over a file) with a note in the status bar. DevTools on a webview page says to use Safari's Develop menu.
- With `browser.engine` set to `"webview"`, the canvas gestures work over a page: Cmd+scroll zooms, Cmd+drag and middle-drag pan, a pinch zooms, and a plain scroll still scrolls the page. The first click on an unfocused card only focuses it, a card or the palette drawn over a page covers it properly, and Cmd chords (Cmd+T, Cmd+W, Cmd+Shift+P) work while the page has the keyboard. Typing, dead keys and input methods stay in the page.
- New setting `browser.engine`: `"webview"` makes browser cards use the Mac's own WebKit instead of Chromium (macOS only, a work in progress; `"cef"` stays the default). A card keeps the engine it was opened with. The webview engine follows the canvas zoom, shows a still picture of the page when you zoom far out, drag a card or open the palette, and keeps its sign-ins apart from Chromium's, so you sign in again once on each site. This first step has no find in page, right-click menu, downloads or DevTools yet, and a click on the page does not focus the card.

## 0.6.16 (build 1718), 2026-11-16

### 2026-11-16

- The Linux installer names any system library the app needs and the machine lacks (stock Ubuntu desktop has no `libxkbcommon-x11-0`), with the `sudo apt install` line that adds it. Before, the app just did not open.
- Fixed: on Linux under GNOME, the dock showed the running app as "Unknown" with a blank icon instead of infiniterm.
- Fixed: `ift join` and `ift connect` to a Linux machine installed with `install.sh` said "iftd is not installed on the server".
- The app uses less CPU when nothing is happening and no browser card is open. It used to wake up 250 times a second to service the built-in browser engine even when there was no browser card; it now does so only when the engine asks, about 30 times a second. Browser cards work as before.
- On the Mac, the app no longer runs `ps` and `lsof` every 750 ms to find what each card is running and in which folder. It reads the same information directly, which saves about a tenth of a CPU core for as long as the app is open. The card labels, directories and the ssh host show as before.

### 2026-11-15

- The editor's file tree can show git status: a letter beside each changed file (M, A, U, R, ! for a conflict), changed names in colour, a dot on folders with changes inside, and ignored files faded. Turn it on with `editor.explorer.git`.
- The editor can have its own font: `editor.fontFamily`, `editor.fontSize`, `editor.fontWeight` and `editor.fontWeightBold`. Any you leave out follow the terminal's.
- Alt+Z (Editor: Toggle Word Wrap) wraps or unwraps long lines in the current editor tab.
- A saved workspace can be deleted: "Workspace: delete saved…" in the palette lists them and asks before deleting the one you pick, and `ift workspace delete <name>` does the same from a script or the iPhone app.
- Fixed: a card you could not see (in another workspace, or off screen) that printed anything made the app redraw 120 times a second until you looked at it. On a canvas of 31 terminals this used about 38% of a CPU core with nothing on screen moving; it is now about 6%.

### 2026-11-14

- `ift move <card> <workspace>` moves a card to another workspace without leaving the one on screen, and `ift card protect <card> on|off` locks or unlocks a card without going to it. The iPhone app can do both.
- `ift workspace saved`, `ift workspace save <workspace> <name>` and `ift workspace open <name>` list, save and open saved workspaces from a script, and let the iPhone app do the same.
- Fixed: in a joined window (`ift join`), a program that asks the terminal for its colours before it opens a pager, as `bat` does, no longer ends with a screen that clears and a lone `:`. The joined window used to answer that question a second time, and `less` took the answer as keys. Both the host and the joined window need this update; an older host keeps the old behaviour.

### 2026-11-13

- `ift clear-state <card>` clears a card's state colour without going to the card, and the iPhone app can now clear a done card from its long-press menu.
- Ctrl+Tab rows no longer take their agent state's colour unless you turn on `ui.switcherStateColors`; the dot beside each row still shows the state.

## 0.6.15 (build 1679), 2026-11-13

### 2026-11-13

- A Mac can now join a window on a Windows PC: `ift join <host> --ift C:/path/ift.exe` shows the Windows app's terminal cards, settings and keybindings, and what you type runs in the PC's PowerShell. Other card kinds, `ift serve` and shells that outlive the Windows app are not part of this first version.

### 2026-11-12

- `ui.backgroundImageFit` has a new value, `"tiled"`: the background picture is drawn at its own size and repeated from the top-left corner until it fills the window, like a pattern.
- After a click on a file or folder in an editor's file tree, Up and Down move through the tree. A clicked file opens and the tree keeps the keys; click into the text, or press Escape, to type in the file.
- The file tree beside an editor now scrolls with the mouse wheel or two fingers, so the files at the bottom of a long folder can be reached without the arrow keys.
- New editor settings, all off until you turn them on in settings.json: `editor.highlightOccurrences` washes the other places the word under the caret appears, `editor.indentGuides` draws a faint line per indent level (brighter for the block the caret is in), `editor.stickyScroll` pins the first line of the function, type or heading you are scrolling through at the top of the card, `editor.smoothCaret` makes the caret glide, `editor.rulers` draws lines at the columns you list (for example `[80, 120]`), `editor.whitespaceInSelection` shows a dot for each selected space, `editor.autosave: "focusChange"` saves an editor's changed files when you move to another card or leave the text, and `editor.trimTrailingWhitespaceOnSave` and `editor.insertFinalNewlineOnSave` tidy the file when you save.
- In an editor, Ctrl+Shift+Right selects the word under the caret, then the expression, the statement, the block and the function around it, one press at a time. Ctrl+Shift+Left steps back. Both are in the palette as "Editor: expand selection…" and "Editor: shrink selection back".
- When an agent or another program adds or removes lines above the caret in a file you have open with no unsaved changes, the caret and the view now stay on the same code instead of the same line number.
- "Git: switch branch…" in the palette and Switch Branch in the terminal menu now list only local branches. Set `ui.hideRemoteBranches` to `false` in settings.json to list the remote branches again.
- Each terminal's background process (the one that keeps your shell alive across restarts) uses about 2 MB less memory once the terminal has printed more than 4 MB. Terminals started before the update keep the old process until they are closed.
- The zsh completion for `ift` now completes hosts the way `ssh` does. `ift join <Tab>` and `ift connect <Tab>` offer the Host aliases of `~/.ssh/config` and of the files it includes (OrbStack's, for one), then the known hosts without their bare IP addresses, and complete `user@host` too. `ift phone add --host` takes the same list, `ift phone remove <Tab>` the paired phones, and `ift browse` completes files. Run `ift install` once after updating to write the new completion.

## 0.6.14 (build 1630), 2026-11-12

### 2026-11-12

- Zooming no longer makes the app use more and more GPU memory. Every frame of a zoom used to store a new copy of each visible letter, and the copies stayed until you quit: a window open for a day held about 290 MB. Text is now drawn from a small set of sizes while you zoom and at its exact size once you stop. In a test with seven cards and eight zoom passes, GPU memory ended at about 85 MB instead of 320 MB, and zoom frames took less than half as long (7.6 ms instead of 18 at the 95th percentile).
- Drag a card by its label or frame onto another workspace's tab to move it there. The tab lights up while the card is over it, and the ghost on the canvas goes away. It is the same move as "Card: move to workspace…" in the palette: the card takes a free slot in the other workspace and you stay where you are. A selection of several cards, or a group dragged by its name tab, moves together. Escape cancels, and a drop on the tab of the workspace you are in is a normal drop on the canvas.
- On Windows, `ift` now works inside every card with no setup: the app puts its own folder first on each card's PATH when the card starts. Your own PATH and the registry are not changed, and `ift install` still only tells you which folder to add if you want `ift` in other terminals. It works in PowerShell 7 and in Windows PowerShell 5.1.

### 2026-11-11

- A tab that a page opened (a login popup, a `target=_blank` link) now closes when its page calls `window.close()`, as in Chrome, so a sign-in popup that closes itself no longer leaves an empty tab behind. A tab you opened yourself, and the card's first tab, ignore `window.close()`.

- A terminal card's right-click menu has a "Switch Branch" submenu listing the branches of the repository the card is in, the current one greyed, the remote ones after a line. Picking one switches to it as the palette's "Git: switch branch…" does. In a folder that is not in a git repository the menu shows "Git Init" instead, which makes one there.
- Fixed: a terminal card whose shell died along with its background process no longer sits on "attached from outside (ift attach)" until a restart. Within a second it starts a fresh shell in its folder with its last screen above, as a restart would.
- New in the command palette: "Git: switch branch…" lists the branches of the repository the focused card is in, the current one first, then remote branches that have no local branch yet. Picking one switches to it; picking a remote branch makes a local branch that tracks it. When git refuses, because uncommitted changes would be overwritten, its message shows in the status bar and nothing changes.
- Fixed: a joined window (`ift join`, the phone) now keeps the links in the output a card showed before it joined. Links whose text is not the address, as `ls --hyperlink` and `gh` write them, used to come back as plain text.
- The Ctrl+Tab card switcher says more about each card. A folder editor shows the folder's name without the trailing `/` and the file open in it; a browser shows the page's title next to its host; editors, browsers, diffs, transcripts and pages name their kind on the right. A card whose agent is working, waiting, failed or done carries that colour across its row as well as its dot. With a ui theme's tab or header icons on, each row shows the program's icon too.
- A browser card now asks before it sends you to another app's link. A page that goes to `slack://` (Slack's magic login), `zoommtg:`, `mailto:`, `tel:`, `spotify:` and the like used to end on Chromium's "This site can't be reached" page. Now the card keeps the page it was on and asks "open slack://… in its app?"; Enter opens the app macOS has registered for it, Escape does nothing. A link nobody owns says "no app on this Mac opens … links". It asks every time, because a page can redirect to an app without a click.
- Each PowerShell card now keeps its own history file, like a zsh card: a new card does not open with every other card's past, and a card that ran Claude gets its `claude --resume` line back after a restart. Nothing to set up; PSReadLine saves to the card's file. This works in Windows PowerShell 5.1 too, the PowerShell that ships with Windows and the one a card gets when PowerShell 7 is not installed; the colours from the command marks work there as well.
- Fixed: "App: restart" and the update restart now bring the app back while a joined window (`ift join`) is open. Before, the app quit and the restart only put the joined window in front, so you had to close it and open infiniterm by hand.
- A workspace tab you are not on now shows the icon of the card you left it on. It used to show its first card's, so a workspace with a browser card top-left wore a globe even when you had left it on a terminal.
- Hovering a tab on an editor or browser card shows its full name, which the tab cuts short with "…". A ui theme can add the file's path or the page's address as a second line with `cardTab.hoverDetail: true`.

## 0.6.13 (build 1578), 2026-11-11

### 2026-11-11

- `ift phone add` now works on a Mac with Tailscale SSH on. Tailscale SSH owns port 22 on the tailnet address and ignores `authorized_keys`, so a paired phone stalled there. `ift phone add` detects it, forwards a tailnet port (2222, or the next free one) to the Mac's own ssh with `tailscale serve`, and puts that port in the QR code. It says that ssh password login is then reachable on that port from your tailnet. `ift phone remove` of the last phone closes the port. `--port <n>` skips the forward.
- In a joined window, a card you move, resize, swap or regroup no longer jumps back and then moves again when the host answers. The card stays where you put it until the host's canvas has it, or for 5 seconds if the host never agrees. Cards you did not touch follow the host as before.
- Fixed: the app no longer stops for about a third of a second every 2 seconds with several editor tabs open. The editor's git marks are now read in the background, and only after a commit, a branch change, a stage or an edit of the file (#717).
- A PowerShell card now colours like a zsh card: a command that fails turns it red, one that runs five seconds or more shows working and ends green, and Ctrl+C is not a failure. The card's folder follows `cd` too, with or without oh-my-posh. The marks load after your profile and wrap your prompt, so it looks and behaves as before. Windows PowerShell 5.1 and `cmd` are not covered yet.
- A card's folder now follows the shell's own report (OSC 7, which oh-my-posh and many other prompts write with every prompt). On Windows the app cannot read another program's folder, so a card there kept the folder it opened in; now it follows `cd`. A report from a shell on another machine, over ssh, is ignored.

### 2026-11-10

- `ift phone add <name>` pairs the iPhone app with this Mac: it makes a key for that phone, adds it to `~/.ssh/authorized_keys` limited to the few commands the app runs, and prints a QR code the app scans. No key to copy by hand, and nothing new listens on the Mac: the phone uses the Mac's own ssh (Remote Login must be on). The code holds the phone's private key, so only show it to the phone. `ift phone list` shows the paired phones and `ift phone remove <name>` takes one out.

- Restarting the app (App: restart, or to install an update) now tells the phone and other viewers joined to this Mac first, right before it quits. A viewer that knows the message can say the Mac is restarting instead of showing a lost connection.
- `ift read <card> --ansi` prints what a card's terminal shows with its colours: every stretch of text starts with an escape sequence that carries its own colour, bold, italic and underline, so a script or a viewer can draw the screen as it looks. It reads the screen only, so it does not go with `--all`; `--lines N` works with it. Plain `ift read` is unchanged (#713).
- With `tab.icons` on, a workspace whose focused card is an editor shows a file icon on its tab, and a browser card a globe, where both showed the shell's icon. The card header follows with `card.headerIcons`. A theme sets its own with the `editor` and `browser` keys of `tab.iconMap`, or `editor.svg` and `browser.svg` in the image style.
- In a browser card you can now drag across a page's text to select it, then copy it with Cmd+C. Before, a drag selected nothing.
- Clicking "+" on a browser card's tab strip now opens the address bar on the new tab, as Cmd+T does. Before, it left a blank page with nowhere to type until you pressed Cmd+L.
- The editor's file tree no longer lists `.DS_Store`, the file Finder leaves in every folder it opens. Other dotfiles are still listed.
- A workspace can be saved under a name and opened again later. "Workspace: save as…" in the command palette keeps the workspace you are on: its cards where they are, each terminal's directory, each editor's open files, each browser's page, and its groups. "Workspace: open saved…" lists what you saved and opens the one you pick as a new workspace, each terminal a fresh shell in its directory. Saving under a name you already used asks before it replaces that one; opening the same one twice gives two workspaces.
- New setting `editor.explorer.icons` (off by default) shows icons in the editor's file tree: a closed or open folder where the arrow was, and an icon for each file's type, the ones VS Code's Material Icon Theme uses.
- Toggle Comment in an editor card is now a command: the palette lists it as "Editor: Toggle Comment" with Cmd+/ beside it, and `keybindings.json` can give it another chord. It comments or uncomments the lines under every cursor at once, not only the main one, as one undo step. CSS, HTML, Svelte and Markdown lines are now wrapped whole, `/* line */` and `<!-- line -->`; before they got only the opening mark.
### 2026-11-09

- An editor card opened on a folder shows the folder's name over the file tree without a trailing slash: `infiniterm`, not `infiniterm/`.
- The tabs on editor and browser cards now look like the workspace tabs: the same size, padding, rounded corners and fill. A ui theme can style them with `cardTab.*` keys, the same keys as `tab.*` (`cardTab.background`, `cardTab.activeBackground`, `cardTab.gradient`, `cardTab.opacity`, `cardTab.border`, `cardTab.activeBorder`, `cardTab.separator`, `cardTab.radius`, `cardTab.paddingX`), so the same values make both alike. A folder editor's name over its file tree matches the tabs beside it.

## 0.6.12 (build 1466), 2026-11-09

### Cards and ift

- New `ift browse <file or address>...` opens each in a browser card, beside the card you ran it in, and returns at once. `ift browse index.html` opens a local page, `ift browse http://localhost:5173` an address. A path that does not exist is refused with a message. `ift <path>` is still the way to edit a file.
- When the app opens, and when you join a host, every workspace now opens at the Cmd+2 view: all its cards in view, with its first card focused unless it remembers one. Before, each workspace opened at the view it was saved with, and you pressed Cmd+2 on each. It happens once per workspace per launch; a workspace you zoom in on keeps your view when you come back to it. In a joined window the fit is the window's own, not the host's view.
- "Restart to update" in the status bar now names the version and the build, like `Restart to update 0.6.10 (1417)`, where it showed only the build.
- Restarting to install an update now restarts the joined windows open on this Mac too, so they come back on the new build as the same viewers of the same hosts. Before, a joined window kept running the old build until you restarted it by hand.

### Search and the address bar

- The command palette, the shortcuts panel and the settings completion now find a word in either spelling: typing `color` finds the rows that say "colour", and `maximize` finds "Maximise". The matched letters are marked on the label as written. `ift license` runs `ift licence`; before, it opened an editor on a new file called `license`.
- The browser card's address bar (Cmd+L) opens a file or folder that exists on this Mac as a `file://` address: `/Users/me/site/index.html`, `~/site/index.html`, or a name relative to the focused terminal card's folder. Before, a path became a Google search and `index.html` became `https://index.html`. A path with spaces works. A name that is not there behaves as before.

### Phone and agents

- A long command in a card that once ran Claude Code (a `brew upgrade`, a `git pull`) now shows its own program icon on the workspace tab and card header, not the agent icon.
- A card now has to stay done for 20 seconds before the phone gets "is done" or lists it. Claude Code ends a turn while background subagents run, and the next turn starts a moment later, so the phone used to get a false "done" at every wait. The card colour on the Mac still turns green at once.

### Looks and keys

- A ui theme can set the canvas colour behind the cards with `canvas.background`, a colour like `"#121119"`. Without it the canvas keeps its built-in colour. The bars' and tabs' `"canvas"` value follows it.
- Cmd+Ctrl+Space opens the emoji panel from an editor or browser card you are in, and the emoji lands at the caret. In an editor you are not in, the panel opens and a notice says to click into the text first.
- A ui theme can set the card edges: `card.border` for a resting card and `card.activeBorder` for the focused card's ring (a colour or `none`), with `card.borderOpacity` and `card.activeBorderOpacity` to fade them. Unset keeps today's look.

## 0.6.11 (build 1433), 2026-11-08

### Notifications

- The phone's list of cards (its widget and badge) now follows the `notify.*` settings: with `notify.done` off, a done card is not listed, and nothing is sent for it. `notify.skipWhenFocused` still holds back banners only.
- The infiniterm iPhone app can now get a push when a card is waiting, fails or finishes, even with the app closed, and its badge and widget follow the cards. The phone sets itself up over ssh with the new `ift push add`; `ift push list` shows the phones and `ift push remove <id>` removes one. It uses the same `notify.*` settings as ntfy. The pushes go through a relay that sees card and workspace names and the Mac's computer name on the way.

## 0.6.10 (build 1417), 2026-11-08

### Status bar and ift

- `ift update status` prints the app's update state on one line: `off`, `checking`, `current`, `ready` (a download waits for a restart) or `available` (Linux) with the version and build after a tab, or `failed` with the reason. A script that runs `app.update.check` with `ift run` can now tell when `app.update.install` will work.
- The status bar now shows the version beside the build, like `0.6.9 · build 1403`. New setting `ui.hideVersion` hides the version, as `ui.hideBuildNumber` hides the build.

### Cards

- "Card: copy size" and "Card: paste size" in the palette make cards the same size. Copy remembers the focused card's width and height; paste gives them to the focused card, or to every card of a selection. The cards are placed like the Cmd+Alt+S size rows place them, so none lands on another, and one Cmd+Z undoes the paste. Paste is greyed until you copy a size, and the size is forgotten when the app quits. No default keys: bind them in `keybindings.json`.
- Cmd+W on more than one selected card now asks "close N cards?" first. Cmd+A with the keyboard not in an editor selects every card of the workspace, and the next Cmd+W closed them all, shells and Claude sessions with them. One card, and a split pair, close as before.

### Joined window

- Cmd+Z after a close now brings back the host's own card. A terminal comes back with its running session (the host keeps a closed shell for a while), where before it came back as a fresh shell; an editor card comes back too, where before the host refused it and it vanished.

## 0.6.9 (build 1403), 2026-11-07

### Browser

- A browser card has one right-click menu. Right-clicking the page now shows the tab strip's menu (New Tab, Close Tab, Reopen Closed Tab, Reload, Copy Address, Open in System Browser) with its keyboard shortcuts, and right-clicking a tab shows Back and Forward too. On a link, a field or selected text the page adds its own rows (Open Link in New Tab or Card, Copy Link Address, Cut, Copy, Paste). Every row is a command, so the palette and `ift` can run them. Back and Forward are greyed instead of hidden when the page has nowhere to go.

### Editor

- Editor tabs can move between cards. "Editor: move tab to card…" sends the active tab to another editor card, "Editor: move card into card…" sends every tab, and "Editor: open a file in card…" opens the file you pick as a tab of the card you pick. Both moves are also in the tab strip's right-click menu. A card left with no tabs closes, and a tab with unsaved changes stays until you save it.
- Editor: language server completion, off by default. Turn on `"editor.lsp.enabled": true` and typing in a Rust, JavaScript, TypeScript, TSX, Python or Go file asks that language's server (rust-analyzer, typescript-language-server, pyright-langserver, gopls: install them yourself) and shows its completions in the same popup, filtered by the word you are typing, with its signature and docs. A server starts when you first type in a file of its language and stops when the last tab of that language closes; with the setting off no process runs. If the server is not installed, or stops, the popup falls back to words and the status bar says so. With the setting off, the status bar mentions once per language that its server is installed. Use another server with `"editor.lsp.servers.python": "pylsp"`. Markdown, JSON, YAML and TOML keep their own completions, and files on a host are not covered.
- Editor: format on save. Turn on `"editor.formatOnSave": true` and Cmd+S runs the file's formatter over the text first: Prettier for JavaScript, TypeScript, TSX, JSON, CSS, SCSS, HTML, markdown and YAML, `rustfmt`, `gofmt` and `black` for their languages. It is off by default because it rewrites the file and runs a program. The formatter is found in the project's `node_modules/.bin`, on `PATH` and in the usual Homebrew, cargo, asdf and volta folders, and runs in the file's folder so its own config applies. Use your own with `"editor.formatters.python": "ruff format --stdin-filename {path} -"` (`{path}` is the file). A formatter that is missing, fails or takes over eight seconds leaves your text as it is, the file is saved anyway, and the status bar says why. One Cmd+Z undoes the formatting, and the caret keeps its line and column. "Editor: format document" in the palette formats without saving. Only files on this machine.
- Editor: Cmd+Shift+F finds in files. It asks for the text, then lists every matching line of the project (the git repository the open file is in, else the folder) as `path:line  the line`; type to narrow the list, Enter opens the file at that line. Case is smart, as in the find panel. "Editor: find in files with a regular expression…" in the palette takes a regex. "Editor: replace in files…" (and the regex one) asks what to find and what to put there (empty deletes), says "Replace 14 matches in 3 files?" and then rewrites them on disk; an open tab that is not edited reloads, one with unsaved edits keeps them. Binary files, files over 2 MB and files that are not UTF-8 are left alone, and a list stops at 1000 matches.
- Editor: find and replace has regular expressions (`$1` and `${name}` in the replacement, `\n` and `\t` too), a whole-word switch, an exact-case switch and a "Sel" switch that looks only inside the selection. Open find with several lines selected and it searches only those lines. The switches are buttons on the find row and palette commands (`Editor: find with a regular expression` and the others). Replace all is one Cmd+Z and says how many it replaced ("14 replaced"). A pattern that does not compile says "bad regex" instead of finding nothing.
- Editor: two new palette transforms, "Remove Blank Lines" and "Strip Line Numbers" (for code copied with its line numbers; it only acts when every line has one). Both are in the right-click Transform menu too.
- Editor: Cmd+R inside the text opens "Go to symbol…": the functions, types, classes, methods, markdown headings, TOML tables and shell functions of the open file, in file order with their kind, indented under what contains them. Type letters to narrow (`grow`, or `gtsym` for `get_symbols`), Enter moves the caret to the line. It reads the syntax tree the highlighter already builds, so there is no language server and nothing to switch on. Works for Rust, JavaScript, TypeScript, TSX, Python, Go, C, shell, markdown and TOML; in HTML, CSS, JSON, YAML, SQL and Svelte the list is empty. Also "Editor: go to a symbol…" in the palette and the right-click menu.
- Editor: Cmd+P opens "Go to file…", every file in the project fuzzy-matched on its path (`edbody` finds `src/editor_body.rs`), and Enter opens it as a tab, or switches to the tab that has it. The project is the git repository the open file is in (tracked and untracked files, nothing .gitignore hides), else the folder, with `node_modules`, `target` and similar left out. It works from inside the text of a locked editor too. If your `keybindings.json` already binds Cmd+P to something, that stays yours: bind `editor.goToFile` to any chord, or run "Editor: go to a file…" from the palette. Also in the editor's right-click menu.
- Editor: when an agent (or a formatter, or `git checkout`) rewrites a file that is open in an editor card, the card takes the new text as before, and now also marks what changed. The gutter shows the lines changed since the file changed on disk (instead of since HEAD) and the status bar says how many parts changed. Palette commands step through them ("Editor: go to the next change" and "previous"), put the one under the caret back ("Editor: revert the change at the caret", one Cmd+Z undoes it, and saving writes the reverted text), put them all back ("revert every change since the file changed on disk"), or keep them ("accept the changes..."), which returns the gutter to HEAD. A second change on disk before you accept is reviewed together with the first. A buffer with unsaved edits is unaffected: it keeps them and says the file changed, as before.
- Editor: the arrow keys, Backspace and Delete move by what a person calls one character, not by code point. A family or flag emoji, an emoji with a skin tone, a letter with its combining accent and a Windows line break (CRLF) are one step, so the caret no longer lands inside an emoji and Backspace no longer leaves half of one behind. A click that falls inside one snaps to its edge.
- Editor: Enter after an opening bracket (`{`, `(` or `[`) starts the next line one level deeper, and typing a closing bracket on a line that holds only indent takes one level back off, so `}` lines up with the `if` that opened it. Enter between a typed pair still opens it onto three lines, as before.
- Editor: with several cursors, one Cmd+Z undoes what a keypress did at every cursor and puts all the cursors back (Cmd+Shift+Z redoes it). Before, it undid one cursor's edit at a time. Typing a word at several cursors undoes as one step, like typing at one.
- Editor: duplicate line (Cmd+Shift+D) and move line (Ctrl+Cmd+Up/Down) now act on every line a selection touches and keep the selection on the block. With the selection inside one line, duplicate copies the selected text after itself. Alt+Up/Down moves and Shift+Alt+Up/Down copies the lines too, as in VS Code and Cursor. Option+Up/Down no longer moves the caret in the editor.

### Themes

- `ui.backgroundImageFit` has two new values. `"top-left"` fills the window like `"cover"` but keeps the picture's top-left corner at the window's, so only the right and bottom are cropped. `"actual-size"` draws the picture at its own size from the top-left corner and never rescales it when the window is resized.

### Cards and Finder

- New setting `cards.newCardInheritsDirectory` (off by default): when on, a new terminal card (Cmd+T) opened from a terminal card starts in that card's directory instead of `startingDir`.
- Finder's "Open in infiniterm" service now says it belongs in Finder's menu, as the services that do appear there do. It was registered with macOS but missing from the right-click menu. Installed from this build, right-click a folder in Finder and look under Services or Quick Actions.

## 0.6.8 (build 1350), 2026-11-06

### Updates

- "Check for Updates…" no longer says "infiniterm is up to date" when a newer build is already downloaded. The app downloads an update by itself and says so once; a later check you ask for now says "is ready: restart to install" again.

### Joined window

- A viewer that joins a card (`ift join`, the phone app) now gets the card's scrollback and screen with their colours, not just the last bytes of output. Before, a card that had run Claude Code for an hour could show only a few dozen lines above the screen to a viewer, because most of the replayed output was repaints. Lines the program wrapped are re-wrapped to the viewer's own width.

### Themes and tabs

- A card running a long command (a build, `git`, a script) keeps its program's icon on the tab and in the card header. Since 0.6.7 it showed the agent icon instead, as if an agent were working there. The agent icon now needs an agent on the card.

## 0.6.7 (build 1337), 2026-11-05

### Notifications

- A card that starts waiting on you, fails or finishes can now push a message to your phone through ntfy, so you find out while you are away from the Mac. It is off until you put your topic in a one-line `ntfy-topic` file in the config folder. `notify.waiting`, `notify.failed`, `notify.done`, `notify.skipWhenFocused` and `notify.ntfy.server` tune it (#616).

### Editor

- An editor card opened on a folder is named after the folder (`proj/`) in its title, and keeps that name as files open in its tabs.
- A folder editor shows the folder's name in a box over the file tree, as wide as the tree, with the file tabs beside it. New setting `editor.folderScratchTab` (default on): turn it off and the card has no blank `untitled` buffer, the pane stays empty until a file opens.
- Cmd+W on an editor card opened on a folder closes the active tab, asking to save first when it has unsaved changes; closing the last tab closes the card as before.

### Themes and tabs

- With `tab.icons` or `card.headerIcons` on, a card shows an agent icon (a robot) while its coding agent is working or waiting on you, instead of the icon of the program (Claude Code used to show as Node). A theme can set it per agent in `tab.iconMap` (`claude`, `codex`, ...) or for all agents with `agent`. Done and failed cards show their program again, and a card running `claude`, `codex`, `opencode` or `cursor-agent` shows the same robot (it was a wand).

## 0.6.6 (build 1324), 2026-11-03

### Themes and tabs

- A ui theme can set the size of the program icons: `tab.iconSize` for the workspace tab and `card.headerIconSize` for the card header, in pixels (6 to 64) and for a glyph or a logo alike. The tab icon grows and shrinks with the interface size; the header icon scales with the card. Unset keeps the built-in sizes, so a theme without them looks as before.
- New `tab.paddingX` theme key sets the padding on each side of a workspace tab's content, 0 to 40 pixels. Unset keeps the 6 pixels the tabs always had.
- Choosing a workspace no longer shifts the other tabs sideways: the chosen tab's bold name and the `tab.separator` line that hides next to it both changed the row's width, and now each keeps its space (#600).
- A ui theme that holds a settings.json key (for example `ui.hideBuildNumber`) is still refused whole, but the notice now says so: `"ui.hideBuildNumber" is a settings.json key, not a theme key: move it to settings.json`. Before it said only `unknown key`, which reads like a typo.

## 0.6.5 (build 1310), 2026-11-02

### Joined window

- Cmd+Z and Cmd+Shift+Z (moves, resizes and closes) now keep working after the host answers your edit; before, the host's reply emptied the undo trail and Cmd+Z said "nothing to undo". Undoing a close reopens the card on the host too.
- Closing many cards at once (select all, close) can now be undone and reopened for every card; the reopen list held only the last 10 and the undo trail only 100 steps. They now hold 500 closes and 600 steps.
- Close a card, Cmd+Z, close it again quickly, Cmd+Z: the second Cmd+Z said "nothing to undo" and the card stayed gone or came back by itself. The host now closes a card you reopened and closed again before it answered, and the close stays on the undo list.
- A new card no longer disappears for a moment, taking the focus with it, while the host catches up; and a card you close with Cmd+W no longer comes back and needs a second Cmd+W. The window keeps your new, reopened and closed cards for up to five seconds until the host's canvas agrees.

## 0.6.4 (build 1302), 2026-10-31

### Themes and icons

- A ui theme can paint cards as a gradient: `ui.cardGradient` takes two colours (`#rgb`, `#rrggbb` or `#rrggbbaa`) and `ui.cardGradientAngle` the direction in degrees (180, the default, runs top to bottom). `ui.cardOpacity` still applies to both colours, so the gradient stays translucent over the window. Off unless the theme sets it; browser cards stay flat. With a gradient on, the gradient reaches the focus ring (no dark strip between them) and a resting card has no dark hairline border; a card with an agent in it keeps its coloured border.
- A ui theme can style the workspace tabs: `tab.background` and `tab.activeBackground` (fills, `#rrggbbaa` allowed), `tab.gradient` (two colours for the chosen tab, top to bottom), `tab.opacity` (multiplies every tab fill's alpha), `tab.border` and `tab.activeBorder` (a one pixel outline), `tab.separator` (a thin line between idle tabs, never next to the chosen one) and `tab.radius` (0 to 40). Bar colours accept `#rrggbbaa` too. A theme without the keys draws the tabs as before.
- A ui theme can put an icon on each workspace tab for the program running in the workspace's focused card (the first card when none is focused; a shell at its prompt shows the shell). `tab.icons: true` turns it on, `tab.iconStyle` picks `"glyph"` (a Nerd Font glyph, built in for common shells, runtimes and coding agents) or `"image"` (a logo from `ui-themes/<theme name>/icons/<program>.svg` or `.png`, `default.svg` or `.png` for the rest, a glyph for a program with none), and `tab.iconMap` maps a program name to a glyph or a file name. Off unless the theme sets it.
- A ui theme can give terminal, transcript and page cards a header row inside the card: `card.header: true` turns it on, `card.headerIcons: true` shows the program's icon (the same icon as the workspace tab, from `tab.iconStyle` and `tab.iconMap`), and `card.headerButtons` lists the buttons, left to right, from `"split-right"`, `"split-down"`, `"maximise"` and `"close"`. Each runs the command of that name. The header takes its height from the body, so a terminal has fewer rows; the name moves from the corner chip into the header, and dragging the header moves the card. Editor, diff and browser cards keep their own tab strip. Off unless the theme sets it. `card.headerButtonsActiveOnly: true` shows the buttons only on the focused card; the other cards' headers show the icon and the name, and nothing is clickable where the buttons would be.
- New `ui.focusRingWidth` theme key sets the focus ring's width in screen pixels at every zoom (0 to 10). 0, the default, keeps the built-in 3, 4 or 5 pixels by zoom. The gap between a card and its ring is as wide as the ring, so a thinner ring also closes the gap.
- New app icon: the four cards are now outlined in violet, yellow, red and green on a dark rounded square. A filled version comes with the app. Put `"ui.icon": "filled"` in a ui theme (`"default"` is the outline) and the Dock icon changes as you save, with no restart. The window colour badge stays on top. Finder and Launchpad keep the default icon: a running app cannot change them.

### Card sizes

- New: "Custom size…" in the Cmd+Alt+S menu (command `card.size.custom`). A prompt asks for a width and height in grid squares, the unit of `cards.width` (50 is 1250 px), and accepts `60x90`, `60 x 90`, `60 90` or `60,90`. The selected cards take that size and are placed like "Default size": one gutter from the card on their left and the card above, nothing overlapping, unselected cards untouched. The prompt starts from the last size you typed, then from the default size. A size under the minimum card is raised to it with a notice, one over 400 squares a side is refused, and the notice after applying gives the size in pixels. Cmd+Z undoes it in one step.

- New: "Default size" in the Cmd+Alt+S menu (command `card.size.default`). Every selected card goes back to the default card size from your settings (`cards.width` and `cards.height`, else the window's shape), placed one gutter from the card on its left and the card above it, so nothing overlaps; cards you did not select stay put. The "Full" row still resizes only the focused card. Cmd+Z undoes it in one step.
- New: "Resize to window" in the Cmd+Alt+S menu (command `card.size.window`). The selected cards keep their width and get the height that gives the window's shape, so portrait cards from a host become landscape. Each card is placed one gutter right of the card on its left and one gutter below the card above it, so neighbours are pushed away or pulled closer and nothing overlaps; cards you did not select stay where they are. Cmd+Z undoes all of it in one step, and the view then fits the cards.

### Joined windows (`ift join`)

- Fixed, a data loss in joined windows (`ift join`, #588): closing a card in a joined window after the host app had been restarted closed every card of a workspace on the host, and their shells ended. The host used to read "a card is missing from the viewer's canvas" as "the viewer closed it". Now the viewer names the cards it closed and the host closes exactly those, the normal way (Cmd+Shift+T brings them back, a shell is kept alive for a while). A change made before the host was restarted is dropped, with a notice ("the host was restarted; your last change was not applied"), instead of being applied to the new canvas. Update the viewer and the host together: a viewer from before this change can no longer close a card on the host.

- Fixed: "App: restart", and the restart that installs an update, in a joined window (`ift join`) brought back a plain app with no connection to the host, which then stopped `ift join` from opening anything. A restart now starts the app with the same environment it had (`open -n` with each `INFINITERM_*` variable), so a viewer comes back as the same viewer. `ift join` for a host whose window is already open now says so ("a window for it is already open (pid N); it is in front now") and brings that window to the front.
- Fixed, in a joined window (`ift join`): a diff card opened on a folder kept saying "Loading from the host..." in its text area after the list of changed files had arrived. The text is now empty until you pick a file, as on this Mac.

- Fixed, in a joined window (`ift join`): "App: open settings" and "App: open keybindings" opened the host's files and then the cards closed at once. The host did not accept editor cards made in a viewer; it now accepts the ones on its own settings and keybindings files (and still refuses any other file, which would be a path on your Mac).

- In a joined window (`ift join`) pictures from the host now show. A picture file opened in an editor card (from the tree, or Cmd+click on its path) is fetched from the host and drawn, and follows the file if it changes there. The canvas background list of the host's settings works too: a bundled name is this app's own, any other entry (`~/Pictures/x.jpg`, an absolute path) is a file on the host. The copies are kept in a `host-pictures` folder in the app's data folder.
- In a joined window (`ift join`) a file dropped on a terminal, or an image pasted with Cmd+V or Ctrl+V, is now sent to the host over the connection the window already has for files, not a new ssh login each time. A folder, a file over 64 MB, or a host with an older `ift` still goes the old way (ssh), so nothing stops working. Where it lands is unchanged: `~/.infiniterm/drops/<id>/` on the host.
- In a joined window (`ift join`) "App: open settings" and "App: open keybindings" now open the HOST's files, side by side with the host's defaults, as editor cards that read from and save to the host. Before, they opened this Mac's own empty settings. The first time, the window asks the host where its settings folder is (a notice says so). A save is applied on the host and reaches every window joined to it.

- In a joined window (`ift join`) the transcript card and the diff card now show the host's data instead of "transcript on <host>" and "diff on <host>". The transcript reads the agent's session file on the host (shown with "Loading from the host..." first, followed as the session grows). The diff card lists the host's changed files from the host's git, shows a file's two sides, blame and Cmd+K work, and it follows the file as it changes on the host. A git error from the host is shown as text in the card.

- In a joined window (`ift join`) an editor card on a host file now shows the git marks in its gutter (added and changed lines against HEAD), taken from the host's git. A commit on the host shows in the marks within about 10 seconds. A file outside a repository has no marks. The host needs an `ift` with this build; an older one shows no marks, as before.
- In a joined window (`ift join`) the red line on a card that lost its host connection is now short: "Lost the connection to the host; joining again", with the cause in a smaller line under it (no socket path, no error number). Both lines are cut at the card's edge, not wrapped, and stay clear of the card's label.

- Fixed, in a joined window (`ift join`): after `ift ./file` in a terminal, the editor it opens now takes the keys, so Cmd+W closes it. Before, Cmd+W went to the terminal under it and nothing happened. A card whose host connection is lost shows its red line again at 100% zoom (it was drawn under the card's background). A file deleted on the host while open in your window says so once and keeps its text; saving writes it again. With `INFINITERM_KEYLOG` set, the file watches print a line too.

- In a joined window (`ift join`) the editor's file tree now shows the host's folders. `ift -n .` and Cmd+K on a host card list the host's folder, say "Loading from the host..." until the list arrives, and show the host's error as text in the tree if it cannot be read. Opening a folder lists it on the host; opening a file opens it from the host. The tree and the open file follow changes on the host within about half a second, over the connection that was already there (an older `ift` on the host is polled every 2 seconds as before).

- Fixed, in a joined window (`ift join`): the editor that `ift ./file` opens in a terminal could not be closed from your window. It came back after Cmd+W. Closing it there now closes it on the host too, and the `ift` waiting in the terminal ends.

- Fixed, in a joined window (`ift join`): Cmd+click on a path opened the editor but your view stayed where it was. The window now moves to the new card and focuses it. Also fixed: `ift ./file` typed in a joined terminal showed no editor until the terminal was closed. The editor the host lays over the terminal now appears in your window too. With `INFINITERM_KEYLOG` set, each request to the host's files prints its time in ms, to tell a slow link from a bug.

- An editor card in a joined window (`ift join`) now opens the host's file instead of an empty "editor on <host>" card: Cmd+click on a path in a terminal there shows the file in your window. You can edit and save it: the save goes to the host, which refuses it if the file changed on the host since you opened it (your changes are kept, and saving again overwrites on purpose). It follows changes on the host and keeps what it showed if the host cannot be reached; a file it could not read stays locked rather than risk being saved over. Not yet for a host's folders (no file list), pictures, git marks, diffs and transcripts.

- A Markdown page card in a joined window (`ift join`) now shows the host's page instead of an empty "page on <host>" card. It reads the file over a second ssh connection to the host, made when the first card needs it, shows "Loading from the host..." while it comes, picks up changes on the host, and keeps what it showed if the host cannot be reached for a while. A link in it opens on the host. Editor, diff and transcript cards follow in later builds.
- Fixed: a file or folder dropped on a terminal of a joined window (`ift join`), or an image pasted with Cmd+V or Ctrl+V (Claude Code's paste key), gave the program on the host a path on your Mac, which it cannot read. They are now copied to the host over the existing ssh, into `~/.infiniterm/drops/<id>/` there (the image as `clipboard.png`), and the card is given that path. Folders older than a week are removed by the next send. Ctrl+V with text on your clipboard, or no image, still goes to the program as a key.

- Fixed: Cmd+click on a file or folder path in a joined window's terminal (`ift join`) did nothing, because the path was looked up on your Mac instead of the host. It now asks the host, which opens an editor (or folder) card beside the terminal on its own canvas; the card appears in your window like any other. A path that is not on the host says so in a notice.

### ift commands

- New: `ift focus <card>` goes to a card by its number (`7` or `#7`) or id, as picking it in the palette does: it shows the card's workspace, focuses it and fits it.
- New: `ift workspaces` lists the workspaces (id, name, cards, and `*` on the one on screen). `ift terminal --workspace <id|name|new> [--name <text>] <dir>...` opens the terminals on that workspace and shows it; `new` makes a workspace first. Without `--workspace` nothing changes.

### Settings

- `"ui.hideBuildNumber": true` in settings.json hides "build N" at the right end of the status bar.
- `ui.hideLabelWhenFitted` also hides the label of the only card on a workspace, without pressing Cmd+1.

## 0.6.3 (build 1196), 2026-10-22

### Settings files

- `settings.json` and `settings.default.json` now start with a link to the settings reference (infiniterm.app/reference/settings/), and `keybindings.json` and `keybindings.default.json` with a link to the commands reference (infiniterm.app/reference/commands/). A `settings.json` or `keybindings.json` you already have is not changed; the two default files pick the link up at the next launch.
- Fixed: `terminal.fontFamily` is now read as a list. A family that is not installed is skipped and the next one is used; before, the first name was used even when it was missing, and the system's default font drew the terminal. A list that ends with `monospace` gets an installed monospace font when no named family is there.

### Look and themes

- New: UI themes. The look of the app (window opacity and blur, window colour, background pictures, card corners and opacity, grid, dimming, the chrome font) and the title and status bar styling now live in `ui-themes/<name>.json` in the config folder (`~/.config/infiniterm/`), one file per look. `ui.theme` in `settings.json` picks the file (default `default`), and "UI theme: switch…" in the palette lists them and previews each one live; Escape puts the old look back. A file applies as you save it, and a file with a mistake is not applied (a notice says why and the look you had stays). Copy `default.json` to make another look; it lists every key with its default. The bars are `titlebar.background`, `titlebar.border`, `statusbar.background` and `statusbar.border`: a background is `#rgb`, `#rrggbb`, `canvas`, `card`, `bar` or `transparent`, a border is a colour or `none`.
- Changed: the look keys are no longer settings. The first launch of this version moves the ones in your `settings.json` into `ui-themes/default.json` (your comments stay, a note in `settings.json` says where they went): `ui.windowOpacity`, `ui.windowBlur`, `ui.windowColor`, `ui.backgroundImage`, `ui.backgroundImageInterval`, `ui.backgroundImageFade`, `ui.backgroundImageFit`, `ui.cardRadius`, `ui.cardOpacity`, `ui.showGrid`, `ui.inactiveDim`, `ui.unfocusedDim`, `ui.fontFamily`, `ui.fontSize`, `ui.fontWeight` and `ui.fontWeightBold`. A look key typed into `settings.json` afterwards is ignored with a notice. "Window: change the title bar and Dock colour" now writes to the ui theme in force. In a joined window the host's settings still apply, but the look is your own.
- New: `ui.hideLabelWhenFitted` in a ui theme hides the card label on the card that Cmd+1 fitted to the window, as `ui.hideLabelWhenMaximised` does for a maximised card.

### Diff card

- Changed: a diff card is now a read-only editor. It has a real cursor and selection, Cmd+C copies, Cmd+F finds, long lines can wrap, Cmd+D, Cmd+L, the word and line moves and the fold keys all work, and the code has the same syntax colours as in an editor card (added lines and removed lines are coloured by their own file). Nothing in it can be typed or saved.
- Changed: a diff card locks like an editor card. Press Enter on the focused card (or click in the text) to use the keys, Escape or Cmd+Escape to give them back. Before, a diff card took arrow keys at once; now the first Enter goes in, and in a diff opened on a folder a second Enter opens the file under the list's cursor.
- Changed: in the diff, the line numbers of the old file and of the new file are two columns (blank on the side where the line does not exist), with a + or - sign. Unchanged stretches are folds named "N unchanged lines": click the gutter, press Enter on the line, or use Cmd+Alt+] to open one.
- New: Left on the first column of a line in the diff goes to the changed-files list, and Right or Enter in the list opens the file and goes back to the diff, keeping your place if that file was already open. Cmd+Alt+Left and Cmd+Alt+Right do the same from anywhere in the text. Cmd+K works as before. Cmd+W on a locked diff closes the card.
- Fixed: the "N changed" heading of the changed-files list is cut at the edge of the list in a narrow card instead of running into the diff.

## 0.6.2 (build 1049), 2026-10-20

### Canvas

- Removed: two-finger panning with the trackpad is gone again (0.6.0 and 0.6.1 had it). Scrolling is only for cards: a scroll goes to the card under the pointer, and over empty canvas it does nothing, for a trackpad and a mouse wheel alike.
- New: Cmd+Alt + two fingers (or Cmd+Alt + the wheel) moves the focus like Cmd+Alt+arrows, one card for each swipe. Cmd+Shift + two fingers sideways switches to the next or previous workspace, one switch a swipe. Cmd+scroll and the pinch still zoom, and so does a vertical Cmd+Shift scroll. The momentum after you lift your fingers does not keep moving.

### Browser

- Fixed: after a quick resize (dragging a browser card's edge, or several size steps in a row) the page could stay stretched, or at its old size, until something else made it repaint; it was a coin toss, which is why it seemed to work sometimes. The card now works out what size the page was painted at from its own pixels, and when the page is still at an old size after a moment it asks the browser to paint again at the new one.
- Fixed: resizing a browser card no longer stretches the page. While the page repaints at the new size you see the page as it was, at its own size, with the card's background beside it, instead of the old picture squeezed or enlarged to the new card.

### Command palette

- Fixed: the command palette lists only rows that really hold a word you type. A word of four letters or more used to match rows where the letters were scattered over a long label (`check` found "Canvas: tidy the cards into a block"); now the word must be in the row, as a run, as the initials of its words, or as two whole pieces that start words. Shorter queries (`rgs`, `ntc`) match as before, and the rows that hold the word come first.
- Fixed: a long card label no longer runs past the edge of the command palette. It is cut at its right end with an ellipsis, so the row always starts where the label starts.

### Remote servers

- Fixed: a card of a remote instance (`ift connect`) now loads the server's own `.zshrc`, so your prompt and aliases appear as they do over plain ssh. Before, the card's zsh was started with a `ZDOTDIR` that pointed at a folder on your Mac, which does not exist on the server, so it started bare. One thing you lose there: zsh's command marks, which colour a card after a long command, are only added to local cards; a remote card still takes its colours from the agent hooks on the server.

## 0.6.1 (build 1021), 2026-10-19

### Canvas

- Changed: a mouse wheel no longer pans the canvas. Over empty canvas, or over a card with nothing to scroll, it does nothing now; the trackpad's two-finger pan is unchanged. Only a trackpad opens a scroll gesture with a touch, which is how the app tells the two apart.
- Fixed: scrolling a terminal with a mouse wheel panned the canvas instead (0.6.0). A mouse that sends smooth scrolling with no touch phase kept the choice its last scroll over empty canvas made; a pause of a moment between scrolls now starts afresh, so the card under the pointer gets the wheel again.

## 0.6.0 (build 1015), 2026-10-19

### Join another Mac's canvas

- New: `ift join <host>` opens a window on the canvas of the infiniterm already running on another Mac, over ssh, with full control of it, as if you sat at that Mac. You see its cards, labels and agent colours and a live terminal for each terminal card, and what you do happens on the host: typing goes to the host's shell, closing a card closes it there, a new terminal (Cmd+T) starts a shell on the host, and moving, resizing, grouping, renaming and workspaces change the host's canvas. Your zoom, position and focus stay your own. Editor, diff, browser and page cards show as a card that says "<kind> on <host>" and move and close like any card. If you and the host change the canvas at the same moment, both changes stay; only when you both change the same thing on the same card does your change win. `ift join <host> --check` tests whether the host can be joined. The host is an ssh alias, `user@IP` or an IP.
- It works when the host's infiniterm is closed. `ift join` starts `ift serve` there, says so first, and joins it. `ift serve` holds that Mac's saved canvas and keeps its cards running for viewers: `ift serve --detach` runs it in the background and returns once it answers, `ift serve --stop` saves the canvas and ends it (the cards keep running), and it refuses to start while the app or another `ift serve` is running there. A host whose `ift` is too old to have `serve` is told to update it. When you start infiniterm on that Mac, it asks `ift serve` to save and stop, then opens with the same cards, their shells still running, and anyone joined is connected to the app within seconds. If `ift serve` does not stop within 10 seconds, infiniterm says so in a dialog and does not start.
- It works on a Linux server that runs infiniterm's sessions but never had the app: with no saved canvas, `ift serve` builds one with a card for every shell already running there, in the folder it was started in. You can type in them and add or close cards. The same holds for a Mac that never saved a canvas. A host with no cards yet opens an empty canvas, and Cmd+T makes the first card on the host. Closing the last card in a joined window closes it on the host too.
- ssh's questions are asked once, in the terminal you ran `ift join` from, when the host was never connected to from this Mac or no key is set up: the fingerprint and the password prompt are ssh's own, and afterwards the window's connections need no prompt. A host key that has changed is never a question: `ift join` says so, with the new fingerprint, and does not connect. Run with no terminal (from a launcher or a script), the questions appear as macOS dialogs: the fingerprint as Yes or No (No is the default), and the password in a hidden field that goes to ssh and nowhere else. A host that only takes a password is asked for it once, and the window's connections share that one login (they would need the password 37 times otherwise); quitting the window ends the shared login, and one left by a crash ends itself after 10 minutes. A host with a key keeps one login per card.
- The window uses the host's settings and keybindings: font, theme, cell size, keys and the rest, and a change in the host's file reaches the open window within a second. A host file with an error is not applied and the window keeps what it had, with the same notice. The window's host colour and chip, its frame, and a picture or folder that does not exist on your Mac stay your own. Changing a setting from the joined window is refused with a notice for now; change it on the host.
- A joined window handles lost connections. A card whose connection ends keeps its last screen, says so in a banner, and joins its session again by itself, waiting 2 s, then longer up to 30 s; when the connection to the canvas comes back, every such card tries at once, also in a window that is behind others. A key typed into it is refused with a notice instead of vanishing. A card whose session is gone on the host says so and disappears with the host's next update. If the host's infiniterm quits or restarts while you are joined, the window waits for it and joins again, asking less often the longer it is gone. The status bar shows one short line while the host is unreachable ("ekin-mini: app not running; waiting").
- A change made just before the host's next update arrives (closing a card, sliding it) is no longer undone. The window opens in front of the terminal you ran `ift join` from. Quitting a joined window no longer makes macOS report that infiniterm quit unexpectedly.
- The app opens an owner-only socket that a window on another Mac joins through ssh. The setting `join.enabled` (on by default) turns it off. Nothing is shown or sent unless something joins.

### Canvas

- New: two fingers on the trackpad pan the canvas. Over empty canvas, a card's frame or label, or a card with nothing to scroll the way you moved (a fresh terminal with no history, a page already at its end), the canvas follows your fingers, like in a map, and glides on after you lift them, as after a Cmd+drag. Over a card that can scroll that way (a terminal with history, a long file, a page, a browser page) the card scrolls as before, and the whole gesture, momentum included, stays with what it started on. Cmd+scroll and the pinch still zoom. A mouse wheel pans over empty canvas the same way.
- New: Cmd+Ctrl+Shift+Arrow pans the canvas from the keyboard: 120 screen pixels a press at any zoom, a held key repeats, and the focus stays where it is. `ui.panStep` (from 20 to 1000) sets the step.
- New: Cmd+A selects every card of the workspace (`Focus: select every card`). The card you were on stays the active one. In a locked editor or browser card Cmd+A still selects the file's text or the page.
- Dragging a workspace tab shows a vertical line at the edge of the tab where it will sit, on the left edge when you drag left and on the right when you drag right. Dragging a tab no longer moves the window (one side effect: the system's Ctrl+Cmd+drag does not move this window). Double-click a workspace's name in the title bar to rename it.

### Menus

- The right-click menus on a card (a terminal's text, an editor's text, a card's frame or label) end with the same rows in the same order: Split Right, Split Down, New, Group…, Size, Move to Workspace…, Canvas, Rename…, Protect, Mask (terminals), Clear State Colour, Close. The new Canvas submenu holds Fit Card, Fit Selection, Fit All Cards, Actual Size, Tidy into a Block and Select All Cards. The bare canvas menu gains Select All Cards, Undo Layout, Redo Layout and Reopen Closed Card.
- Right-clicking a terminal's or an editor's frame or label chip opens the same menu as right-clicking its text. Diff, transcript, page and browser cards, and a selection of several cards, keep the generic card menu.
- Fixed: closing the right-click menu on a card's frame or label no longer leaves the card following the pointer, as if you were dragging it.

### Terminal

- New: Cmd+R redraws the focused terminal card (the palette's "Terminal: redraw", and Redraw in the card's right-click menu). It asks the program in the card to paint its screen again, which clears a scrambled Claude Code card without touching the scrollback. In a joined window the card joins its session again, which does the same. Cmd+R was the development-only reload, which does nothing in the installed app; that command has no key now.

### Command line

- New: `ift -t <path> [card]` opens a file as a tab of an editor card instead of a card of its own. `card` is a card's number (`2` or `#2`) or id; without one it uses the focused editor card, and when none is focused it opens a card of its own, as `ift <path>` does. A file already open in that card's tabs is switched to. A terminal is refused, with the reason.

### Updates

- The app looks for a new version every hour instead of every six, so a release no longer waits most of a working day to show up. It still checks at launch, and `App: check for updates` looks at once.

## 0.5.13 (build 907), 2026-10-15

### Canvas

- New: Cmd+Ctrl+Shift+Arrow pans the canvas, so you can move the view without the mouse. Each press moves it 120 screen pixels at any zoom, a held key repeats, and the focus stays on the card it was on. The commands are `Canvas: pan left / right / up / down`, in the palette and rebindable.

### Interface

- New: the first time you open a new version after an update, the changelog appears in an overlay, newest release first. Escape or the × in its corner closes it; the arrows, Page Up/Down, Home, End and the wheel scroll it. Another key, or a click outside it, only makes it flash, so nothing you type goes anywhere by mistake. It does not show on a first install. `ui.showWhatsNew` (on by default) turns it off, and `Help: show what's new` opens it any time.
- New: `ui.statusBarPwd` (off by default) keeps the focused terminal card's directory in the status bar, home as `~`, also while a program runs and the card label shows the program instead. It is left out when the label already is the directory. `ui.statusBarPwdSide` puts it on the `"left"` (after the card label, the default) or the `"right"` of the bar.
- A longer message in the status bar stays longer: five seconds up to 40 characters, then a little more for each, at most twelve. "infiniterm 0.5.12 is ready: restart to install" no longer disappears before you can read it. The result of "Check for updates" also waits until "checking for updates…" has been on screen for a second and a half, so a quick answer does not wipe it.

### Editor

- Fixed: the editor's bottom bar (file path, line and column) is set in the editor's own font and cell width, so its letters are spaced like the text above it instead of spread apart (#384).

### Remote

- Fixed: `ift connect <host>` found no `ift` on a server where it was installed. The installer puts it in `~/.local/bin` for a user other than root, and the check looked only on the PATH of a non-interactive ssh, which usually lacks that folder. It now also looks in `~/.local/bin` and `/usr/local/bin` and uses the path it finds.

## 0.5.12 (build 884), 2026-10-14

### Canvas

- New: Cmd+Shift+O takes the focused terminal card into a window of its own. The card keeps its place on the canvas as an empty card with "In its own window" on it. The window's terminal refits when you resize it, and the card gets its canvas size back when you close the window (Cmd+W or the red button). Keys to the card on the canvas do nothing while it is out. In the window Cmd+= and Cmd+- change the font size, Cmd+K clears, Cmd+Shift+C is visual mode, and copy, paste and Cmd+Left / Cmd+Right work as in a card. Find and the other app shortcuts are not there yet. Only terminal cards for now.
- The right-click menu of a selection of several cards offers what acts on all of them: Group, Protect, Clear State Colour, Fit Selection, Move to Workspace and Close. Rename, Split and Size, which are for one card, are left out. The menu is the same whichever card of the selection you click.
- New: `Group: move to workspace…` (command palette) sends the focused card's whole group to another workspace or a new one, with its frame, name, and its cards in the same arrangement and sizes. It lands in the first free block of the destination, and you stay where you are. The group's own right-click menu is not built yet.
- Fixed: a right-click on one of several selected cards keeps the selection, as in Finder, and opens its menu with the selection still there. A right-click on a card outside the selection selects that card alone, as before. The menu's items for several cards come next.
- Renamed and switchable: the zoom Cmd+1 does on an already fitted terminal card is now "zoom in on the focused card's bottom", not "reading mode". The setting is `ui.cardZoom` (the old `ui.readZoom` still works); 0 turns it off, so a second Cmd+1 does nothing new. The palette commands are `Canvas: zoom in on the focused card's bottom` and the two pan commands, and the status bar says "zoomed".

### Terminal

- New: `ift terminal <dir>...` opens a terminal card whose shell starts in each folder, on the workspace on screen, the last one focused and the app brought forward. It starts infiniterm first when it is not running.
- Every new terminal card sets `FORCE_HYPERLINK=1`, so Claude Code (and other tools that decide by terminal name) print links as real hyperlinks: a markdown link in its reply is clickable text, underlined, instead of `text (url)`. A card that is already open keeps its old environment; open a new one. To turn it off, set `"terminal.env": ["FORCE_HYPERLINK=0"]`.
- Link feedback is the same for every kind of link: holding Cmd over a link in a terminal draws a full-strength double underline over a faint tint and turns the pointer to a hand. A link a program marked itself (OSC 8) has a thin dim underline at rest, so hovering visibly changes it.
- A link a program marked itself (OSC 8) is underlined at rest, so text that is a link and does not look like one is not just text. Links found by pattern (URLs, paths, `#349`) still show only under Cmd+hover.
- Terminal hyperlinks (OSC 8) work: text a program marks as a link, such as `ls --hyperlink`, `rg --hyperlink-format`, `gcc` or an agent's markdown link `[#432](https://...)`, opens its address on Cmd+click, with the Cmd+hover underline, whatever the visible text says. Only `http` and `https` addresses open: `file:` and an application's own scheme are ignored, since the text of a link can lie.
- Issue and pull request numbers in terminal output are links. In a card whose directory is a GitHub checkout, `#349` opens `github.com/<owner>/<repo>/issues/349` on Cmd+click (GitHub redirects to the pull request when it is one), and `owner/repo#349` works in any card. A bare number needs a space, bracket or quote before it and no letter after it, so `#!/bin/sh` and `a#1` are not links; a colour like `#123` is one, which shows only as an underline under Cmd. The repository is read from `.git/config` (a worktree too), `origin` first.
- Fixed: the letter under a block cursor can be read. A theme whose cursor colour equals its text colour hid it, in terminals and in editors. The letter is now drawn in the theme's cursor text colour, or black or white when that does not contrast with the cursor. New settings `terminal.cursorColor` and `editor.cursorColor` (a hex colour, empty follows the theme) set the cursor's colour; the letter under it follows.
- New setting `ui.minTextPx` (default 7; it applies only with `ui.textAsBars` on): how big a glyph must be, in device pixels, before text is drawn instead of bars. At 7 a 19 px terminal font turns to bars below 37% zoom, so a canvas of twenty cards zoomed out to 34% is bars however high `ui.glyphBudget` is; set 4 to draw the text down to about 21%. `ui.textAsBars` is off by default: cards draw their text at every zoom and however many are on screen, because after the faster drawing the bars bought nothing (18 cards printing at once while zooming: about 45 frames a second with text). Turn it on to get the old bars on a slow Mac.
- Terminal text is about five times cheaper to draw. Profiling 13 busy cards showed 90% of a glyph's cost was gpui ordering each one against everything drawn before it; a card's rows now share one order. A frame of those cards went from 17.5 ms to 4 ms, so zooming and panning over many cards of text is smooth. With that, `ui.glyphBudget` (the text-to-bars limit) now defaults to 150000 cells, about eleven full cards, instead of 30000.
- New setting `ui.glyphBudget` (default 150000; it applies only with `ui.textAsBars` on): how many terminal cells may be on screen before every card turns to bars. Cards turn to bars when a frame would paint too much text, not at a fixed zoom, so a wall of cards can be bars at 50% while one card reads at 30%. Raise it to read more cards at a smaller zoom; each cell costs at most 50 nanoseconds a frame.

### Editor

- Fixed: in the diff card, a long file name in the changed-files list no longer runs into the diff. It is cut from the front, so the end of the name stays.
- Fixed: the + button in an editor or browser card's tab strip sat far to the right of the last tab. It now sits right beside it.
- New: "Editor: open this card's folder" in the command palette opens an editor beside the focused card, with its file tree on the folder the card is in. It is the twin of "Diff: this card against git HEAD".
- The editor completes words while you type. Two letters open a list of words from the file, nearest to the caret first, and from the card's other tabs, marked with the tab's name. In a source file, words inside comments and strings are left out. Tab takes the top row; Enter takes a row only after you moved it with Up or Down, so a word you typed is never replaced by Enter. Letters in order match from three letters (`gtl` finds `getTotalLength`). Turn it off with `editor.completeWords`.

### Agents

- New: Antigravity CLI (`agy`) cards show their state. Run `ift install-antigravity-hooks` once, then start a new `agy` session: the card is violet while a turn runs, green when it finishes, red when it ends in an error. Antigravity has no event for a permission prompt, so the card cannot turn yellow, and a turn waiting for your approval shows violet. A lost session offers `agy --conversation <id>` to resume it.
- Fixed: Cursor cards never showed their state. The adapter that `ift install-cursor-hooks` writes dropped every event it was sent (it read the hook's input from the wrong place). Run `ift install-cursor-hooks` again to replace the script.

### Browser

- New: `Browser: open DevTools` in the command palette opens Chromium's DevTools for the page in a card beside it: Elements, Console, Network and the rest. It works through a debugging port that opens on a random loopback port at each launch; only the DevTools page the app opens may connect to it, a web page cannot. The port is on by default. A program running on this Mac can still attach to it, so `browser.devtools` turns the feature off; restart the app after changing it. There is no key for it yet.

### Interface

- Fixed: the command palette (Cmd+Shift+P) opens from a locked editor or browser card. The lock swallowed the chord.
- Fixed: card labels, group names and the selection hints are drawn in the regular UI weight again. Since the interface font settings in 0.5.11 they were bold, and `ui.fontWeight` did not change them; they follow `ui.fontWeight` now.

## 0.5.11 (build 801), 2026-10-09

### Canvas

- New: reading mode for terminal cards. Press Cmd+1 on a card that is already fitted: the canvas zooms to 150% (`ui.readZoom`) with the card's bottom edge at the bottom of the window, so you read the prompt and the newest lines at a larger size. Cmd+Up and Cmd+Down pan along the card, only while this mode is on and never past the card's edges. Typing and Enter work as usual and bring the view back to the bottom. Cmd+1 again or Cmd+2 leaves; so does panning or zooming by hand. The status bar says "reading" while it is on. `Canvas: read the focused card` is the command.
- New: `Card: slide left / right / up / down to the next card or slot` (Cmd+Ctrl+Alt+Arrow). After a resize leaves a gap, the card moves along its row or column until it is one gutter from the next card in line, or to the next grid slot when nothing is in the way. It never overlaps a card, and Cmd+Z puts it back.
- Double-clicking a terminal card that is drawn as bars (zoomed out too far to read, or too many cards on screen) fits that card, like Cmd+1, instead of selecting a word nobody can see. A readable card keeps its double-click.

### Interface

- New settings `ui.fontFamily`, `ui.fontSize`, `ui.fontWeight` and `ui.fontWeightBold` (Tarık Kavaz): the font of the interface itself, meaning the workspace tabs, card labels, status bar, palette and dialogs. The default is now the macOS system font instead of the terminal's monospace one. Terminal, editor and document text keep their own settings. A change applies at once.
- New: `Help: open the changelog` in the command palette opens this changelog as a card beside the focused one, newest release first. It is the text of the build you run, so an update brings its own.

### Agents

- Cursor reports its state like the other agents (Tarık Kavaz): `ift install-cursor-hooks` wires infiniterm into `~/.cursor/hooks.json`, and a card running Cursor's agent shows working, failed and done, and a lost session resumes with `cursor agent --resume`. It never turns yellow: Cursor has no hook while an approval dialog is open, so the card stays violet until you allow or deny. It has not been tried on a live session yet.

## 0.5.10 (build 775), 2026-10-08

### Window

- Fixed: dragging a window corner resizes the app on macOS 27 when the browser is enabled (thanks to Tarık Kavaz). CEF was left on the native AppKit message pump, which ended the resize at once; it now uses the external pump the app already asked for.

## 0.5.9 (build 767), 2026-10-08

### Right-click menus

- Right-click opens a native macOS menu, the same system menu other Mac apps show, with each command's shortcut at the right edge and unavailable rows greyed. On a terminal: Copy, Paste, Find, Search the Web for Selection, Split, New, Clear Buffer, Show Transcript, Rename, Protect, Mask, Size, Move to Workspace and Close. On a card's frame or label, on bare canvas, on a workspace tab and on an editor there is a menu of its own (the editor's has the Transform submenu). A terminal program that uses the mouse (vim, tmux, htop) still gets the plain right-click; hold Shift to open the menu over it.
- The menu covers more places. A right-click on a file or folder in an editor's tree lights the row and opens a menu for it: Open, Reveal in Finder, Copy Path and Copy Relative Path. A right-click on a tab of an editor or a browser card opens a tab menu (New Tab, Close Tab, Reopen Closed Tab, and for a browser Reload, Copy Address and Open in System Browser).
- Right-clicking a workspace tab no longer switches to it; only a command you choose from its menu does, and Move Left / Move Right keep you in the workspace you were in.

### Browser

- Middle-click and Cmd+click on a link open it in a new tab. Middle-click on a tab closes it, in browser and editor cards.
- Cmd+T opens the address bar on the new blank tab, so the tab is never a blank page with nowhere to type.
- The mouse's back and forward buttons move through the page's history. Back on a tab a link opened closes it.
- The page's right-click menu is native, shows Back and Forward only when there is somewhere to go, shows them only on the page itself (not on a link, a selection or a field), and ends with "Open Page in System Browser" (on a link, "Open Link in System Browser").

### Commands

- A command that needs a second action from you ends its label with an ellipsis, in the command palette as everywhere on a Mac: Run a command…, Card: rename…, Workspace: rename…, Group: rename…, Editor: open a file…, Editor: go to a line…, Browser: open a URL…, go to a URL…, address bar…, find in page…, Card: find in this card…, Card: new (choose where)…, Browser: new tab…, Theme: switch… and Group: the selection…. A test finds the commands that leave something open and fails when one has no ellipsis.

### Terminal

- Double-clicking a link selects the whole address; it used to stop at the colon of `https://`.

## 0.5.8 (build 743), 2026-10-07

### Keybindings

- Keybindings can carry a `when`, as in VS Code, so a binding applies only in some situations. A chord takes an object (or a list of them) in `keybindings.json`: `{"cmd+shift+e": {"command": "browser.leave", "when": "editorTextFocus"}}`; the last one whose `when` holds wins, and `"command": null` unbinds the chord in that situation. A key without cmd, such as Esc or F2, can now be bound too, but only with a `when` that is false in a focused terminal (for example `editorTextFocus`), so it can never take a terminal's input. A `when` joins keys with `&&` and `||`, negates with `!`, compares with `==` and `!=`, and groups with parentheses. The keys: cardKind, terminalFocus, editorFocus, editorTextFocus, browserFocus, cardLocked, overlay, phantomFocus, multiSelection, suggestWidgetVisible, findWidgetVisible and editorHasSelection (each described in `keybindings.default.json`). A mistake in a `when` is reported and that binding is ignored. The existing shape still works.
- A new `keybindings.json` starts with commented examples to switch on by deleting the `//`: another chord to leave a locked editor, turning off the single-Escape unlock, F2 for go-to-line with a `when`, moving workspace tabs and stepping through themes from the keyboard, Cmd+O to open a file and Cmd+Alt+C to start Claude Code. Each example is tested to parse and to name a real command.

### Editor

- A locked editor unlocks with a single Escape when Escape has nothing else to do. A completion popup, the find panel, extra cursors and a selection each take the Escape first (and the card stays locked), so closing the popup or the find panel with Esc and leaving with the next Esc works as in any editor. A browser card still takes a double Escape. Cmd+Escape (`browser.leave`, "Card: leave the page or the editor") also unlocks an editor now, and it is a keybinding like any other: bind `browser.leave` to another chord in `keybindings.json` and that chord is the way out while the card is locked.

## 0.5.7 (build 731), 2026-10-06

### Editor

- The editor's file tree can be resized with the mouse: drag the line between the tree and the text. The pointer turns into a resize cursor over it and the line gets thicker, and a press on it no longer locks the card. The keyboard commands for the width are still there.

### Canvas and dialogs

- Rows and buttons you can click show it: the pointer becomes a hand and the row under it lights up, in the command palette, the address bar's list, the shortcuts panel, the dialogs' buttons, the browser's context menu and the workspace tabs. (The hand did not show in the first build with the highlight: the cursor was reset to the arrow every frame.)
- An empty input box (the command palette, the address bar, the find bar, the shortcuts filter) shows a text cursor before its placeholder, so it reads as something to type into.
- A click outside the command palette or the shortcuts panel closes it, as Escape does (a previewed theme goes back).
- Fixed: choosing Browser for an empty slot opened the address bar, but pressing Enter in it opened the kind picker again behind it instead of going to the address. A key typed in any open overlay no longer reaches the empty slot behind it.

## 0.5.6 (build 714), 2026-10-06

### Settings

- Setting a value from the palette (the window colour, for one) no longer breaks `settings.json` when its last entry already ends in a comma: the new line added a second comma and the file stopped parsing. A comment on the last line keeps its comma outside the comment too.
- `settings.json` is checked before it is applied. A file with an error (it does not parse, it is not one object, or a setting holds the wrong kind of value, such as text for a number) is not accepted: the settings you had stay, a notice says what is wrong, and the status bar keeps saying "settings.json not applied" until a valid file arrives. Before, one stray comma reset every setting to its default (font, background, window colour). `keybindings.json` keeps the bindings you had the same way.

### Editor

- Typing in the editor no longer opens a completion popup after every key. It opens for a word being typed in a file it knows (settings.json, or a JSON file with a schema), not after a newline, a space or a comma, and Enter makes a newline unless you chose a row with Up or Down (Tab always takes the row).

### Canvas

- Workspace tabs can be reordered: drag a tab onto another to take its place. The palette has "Workspace: move this tab left" and "move this tab right" for the keyboard. The order is saved and is the one Ctrl+digit and "Workspace: go to N" use.
- With several cards selected, Cmd+Alt+Shift+Arrow moves the whole selection one block over, as one piece: into free space, or trading places with the cards that are there. It stops with "no room to move the selection that way" when a card would be split or the block would land in another group's frame, and Cmd+Z undoes it in one step.
- `ui.cardRadius` rounds the corners of cards and group frames, in pixels at 100% zoom (0 to 40; 0, the default, keeps them square). The border, the focus ring, the label chip in the card's corner, the tab strip and the browser page follow it. The window's own corners stay macOS's.
- `cards.gap` sets the space between cards in pixels (0 to 200, 25 by default). New cards, splits, growing a card, Canvas: tidy and group frames all use it. Cards already on the canvas stay where they are until they are moved or tidied.

## 0.5.5 (build 687), 2026-10-06

### Files

- Every file the app writes keeps a symlink: the canvas file (`workspace.json`), the browser history and the licence now write through a link too, and `ift install-claude-hooks`, `install-codex-hooks`, `install-opencode-hooks` and `install-pi-hooks` write to the file a linked `~/.claude/settings.json` (or the Codex, OpenCode and Pi file) points at, instead of replacing the link. Settings, keybindings and the editor's save already did.

## 0.5.4 (build 681), 2026-10-06

### Editor and Page cards

- The editor completes from a JSON Schema. A `.json` or `.jsonc` file with a `"$schema"` key near the top (a path beside the file, or an `https` address, which is downloaded once and kept in the data folder) offers its keys and values: type a quote for keys, or a quote after a colon for the choices, `true`/`false` and the default. In your `settings.json` the schema is built in, so values complete there too: `"ui.fullscreen": "` lists `cover` and `native`. The list opens when you type, not when you move the caret.
- Setting names complete in `settings.json`: type `"ui.` and a list of the `ui.*` settings opens, each with its default value, and the selected one with its description. Up and Down move, Tab or Enter inserts the key, Escape closes. Letters without a dot match anywhere in the name (`fitpad` finds `ui.fitPadding`). Only in your own `settings.json`.
- Page cards (the Start here card included) and editor cards show a scrollbar at their right edge when there is more than fits, so it is clear that they scroll.
- Saving a file that is a symlink keeps the link and writes the file it points at. Before, the first save of `settings.json` linked from a dotfiles repo, or the first setting changed from the palette, replaced the link with a regular file.
- Scrolled text in the editor no longer runs under the line numbers and git marks: the text is cut at the edge of the gutter, and the numbers stay readable.
- A long line in the editor no longer draws over the file tree when the view scrolls right. The text is cut at the edge of the text area.
- In the editor, typing a quote, backtick or opening bracket over selected text wraps it instead of replacing it: select `foo`, type `(`, get `(foo)`. The text stays selected, so a second press wraps again.

### Settings and look

- A change to `settings.json` or `keybindings.json` made in another editor shows at once. Before, an idle window kept drawing the old settings until the mouse moved.
- `ui.backgroundImage` takes a list of pictures as well as one: `["dusk", "~/Pictures/lake.jpg"]`. They rotate in order with a crossfade, set by `ui.backgroundImageInterval` (seconds a picture stays, 300 by default) and `ui.backgroundImageFade` (seconds of crossfade, 2 by default, 0 cuts). Only the picture on screen and the next one are kept in memory.
- The theme picker no longer dims the canvas, so you see each theme's real colours on your cards while you move through the list.
- `ui.fitSplitSlot` (default on): Cmd+1 on a card that was split frames the whole slot, both halves together, as it always did. Set it to false and Cmd+1 fits the card itself and fills the window with it, split or not.
- With a title bar colour set, the workspace tabs follow it: the selected tab's fill leans toward the colour and the other tab names are brighter, so they stay readable on any colour.

### macOS

- A program in a card can use what macOS guards: Photos, Contacts, Calendars, Reminders, the camera, the microphone, speech recognition, location, Bluetooth, other apps, the Desktop, Documents and Downloads folders, Accessibility, Screen Recording, Input Monitoring and the local network. macOS shows its usual dialog the first time a program asks, and the grant is listed under infiniterm in System Settings > Privacy & Security. Nothing is asked at install or launch. Before, macOS refused most of these without asking. Full Disk Access is never asked for: add infiniterm by hand if a script needs it.
- The app icon is sharp in the Cmd+Tab switcher. It was enlarged from a small bitmap, with stair steps on the edge, and the green dot of a window colour made it worse.

### Canvas and dialogs

- A first launch opens only the "Start here" card, with a new opening: what the canvas is, then `Cmd T` for your first terminal and `Cmd Alt Left` to come back. It used to open a terminal beside it, which took the focus before the card was read.
- The find bar (Cmd+F) opens inside the card being searched, at its top right under the card's label, instead of in the window's corner. In a small or half-hidden card it narrows and stays inside the window.
- The About window has no buttons now: Enter, Escape or a click outside closes it. Check for Updates is in the app menu. In every other dialog, a button with no key of its own no longer shows an empty badge after the highlight moves to it.
- Cmd+Ctrl+Enter also grows an empty slot. Move the arrows onto a free slot (it is the size of the card you came from), press Cmd+Ctrl+Enter, and the slot grows into the free space up to a full card, the way a card does. The card you make from it has that size.

### Servers

- A new `ift connect` host starts with the default settings instead of a copy of yours, and keeps its own from then on. Hosts you already connected keep the copy they got; delete `~/.infiniterm/remotes/<host>/config` to reset one. An app started with its own `INFINITERM_DATA_DIR` keeps its settings in `<data>/config` instead of reading `~/.config/infiniterm`.

## 0.5.3 (build 610), 2026-10-04

### Servers

- `ift connect user@host` opens a second infiniterm for a server: its own window, Dock icon and canvas, with terminal cards that run on that host over ssh. The shells live in `iftd` on the server, so closing the window leaves them running and connecting again brings the same cards back. Each host gets its own colour (a tinted title bar, a chip with its name, a badge on the Dock icon; `--color` sets it), its own settings (a copy of yours the first time) and no browser cards. `ift connect user@host --check` only tests the host. It needs key login and `ift` and `iftd` installed on the server: static Linux builds (x86_64 and aarch64) are attached to each release from 0.5.3.
- `ift connect user@host --install` puts `ift` and `iftd` on a Linux server for you. This Mac downloads the package for its own version from the GitHub release, checks its checksum, and sends it through the ssh connection, so the server needs no internet, no `curl` and no Rust. Root gets `/usr/local/bin`, anyone else `~/.local/bin`. A host that is a Mac uses the app already there. Without `--install`, `ift connect` says what is missing and how to fix it; it also tells you when the server's `ift` is a different version from the app. `ift --version` prints the version. The Linux packages are attached to each release from 0.5.3; `--from <package>` installs from a file.
- Agent hooks and `ift` now work inside a remote window's cards. A Claude or Codex session running on the server shows working, waiting and done on its card, and `ift ls`, `ift send` and the rest reach the window from a server shell. One extra ssh connection carries them. Run `ift install-claude-hooks` (or `install-codex-hooks`) on the server once so the agent there calls the hook.
- A card in a remote window now starts in the server's home folder, not a Mac folder that does not exist there, and `ift sessions` no longer lists a session whose shell is gone.
- Fixed: the welcome card came back as a terminal after a relaunch, which started an extra shell each time. On a remote window that left shells on the server that no card owned.

### App

- "Window: change the title bar and Dock colour" (Cmd+Shift+P) works in every window, your own as well as an `ift connect` one. It picks a colour in two steps: a list of named colours, previewed in the title bar and the Dock icon as you move through it (Escape puts it back), or "Custom hex colour…", which asks for a code like `3b82f6`. In your own window the choice is the setting `ui.windowColor` (a name or a hex code, empty for none), which you can also edit by hand, and it tints the title bar and badges the Dock icon. In an `ift connect` window it is saved for that host; "Default: from the host name" goes back to the automatic colour, and `ift connect user@host --color RRGGBB` sets it too.
- Four `ift` commands to drive cards from a script. `ift send <card> text --enter` types into a card's shell without moving the focus (`--key ctrl-c` and others for keys). `ift read <card> --lines 20` prints what a card's terminal shows, `--all` for its history too. `ift close <card>` closes a card like Cmd+W. `ift run <command-id>` runs any command from `ift commands`. A card is its number (`7` or `#7`) or its id. `ift ls --agents` lists the cards that have an agent with the session id `claude --resume` takes.

## 0.5.2 (build 560), 2026-10-03

### App

- `ift licence <email> <key>` registers this Mac with its commercial licence key, and the About window then says who it is licensed to. Optional: nothing in the app asks for it.

## 0.5.1 (build 549), 2026-10-03

### App

- An About window: the icon, name, version and build, the author and the website, with a Check for Updates button. Open it from the app menu (About infiniterm) or the palette (App: about infiniterm). Asked for by Tarık Kavaz.
- Opening the settings (or the keybindings) focuses your own file alone. Both cards were selected before, so you had to deselect before typing. They still open side by side and close together.

### Canvas

- `ui.backgroundImage` puts a picture behind the canvas: three come with the app (`"dusk"`, `"aurora"`, `"ember"`) or give a path to your own; `ui.backgroundImageFit` is `cover` (default) or `contain`.
- `ui.windowOpacity` (0.1 to 1) makes the window see-through: the canvas, title bar and status bar fade while cards stay solid. `ui.windowBlur` blurs what is behind it.
- `ui.cardOpacity` (0.1 to 1) makes a card's background see-through so the canvas, the grid and a background image show behind it. Text stays solid. Cells a program colours itself (vim's status line) and browser cards stay opaque.
- `ui.showGrid` turns the canvas grid off (default on).
- Two settings for fitting a card (Cmd+1, Cmd+2, Cmd+3): `ui.fitPadding` sets the margin around it in pixels (default 48, 0 lets it touch the window edges) and `ui.fitMagnify` lets a fit zoom past 100% so a card fills the window.
- `ui.workspaceIsolation` (default off): Ctrl+Tab switches between the current workspace's cards only, and the status bar counts this workspace's cards. The palette still lists every card. Asked for by Tarık Kavaz.
- `ui.maximised` from 0.5.0 is gone: always-maximised was a way of working infiniterm is not built for. `Cmd Shift Enter` still maximises one card, and the fit settings above make a fit fill the window.

## 0.5.0 (build 523), 2026-10-02

### App

- A new app icon: four cards whose borders are the four card states, violet, yellow, red and green. Designed by Tarık Kavaz.

### Canvas

- `"ui.maximised": true` keeps the focused card filling the window, through new cards, closes, workspace switches and focus moves: one card at a time with the canvas behind it. Cmd+2 still shows the whole canvas, and Cmd+Shift+Enter turns it off for the session.
- The card label can sit in any corner (`ui.cardLabelPosition`: "top right", the default, "top left", "bottom left", "bottom right"), and `ui.hideLabelWhenMaximised` leaves it off a maximised card.
- The cursor is a closed hand while you pan the canvas with Cmd+drag or the middle button.

### Editor

- "Editor: open a file" opens the macOS file panel instead of asking for a typed path; a file opens in an editor card, a folder with its tree.

### Shortcuts and themes

- The shortcuts panel (Cmd+/) shows each command's id, the string keybindings.json binds, and finds a command by it. Up and Down highlight a command and Cmd+C copies its id.
- The theme picker marks the theme you have with "active" and a line under it, then lists the rest A to Z, and keeps its order while you preview; it used to re-sort on every move, so the highlighted row and the theme shown drifted apart.

## 0.4.1 (build 487), 2026-10-02

- Releases and updates come from https://github.com/ekinertac/infiniterm/releases, beside the source, from this version on. Copies on 0.4.0 and earlier found this one where they always looked and move over with it.

## 0.4.0 (build 483), 2026-10-02

### Getting started

- A first launch opens a "Start here" card beside the first terminal: the keys to start with, the mouse gestures, what the border colours mean, and which coding agents on your Mac are wired, with the one command for each that is not. "Help: open the welcome card" brings it back.
- The welcome card is a page: the document rendered, with headings, lists, code and links you can click. It never takes the keyboard; the wheel or the arrows scroll it while every other key stays the canvas's.
- The docs are in the app: "Help: open the docs" opens the same pages as infiniterm.app, with the list of pages beside them and `Cmd F` to search. They come with each build, so they match the version you run, offline.
- The shortcuts panel (Cmd+/) lists every mouse gesture, not six of them.

### Editor

- Editor cards have a status bar: the file's path, and the line and column, the selection size, the cursor count, the indentation, the encoding, the line endings and the language. Its text selects like any text, and `Cmd C` copies it.

### Fixes

- `ift -n <file>` opens the file in a card of its own again; it answered "-n takes a path" when given one.

## 0.3.0 (build 456), 2026-10-01

### Agents

- Codex and OpenCode cards show their agent's state, like Claude Code and Pi. Run `ift install-codex-hooks` (then approve the hooks with `/hooks` inside Codex) or `ift install-opencode-hooks` once. Codex sends nothing when a turn fails, so a failed Codex turn is not shown. After a reboot a lost session offers its own agent's resume command (`codex resume <id>`, `opencode --session <id>`).
- A green (done) card turns grey once you have looked at it for a moment or typed into it, and the workspace tab's dots show every done card you have not looked at yet.
- "Card: clear the state colour" in the palette greys a card's ring and tab dot by hand.
- The transcript card tells speakers apart: a message from another agent session is its own turn with the sender's name, a background task finishing is one faint line, and a message the session sent reads in full.

### Closing and reopening cards

- Closing a terminal card no longer kills what runs in it straight away. A build or an agent mid-turn runs to its end; anything quiet for a minute is then ended. A closed card whose agent is waiting for you is kept, the status bar says so, and Alt+T brings it back. Reopening a card (Cmd+Z, Cmd+Shift+T) before it ends gives you the program back mid-work.
- Cmd+Shift+T reopens the last closed card, as in a browser. The placement menu moved to Cmd+Ctrl+T.

### Canvas

- Drag on empty canvas to draw a selection rectangle; Shift+drag adds to the selection. Cmd+click adds a card to the selection or takes it out, and Shift+click works on a card's label and frame too. Drag any selected card by its frame or label to move the whole selection.
- Dragging a card shows the grid's slots for a card of its size and snaps to one when it is close; tidy puts cards back on that grid, groups and split cards kept together, and group frames hug their cards.
- Cmd+3 fits the selected cards when several are selected, else the focused card's group, else the block of cards around it.
- Cmd+T fills the holes in your grid of cards before it grows the canvas, wherever the grid sits.
- Cmd+Ctrl+Enter grows a card into the gap it sits in, from whichever corner that takes.
- A dialog, the palette, the address bar and the shortcuts panel keep every Cmd and Ctrl shortcut to themselves while they are open.

### Terminal

- Cmd+= and Cmd+- change the terminal font size for every terminal card, and the size is saved; the canvas zooms with Cmd+scroll, a pinch or the palette.
- Visual mode (Cmd+Shift+C): a keyboard cursor over the output and the scrollback, with Mac keys and vim keys, to select and copy without the mouse. Escape leaves.
- The zsh command line selects like a Mac text field: Shift with the arrows, Alt+arrows, Home and End selects, typing or pasting replaces the selection, Cmd+C and Cmd+X copy and cut it. Cmd+Backspace and Cmd+Delete delete to the start and end of the line.
- New settings: `terminal.copyOnSelect`, `terminal.scrollMultiplier`, `terminal.padding` and `terminal.env`; `terminal.shell` takes arguments.
- A fresh install opens in the Violite colour scheme.

### Editor

- Multiple cursors: Cmd+click, Ctrl+Shift+Up/Down, Cmd+D, Ctrl+Cmd+G, Cmd+Shift+L; Escape goes back to one.
- Folding by indentation: Cmd+Alt+[ and Cmd+Alt+], with Shift for every top-level block, or a click on a line number.
- A git gutter: green, yellow and red marks beside lines added, changed or removed since the last commit.
- Ctrl+- jumps the caret back to where it was before its last leap, Ctrl+Shift+- forward again.

### `ift`

- `ift usage` lists the commands and mouse gestures you used in the last 30 days and the ones you never did, from a log kept only on your Mac.
- When a hook installer cannot find `infiniterm-hook`, the advice names a build command that works.

### Fixes

- An update downloaded while an older build ran no longer replaces a newer build installed since.
- Leftover sessions from closed cards are reliably ended at launch.
- The status bar's frame counter no longer shows a low number in orange at rest, and is off by default (`ui.showFps`).
- Releases are tagged with plain version numbers (`v0.3.0`).

## 0.2.0 (build 356), 2026-09-26

### Editing

- `ift <file>` inside a terminal card opens the file in an editor laid over that card, ready to type in, and waits until you close it, the way vim does. The prompt comes back when you close it, so `EDITOR=ift` (or `GIT_EDITOR=ift`) works for `git commit`. `ift -n <file>` still opens a card of its own.
- A file that does not exist yet opens empty and the first save creates it; closing without saving leaves nothing on disk. A missing directory is refused before anything opens. Any word that is not one of `ift`'s commands is taken as a file name.
- Closing unsaved work asks Save, Don't Save (Cmd+D) or Cancel, as macOS does. Save closes only once the file is actually written. This replaced a second Cmd+W that discarded work on a double press.
- Saving an untitled buffer starts the field on its directory and `untitled.txt` with only the name selected. An existing file is asked about before it is replaced.
- `file:20` puts line 20 in the middle of the view, with the lines above it showing.

### Canvas

- Cards move to another workspace from the palette: "Card: move to workspace…", then the workspace or a new one. The card takes a free slot there and you stay where you are.
- Dialog buttons can be walked with the arrows and Tab; Enter presses the highlighted one.

### Terminal

- Cmd+F finds in the card you are on, including a terminal's whole scrollback, with every match highlighted and a count. Cmd+G / Cmd+Shift+G step while the bar is open. Cmd+E finds the selected text. Escape leaves the match selected, so Cmd+C copies it.
- Card hints moved from Cmd+F to Cmd+J, and a jump frames the card you land on.

### Fixes

- Cmd+Z no longer closes a card you opened; undo walks back moves, resizes and closes only.
- A hint letter is no longer typed into the card it jumps to.

## 0.1.0 (builds 308 to 344), 2026-09-23 to 2026-09-25

### Releases

- Notarized releases friends can install from a DMG, and an updater that checks every six hours, verifies the signature and installs on the next restart. The status bar shows the build number, and a downloaded update says so until you restart.

### Card states

- Any command colours its card, not only an agent: one that runs 5 seconds or more shows working, then done; any failure shows at once. zsh marks each command (OSC 133) through a small integration loaded without touching your dotfiles; programs can also report progress (OSC 9;4).
- Failed is its own state, in red. Working moved from Claude's clay orange to violet, because red and orange blur at fit-all zoom.
- A Claude card keeps its session's name across a relaunch.

### Canvas

- Cmd+T fills a square block from the top-left, whichever card you are on, and a closed card's slot is filled first. New cards are 16:9 and sized to the window (`cards.shape`, `cards.width`, `cards.height`).
- Card numbers are the lowest free number, so they stay small.
- "Canvas: tidy the cards into a block" puts hand-scattered cards back in order.
- Full screen covers the notch instead of leaving a black strip (`ui.fullscreen`).
- Middle-button drag pans; holding the left button and clicking the right fits everything.
- Card labels grow less as you zoom out.
- Cmd+Ctrl+Enter grows a card the other way when right and down are full.

### Terminal

- Prompt icons draw on any Mac: a Nerd Font is bundled as the fallback.
- Emoji built from several characters (⚠️, 🏃‍♀️) draw as emoji.
- Text stays text at fit-all on a screen full of cards, and on Retina down to smaller sizes; it turns to bars only when there is too much of it to draw quickly.
- Cmd+click opens a domain written without `https://`.

### Editor

- The first batch of Sublime's defaults: line moves and duplicates, brackets that close themselves, selection growing by word, line and bracket, and palette transforms (case, sort, unique, trim).
- An editor you are not in takes no keys; Enter or a click is the way in.

### Fixes

- A card is dimmed once when another app is in front, not twice.

## Before the first release, 2026-09-14 to 2026-09-22

The Rust app replaced the Tauri one over these nine days: spikes on the 14th, the port in phases on the 15th and 16th, then daily use.

### Canvas and cards

- An infinite zoomable canvas of terminal, editor, diff, transcript and browser cards, with workspaces, groups, selections, phantom slots for new cards and a keyboard route to everything.
- Dragging a card moves a ghost that snaps to slots; dropping on a card swaps them; Escape cancels. Alignment guides, and a frame that shows it can be dragged.
- Cmd+Z / Cmd+Shift+Z for moves and resizes, and for closed cards. Closing returns to the card you were on before.
- Cmd+Ctrl+Enter grows a card into the free space; Cmd+Alt+S picks a size; Cmd+Ctrl+W closes a card and leaves its space free.
- Ctrl+Tab switches cards the way Cmd+Tab switches apps, most recent first.
- Every card has a number; the palette finds cards and workspaces by name; double-click fits a card or everything.
- Workspace tabs carry one dot per card that lights when its agent works, waits or finishes while you are away.
- Cmd+Shift+H masks a card with a decoy while somebody reads your screen; Cmd+Shift+L locks a card against closing.
- Snippets: plain files in a folder, pasted into the focused card from the palette (Cmd+Ctrl+S).
- A keycast overlay for recordings, showing each shortcut and the command it ran.

### Terminal and sessions

- Real shells in cards on alacritty's grid, 26 cards flooding at 110 fps on a 120 Hz display.
- Sessions outlive the app: our own daemon, `iftd`, keeps each card's shell running across a quit and its scrollback across a reboot, with `claude --resume` ready as the card's last history line. tmux was tried as the backend for one evening and kept only as an option.
- `ift sessions` and `ift attach 7` reach a card's shell from outside the app, even with the app closed.
- Shift+Enter breaks the line in Claude Code; Turkish characters through Option; the emoji panel, dead keys and input methods; one zsh history per card.
- Selection with Shift+click and edge scrolling, and a copy across a wrapped paragraph reads as one line.
- Physical-key shortcuts, so every keyboard layout gets the keys the panel shows.

### Agents

- Claude Code and Pi colour their cards through hooks: working, waiting on you, done. Every change is logged to `agent.log`.
- A card takes the name its agent gave the session.

### Editor, diff and transcript cards

- An editor with tree-sitter highlighting for seventeen languages, find and replace, undo, a file tree, tabs with a focus lock, drafts that survive a quit, and pictures shown instead of read.
- A diff card with the changed files and blame; a transcript card for an agent's session.

### Browser

- Chromium in a card with the Claude in Chrome extension, Google sign-in, tabs with a focus lock that gives the page Chrome's own shortcuts, an address bar (Cmd+L) that decides between address and search, back and forward, find in page, and a right-click menu.
- More than one extension can be loaded; `ift install-extension` adds one.

### `ift`

- `ift <path>` opens a card; `ift ls`, `ift diff`, `ift name`, `ift group`, `ift omni`, `ift commands`; tables on a terminal and tabs into a pipe; zsh completion.

### App

- Settings as flat dotted keys (`terminal.fontSize`) with a documented defaults file, themes from any `.itermcolors`, an interface size multiplier, a signed and notarized bundle, and Cmd+Ctrl+Shift+R to restart.
