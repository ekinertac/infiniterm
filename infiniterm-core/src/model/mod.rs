//! The app model: every store of the reference (`cards.svelte.ts`,
//! `selection.svelte.ts`, `workspaces.svelte.ts`, `groups.svelte.ts`,
//! `viewport.svelte.ts`, `paletteState.svelte.ts`, `notice.svelte.ts`,
//! `uiScale.svelte.ts`, `persistence.svelte.ts`) as one plain struct, and
//! every command of `src/lib/commands/*` as a method on it.
//!
//! Plain and synchronous on purpose. Anything the reference did as a Svelte
//! effect is done at the mutation site here (`set_focus` is where "a plain
//! focus change empties the extras" and "a phantom is exclusive with focus"
//! live); anything it did to the outside world (animate the viewport, kill a
//! PTY, notify, log, open a URL) is pushed as an `Effect` for the ui crate
//! to perform after the command returns; anything it awaited (a prompt) is
//! a `Pending` value the prompt hands back with the answer. Time comes in
//! through `now_ms`, set by the ui once per frame, so nothing here reads a
//! clock and every rule is testable.
//!
//! The model knows rects, ids and kinds, never what a card body draws: that
//! is the rule that keeps a Wayland surface possible later. Split by domain
//! like the reference's commands directory; the registry is `commands.rs`
//! and `register_commands` fills it.
pub mod canvas_cmd;
pub mod cards_cmd;
pub mod color_cmd;
pub mod context;
pub mod cover;
pub mod dev_cmd;
pub mod find_cmd;
pub mod focus_cmd;
pub mod groups_cmd;
pub mod hooks_in;
pub mod ift_in;
pub mod lifecycle;
pub mod omni_cmd;
pub mod palette_state;
pub mod persist;
pub mod reading_cmd;
pub mod register;
pub mod settings_in;
pub mod tabs_cmd;
pub mod window_fit_cmd;
pub mod workspaces_cmd;

use crate::agent_state::AgentState;
use crate::backend::PaneId;
use crate::cards::default_size;
use crate::config::{default_config, Config};
use crate::grid::{Point, Rect, Size, HALF_CELL};
use crate::groups::{group_bounds, UNGROUPED};
use crate::keymap::{default_keymap, Keymap};
use crate::layout::block_slot;
use crate::palette_usage::Usage;
use crate::saved_layout::CardKind;
use crate::slots::Slot;
use crate::viewport::{bounding_rect, Viewport};
use crate::workspaces::{next_name, Workspace, INITIAL_VIEWPORT};
use serde_json::Value;
use std::collections::HashMap;

pub use palette_state::PaletteState;

/// A card. Fields marked runtime-only are not saved; a restored card starts
/// with no backend and no agent state and gets both when its shell spawns.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub id: String,
    pub kind: CardKind,
    /// An editor's file, a transcript's session file; `None` for an untitled
    /// buffer or a terminal.
    pub path: Option<String>,
    /// The directory an editor's explorer is rooted at.
    pub root: Option<String>,
    pub explorer: bool,
    /// The sidebar's width in card pixels, or `None` for the default.
    pub sidebar: Option<f64>,
    pub sidebar_top: bool,
    /// A browser card's page.
    pub url: Option<String>,
    /// A browser card's page zoom, or `None` for the config default.
    pub zoom: Option<f64>,
    /// Every tab's url, active one included. Empty for a single-tab card:
    /// `url` alone still says where it is, the way it always has. SAVED
    /// only when there are more than one (`saved_layout::SavedCard::tabs`).
    pub tabs: Vec<String>,
    /// Index into `tabs`. Meaningless while `tabs` is empty. SAVED
    /// alongside `tabs`.
    pub active_tab: usize,
    /// Urls closed since the card opened, most recent last, for
    /// `browser.tab.reopenClosed`. Runtime-only: closed tabs do not
    /// survive a restart.
    pub closed_tabs: Vec<String>,
    /// Tab moves (`from`, `to`) since the ui last looked, oldest first
    /// (`Model::move_tab`, #682). The bodies hold each tab's live state and
    /// match it to `tabs` by handle, which cannot tell two untitled buffers
    /// (or two tabs on one url) apart, so a reorder is handed over as the
    /// move itself. Drained by `editors.rs` and `browsers.rs`. Runtime-only.
    pub tab_moves: Vec<(usize, usize)>,
    /// Whether this browser card's keyboard is locked to the page (real
    /// Chrome shortcuts) rather than the app's. Mirrored from
    /// `BrowserBody`'s own focus state every frame (`browsers.rs`); never
    /// written by core itself except through that mirror, and never
    /// saved, the way `osc_title` and `dirty` are not.
    pub locked: bool,
    /// A program for a terminal card to run INSTEAD of the shell (through
    /// `$SHELL -lc`); the card closes when it exits. Runtime-only: a restored
    /// card is a plain shell, because relaunching an agent nobody asked for
    /// on every start is worse than an empty prompt where it was.
    pub command: Option<String>,
    /// The session file of the agent in this card, from its hook events.
    /// Runtime-only; what `card.transcript` opens.
    pub transcript_path: Option<String>,
    /// The last Claude Code session this card ran, from its hook events.
    /// SAVED (`agentSession`): after a reboot the card's shell is new and
    /// the ring is all that is left, so the lost-session notice can offer
    /// `claude --resume <id>` ready to paste. Never cleared by the app;
    /// the next hook event overwrites it.
    pub agent_session: Option<String>,
    /// The agent that session belongs to, by its adapter's name; `None` is
    /// Claude Code. SAVED (`agentKind`) beside `agent_session`.
    pub agent_kind: Option<String>,
    /// Opened from a saved workspace that kept `agent_session` (#852): the
    /// ui's spawn prints the resume command over the new shell and puts it
    /// in the card's history. Runtime-only, consumed by that one spawn.
    pub offer_resume: bool,
    /// The agent session running in this card now: set by its hook events,
    /// cleared by its `SessionEnd` and by the shell's end of the command.
    /// While it is set, a headless run's events from another session (a
    /// hook script's background `claude -p`) are dropped (#854). Runtime-only.
    pub live_session: Option<String>,
    /// `card.protect` (Cmd+Shift+L): the card cannot be closed, by Cmd+W,
    /// by its workspace closing, or by its shell exiting (a fresh shell
    /// takes the pane instead). SAVED (`protected`); the label wears a lock
    /// and a different ground. Not `locked`, which is the keyboard's.
    pub protected: bool,
    /// A short handle for talking about the card ("close #7"), shown ahead
    /// of the label. Given once, at creation, from a counter that only
    /// grows within a session, so two cards never share one while you look
    /// at them; SAVED, so it is the same after a restart. Zero in a file
    /// from before the field, and assigned on load.
    pub number: u32,
    /// This card's shell, as an opaque handle in whichever backend holds it
    /// (a tmux window id like `@7`, or a daemon session id). SAVED, unlike
    /// every other runtime fact about a shell: it is the only thing that
    /// lets a restored card find the session it had rather than start a
    /// new one.
    pub session: Option<String>,
    /// Whether the program in this pane speaks the kitty keyboard protocol.
    /// Mirrored from the body every frame and SAVED, because a program
    /// announces itself only at startup and an adopted card's startup is
    /// long out of the ring. See `saved_layout::SavedCard::kitty_keys`.
    pub kitty_keys: bool,
    /// The title the program in this card set through the terminal (OSC 0
    /// or 2). Runtime-only and NEVER `title`: that is a name somebody chose
    /// and a program must not overwrite it, which is what LAYOUT_VERSION 2
    /// was about. Used for the label only while an agent is in the card,
    /// where the title is the session's name and a plain shell's is noise.
    pub osc_title: Option<String>,
    /// A browser card's active tab's page title, mirrored from the body
    /// every frame (`browsers.rs`) for the Ctrl+Tab switcher (#746).
    /// Runtime-only: the page says it again once it loads.
    pub page_title: Option<String>,
    /// The buffer differs from the file on disk. Runtime-only.
    pub dirty: bool,
    /// Where an editor puts the caret when it opens. Runtime-only, consumed once.
    pub line: Option<u64>,
    /// The grammar an editor loaded, for the badge. Runtime-only.
    pub language: Option<String>,
    /// An editor that refuses edits (the generated config files). Runtime-only.
    pub read_only: bool,
    /// A decoy is drawn over this card (`card.mask`): somebody is reading
    /// your screen. Runtime-only; a restart shows the card.
    pub masked: bool,
    /// `ift attach` took this card's session from under the app. The shell
    /// runs on; the card shows so and takes no keys, and `terminals.rs`
    /// takes the session back when that client lets go. Runtime-only.
    pub displaced: bool,
    pub rect: Rect,
    pub z: f64,
    /// A name somebody CHOSE. Never seeded from the directory or the OSC
    /// title; the label is derived (`card_label.rs`).
    pub title: String,
    pub cwd: String,
    pub pane_id: Option<PaneId>,
    /// Epoch ms of the last output chunk; drives the activity heuristic.
    pub last_output_at: f64,
    /// Authoritative when hooks report; `None` falls back to the heuristic.
    pub agent: AgentState,
    pub last_event_at: f64,
    /// Epoch ms of the last Notification; changing it retriggers the blink.
    pub notified_at: f64,
    /// Set when the shell could not start, so the card can show why.
    pub error: Option<String>,
    /// The remote session this shell sits in, from the process table.
    pub remote: Option<String>,
    /// The foreground process, from the process table.
    pub proc: Option<String>,
    /// Which canvas this card is on. Empty only between creation and
    /// `ensure_workspace`.
    pub workspace_id: String,
    /// Membership lives on the CARD so the group's frame is derived.
    pub group_id: Option<String>,
    /// The soft group: a token shared with the cards this one was split from
    /// or into. Its one use is `reclaim` on close.
    pub soft_group_id: Option<String>,
    /// The card this one was split from: the one hint `reclaim` takes.
    pub split_from: Option<String>,
}

impl Card {
    /// An agent has run here: this session's hooks gave a transcript, or
    /// the save file kept its session id. The transcript alone is runtime,
    /// so after a relaunch an idle Claude card lost its name to the
    /// directory until its next hook (2026-09-25); the saved id holds.
    pub fn runs_agent(&self) -> bool {
        self.transcript_path.is_some() || self.agent_session.is_some()
    }

    /// A terminal card whose shell the ui has not started yet: no pane, no
    /// error from a failed start, not taken by `ift attach`. The ui starts
    /// it in `reconcile_terminals`, which the frame runs; a minimised window
    /// draws no frames, so the poll asks this to run it there too, or a card
    /// made by `ift` or the phone waits for the window to come back.
    pub fn awaits_shell(&self) -> bool {
        self.kind == CardKind::Terminal
            && self.pane_id.is_none()
            && self.error.is_none()
            && !self.displaced
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Phantom {
    pub rect: Rect,
    pub group_id: Option<String>,
}

/// Which card is active, and the modes that sit on top of that.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub focused_id: Option<String>,
    /// Maximise shows whichever card is FOCUSED rather than remembering its
    /// own id, so moving focus while maximised flips through cards at full
    /// size, the way tmux zoom plus pane switching behaves.
    pub maximized: bool,
    /// An empty slot the arrows landed on: a hollow card, filled by Enter.
    /// Exclusive with a focused card, which is what lets Enter mean "make
    /// the card" rather than reach a shell.
    pub phantom: Option<Phantom>,
    /// Cards selected BESIDES the focused one, in the order added.
    pub extra: Vec<String>,
    /// Empty slots selected besides the current phantom.
    pub phantom_extra: Vec<Phantom>,
    /// Slot-picking mode: every empty slot around the cards, lettered.
    pub slot_picks: Vec<Slot>,
    /// Hint mode: a letter on every card on this canvas, by card id.
    pub hints: HashMap<String, char>,
}

/// A focus, from the moment it landed until it leaves or earns its place.
#[derive(Clone, Debug, PartialEq)]
pub struct FocusVisit {
    pub id: String,
    pub since: f64,
    pub earned: bool,
    /// Something was typed into this card while it held the focus.
    pub typed: bool,
}

/// The card switcher's state while it is up: the rows it offered when it
/// opened (frozen, so stepping cannot shuffle under the hand) and where
/// the selection is.
#[derive(Clone, Debug, PartialEq)]
pub struct Switcher {
    pub list: Vec<String>,
    pub index: usize,
}

/// One-shot work for the ui crate, pushed by commands and drained after each.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    AnimatePan {
        x: f64,
        y: f64,
    },
    AnimateZoom {
        scale: f64,
        anchor_world: Point,
        anchor_screen: Point,
    },
    AnimateFit(Viewport),
    /// Direct manipulation or a fit began; any in-flight animation stops.
    CancelAnimation,
    KillPane(PaneId),
    /// A parked card was reopened: let go of its pane (it stays running)
    /// and list its session as live, so the new body adopts it and the
    /// ring's replay redraws the screen the card missed while closed.
    ReleasePane(PaneId),
    KillAllPanes,
    /// `app.keycast`: the ui owns the overlay and its clock.
    ToggleKeycast,
    /// `app.fullscreen`: the ui sends `toggleFullScreen:` to the window,
    /// the message the green button sends, so both take one path.
    ToggleFullScreen,
    /// `app.update.check`: ask the updater thread for a check now.
    CheckForUpdate,
    /// `app.update.install`: swap in the staged update and restart.
    InstallUpdate,
    /// Re-read the snippets folder into `Model::snippets`, seeding it when
    /// missing; before the snippet picker opens.
    RefreshSnippets,
    /// Write a workspace's snapshot under `name` (#715): `text` is
    /// `Model::workspace_snapshot_text`, the folder `saved_workspace.rs`'s.
    SaveWorkspaceFile {
        name: String,
        text: String,
    },
    /// Re-list the saved workspaces into `Model::saved_workspace_names`;
    /// before their picker opens.
    RefreshSavedWorkspaces,
    /// Read the saved workspace of this name and hand its text (`None`: no
    /// such file) to `Model::open_saved_workspace`.
    LoadSavedWorkspace(String),
    /// Delete the saved workspace of this name (#796), asked first
    /// (`Pending::DeleteSavedWorkspace`).
    DeleteSavedWorkspaceFile(String),
    /// Re-list the hosts this Mac has joined into `Model::joined_hosts`
    /// (#891, `joined_hosts.rs`); before their picker opens.
    RefreshJoinedHosts,
    /// Run `ift join` with these arguments (a `JoinRecord::args`): a host
    /// picked from "Join: connect to host…".
    JoinHost(Vec<String>),
    /// Remove the viewer folder of this name (#891), asked first
    /// (`Pending::ForgetJoinedHost`).
    ForgetJoinedHost(String),
    /// "Git: switch branch…" (#750): list the branches of the repository
    /// `dir` is in and hand them to `Model::open_branches`, or git's error
    /// to `Model::notify`.
    ListBranches(String),
    /// A branch picked: `git switch` in `repo` to the ref `refname`
    /// (`git_branches::switch`), the outcome as a notice.
    SwitchBranch {
        repo: String,
        refname: String,
    },
    /// "Git: init a repository here" (#754): `git init` in the folder `dir`
    /// is (`git_branches::init`), the outcome as a notice.
    GitInit(String),
    /// Paste `text` into the card's body as Cmd+V would: bracketed when the
    /// program asked for it, inserted at the caret in an editor.
    PasteText {
        card_id: String,
        text: String,
    },
    ClearPane(PaneId),
    /// `terminal.redraw` (#447): ask the program in this pane to repaint,
    /// through `Panes::redraw`; the ui knows the card's size and, in a
    /// viewer, joins the session again.
    RedrawPane(PaneId),
    WritePane(PaneId, Vec<u8>),
    DraftDelete(String),
    /// These cards are about to move: their rects as they are now, so the
    /// ui can glide each from there to wherever the command put it.
    MarkSwap(Vec<(String, Rect)>),
    /// Cmd+E on a terminal: the ui reads its selection and calls
    /// `Model::find_with`.
    FindSelection(String),
    /// "Editor: open a file…": the ui shows the macOS open panel (#64) and
    /// hands the pick to `Model::open_picked`, beside `from`.
    PickFile {
        from: Option<String>,
        /// The editor card the file opens in as a tab (#265).
        into: Option<String>,
    },
    /// Cmd+Shift+C: visual mode on this terminal card; the grid is the
    /// body's, so the ui turns it on (`Grid::visual_enter`).
    Visual(String),
    /// The window's colour changed (`window.color`): the ui redraws the Dock
    /// icon (no colour is the plain icon) and, in a remote instance, for
    /// `Save` or `Forget`, writes or removes `remote.json`. A local choice is
    /// saved by the model as the setting `ui.windowColor`.
    WindowColor {
        color: Option<crate::remote_identity::Rgb>,
        save: WindowColorSave,
    },
    /// The ui theme in force names another Dock picture (`ui.icon`): the ui
    /// sets it under the window-colour badge. Sent when the choice changes,
    /// never twice for the same one.
    AppIcon(crate::app_icon::AppIcon),
    /// `ift read`: the ui answers request `request_id` with the card's text,
    /// since only the terminal body holds its grid (#127). `ansi` asks for
    /// the screen with its colours.
    ReadCard {
        request_id: u64,
        card_id: String,
        last: Option<usize>,
        scrollback: bool,
        ansi: bool,
    },
    /// The late answer to an `ift` request (`edit`, when its cover closes).
    CliReply {
        id: u64,
        ok: bool,
        text: String,
    },
    OpenUrl(String),
    /// An app link (`slack://...`, #668) the person said yes to: macOS opens
    /// the app registered for its scheme.
    OpenAppLink(String),
    /// `app.settings` with `ui.settings` on (#745), or `app.settings.window`
    /// (#885): the ui opens the settings window, or brings the open one forward.
    OpenSettingsWindow,
    /// Written into settings.json through `patch_json_text`.
    SaveSetting {
        path: String,
        value: Value,
    },
    /// Written into the ui theme in force (#511), the way `SaveSetting` writes
    /// settings.json: a look key such as `ui.windowColor` is the theme's.
    SaveLook {
        path: String,
        value: Value,
    },
    LoadTheme(String),
    /// A viewer needs the host's config folder to open its settings (#559):
    /// the app asks the file service (`home`) and answers with
    /// `Model::host_config_known`.
    AskHostConfig {
        keybindings: bool,
    },
    RefreshThemes,
    /// Read `ui-themes/<name>.json` and hand its text (`None`: no such file)
    /// to `Model::apply_ui_theme_text`. From `ui.theme` changing and from the
    /// ui theme picker's preview.
    LoadUiTheme(String),
    /// Re-list `ui-themes/` into `Model::ui_theme_names`; before the picker opens.
    RefreshUiThemes,
    /// Onto the system clipboard. The model never touches it directly:
    /// only the ui has an App to write through.
    Copy(String),
    /// A file shown selected in Finder (Explorer on Windows): the editor
    /// tab menu's Reveal in Finder (#908).
    RevealInFinder(String),
    /// The omnibox asked for completions. Answered off the UI thread; a
    /// response for a superseded query_id is dropped by the model.
    FetchSuggestions {
        query_id: u64,
        query: String,
    },
    /// An action the editor body owns; the card frame forwards it.
    Editor {
        card_id: String,
        action: EditorAction,
    },
    /// An action on a terminal's selection or the clipboard, which only the
    /// ui can reach (the right-click menu's Copy, Paste and Search).
    Terminal {
        card_id: String,
        action: TerminalAction,
    },
    /// An action the page owns, for the same reason.
    Browser {
        card_id: String,
        action: BrowserAction,
    },
    /// Find in page. A None request ends the search and clears every
    /// highlight, which must happen whenever the bar closes.
    Find {
        card_id: String,
        request: Option<FindRequest>,
    },
    Log(String),
    Warn(String),
    /// A line for `agent.log`. The staleness sweep writes here rather than
    /// to stderr: an installed app has no terminal, so a card going
    /// colourless left no trace anywhere, which is exactly the event
    /// somebody needs to see.
    AgentLog(String),
    /// Phone pushes for cards that now need you (#616). The ui reads the
    /// topic file, and with no topic makes no request at all.
    PushNotify {
        server: String,
        pushes: Vec<crate::push_notify::Push>,
    },
    /// A push for the phone app through the relay (#649). `alert` is the card
    /// that needs you, or `None` for a body that only refreshes the coloured
    /// list. `cards` is always every coloured card.
    PushRelay {
        host: String,
        alert: Option<crate::push_notify::RelayAlert>,
        cards: Vec<crate::push_notify::ColouredCard>,
    },
    Reload,
    /// Quit and come back: the ui saves, arranges for something outside the
    /// process to reopen the bundle once it is gone, and exits. The window
    /// frame is already in `window.json`, so size and position return on
    /// their own.
    Restart,
    /// Open macOS's Emoji & Symbols panel. What it inserts comes back
    /// through the ui's input handler, not as a key.
    ShowCharacterPalette,
    /// A palette entry or an ift verb that runs a registered command: the
    /// registry lives outside the model, so the ui runs it.
    RunCommand(String),
    /// `dev.stress.zoom` step `n` began: the ui logs its frame rate.
    LogFps(u32),
    /// `dev.stress.dims`: the ui logs every terminal's grid and cell size.
    LogDims,
}

/// The parts of a `when`'s context only a card body can answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UiContext {
    pub suggest_widget_visible: bool,
    pub find_widget_visible: bool,
    pub editor_has_selection: bool,
    pub terminal_has_selection: bool,
    /// The focused browser page's history, both ways.
    pub can_go_back: bool,
    pub can_go_forward: bool,
}

/// What a browser page's right-click landed on, kept while that menu is open
/// so its rows (`pageLink` ...) and the link commands can see it. Cleared
/// when the menu closes, whichever way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageHit {
    pub link_url: Option<String>,
    pub editable: bool,
    pub selection: bool,
}

/// What a terminal card's context menu asks of the ui.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalAction {
    /// The selection to the clipboard.
    Copy,
    /// The clipboard into the program, bracketed when it asked.
    Paste,
    /// The selection as a web search in a browser card.
    SearchSelection,
}

/// What the file tree's context menu does to the row it was opened on (#281).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeAct {
    /// A file opens in a tab; a folder opens or closes.
    Open,
    RevealInFinder,
    CopyPath,
    CopyRelativePath,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorAction {
    /// A file tree row's menu action; the ui knows which row.
    Tree(TreeAct),
    Save,
    Find,
    /// A toggle of the find panel (#602), for the palette and the keymap as
    /// well as the panel's buttons; it opens the panel when it is closed.
    FindToggle(FindToggle),
    GoToLine,
    /// `editor.format`: run the language's formatter over the text now.
    Format,
    /// Cmd+R in a locked editor: the ui lists the open file's symbols and
    /// hands them to `Model::open_symbols`.
    GoToSymbol,
    /// Cmd+P: the ui lists the files under the card's folder and hands them
    /// to `Model::open_quick_files`.
    GoToFile,
    /// Cmd+Shift+F: the ui searches the project for `Model::files_job`'s
    /// find and hands the hits to `Model::open_grep`.
    FindInFiles,
    /// Replace in files, first half: the ui counts the matches and asks.
    ReplaceInFilesCount,
    /// Replace in files, second half, after the yes: the ui writes the files.
    ReplaceInFilesApply,
    /// Reviewing what changed on disk under the buffer (an agent's edit).
    Change(ChangeAct),
    ToggleBlame,
    ToggleExplorer,
    /// Leave the text: the lock is dropped and the card is an ordinary card
    /// on the canvas again (`browser.leave`, #265).
    Unlock,
    /// A palette-only text transform (Batch 1, 2026-09-24): no chord of its
    /// own, reachable only through the command palette, `cards_cmd.rs`'s
    /// `editor.transform.*` entries.
    Transform(TextTransform),
    /// `editor.toggleComment` (#697): comment or uncomment the lines under
    /// every cursor, in the language's comment style.
    ToggleComment,
    /// `editor.toggleWrap` (#798): wrap or unwrap the focused tab's long
    /// lines, over `editor.wrap`, for this session.
    ToggleWrap,
    /// `editor.selection.expand` / `.shrink` (#778): the selection grows to
    /// the enclosing syntax node, and steps back the way it grew.
    ExpandSelection,
    ShrinkSelection,
    /// Spell check's commands (#850).
    Spelling(SpellAct),
}

/// The find panel's switches: what a query means, and where it looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindToggle {
    Regex,
    MatchCase,
    WholeWord,
    /// Only inside the selection the toggle was pressed with.
    InSelection,
}

/// One matching line of a project search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrepHit {
    /// Relative to the searched folder.
    pub path: String,
    pub line: usize,
    pub text: String,
}

/// What Find in Files lists and which card a pick opens into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrepState {
    pub card_id: String,
    pub root: String,
    pub hits: Vec<GrepHit>,
}

/// A project-wide find (and replace): what was typed, for the ui to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilesJob {
    pub card_id: String,
    pub find: String,
    /// Empty for a plain find.
    pub replace: String,
    pub regex: bool,
}

/// One row of Go to Symbol.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolRow {
    pub name: String,
    /// "fn", "struct", ...; empty for a heading, whose name carries its level.
    pub kind: String,
    /// 1-based.
    pub line: usize,
    pub depth: usize,
}

/// What Go to Symbol lists and which card a pick moves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolsState {
    pub card_id: String,
    pub rows: Vec<SymbolRow>,
}

/// What Go to File lists and which card a pick opens into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickOpen {
    pub card_id: String,
    /// The folder the paths are relative to.
    pub root: String,
    pub files: Vec<String>,
}

/// What "Git: switch branch…" lists (#750) and the repository a pick switches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchesState {
    /// The repository root, absolute.
    pub repo: String,
    pub rows: Vec<crate::git_branches::Branch>,
}

/// What the spelling palette lists (#850) and which card a pick corrects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpellingState {
    pub card_id: String,
    pub guesses: Vec<String>,
}

/// Spell check's commands (#850), each on the misspelled word at the caret
/// (a right-click on one selects it first).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpellAct {
    /// Select the next misspelled word, wrapping to the top.
    Next,
    /// The checker's guesses in the palette.
    Suggest,
    /// Into the user's dictionary, for every Mac app.
    Learn,
    /// Not flagged again until the app quits.
    Ignore,
    /// Replace the word with this guess, by its index in the guesses the
    /// editor last offered (the palette's or the menu's).
    Use(usize),
}

/// What a reviewer does with the parts of a file that changed on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeAct {
    /// Put the changed part under the caret back.
    Revert,
    RevertAll,
    /// Keep the changes; the gutter goes back to showing HEAD's.
    Accept,
    Next,
    Prev,
}

/// A pure function in `infiniterm_editor::transforms`, picked by name here
/// since the model crate cannot depend on the ui crate that runs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextTransform {
    Upper,
    Lower,
    Title,
    Snake,
    Kebab,
    Camel,
    SortLines,
    UniqueLines,
    ReverseLines,
    TrimTrailingWhitespace,
    RemoveBlankLines,
    StripLineNumbers,
    IndentTabsToSpaces,
    IndentSpacesToTabs,
}

/// What a browser card's page is asked to do. History is the page's own,
/// not the model's: only the surface knows where it has been.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserAction {
    Back,
    Forward,
    Reload,
    /// The page's edit commands, for its context menu and the palette.
    Cut,
    Copy,
    Paste,
    /// Open DevTools for this page in a card beside it (the ui owns the
    /// port and the page's target id).
    DevTools,
}

/// Find in page. `next` false is a new search, true steps through the one
/// already running; `forward` is the direction of that step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindRequest {
    pub text: String,
    pub forward: bool,
    pub next: bool,
}

/// What a prompt's answer is for. Handed back with the answer by `settle`.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    RenameCard(String),
    NameGroup(Vec<String>),
    RenameGroup(String),
    RenameWorkspace(String),
    /// `workspace.saveAs` (#715): the name to save this workspace under.
    SaveWorkspaceAs(String),
    /// The name typed for `SaveWorkspaceAs` is already saved: yes writes
    /// workspace `id` over it.
    ReplaceSavedWorkspace {
        id: String,
        name: String,
    },
    /// `workspace.deleteSaved` (#796): yes deletes the saved workspace of
    /// this name.
    DeleteSavedWorkspace(String),
    /// `join.forget` (#891): yes removes this viewer folder.
    ForgetJoinedHost(String),
    CloseWorkspace(String),
    /// A browser card's page sent the card to another app's link (#668): yes
    /// hands it to macOS.
    OpenAppLink(String),
    /// A single browser card with more than one tab, asked before `Cmd+W`
    /// takes them all at once; `reclaim` carries `card.close`'s own meaning
    /// through the round trip (`card.close.leave` says no).
    CloseCard {
        id: String,
        reclaim: bool,
    },
    /// Cmd+W on more than one selected card (#643): asked before anything
    /// closes, because a selection is easy to make by accident (Cmd+A on the
    /// canvas, Cmd+click on a card) and each closed shell is lost.
    CloseCards {
        ids: Vec<String>,
        reclaim: bool,
    },
    /// Closing cards with unsaved changes: the ids and `reclaim` to close
    /// with, after a save or without one.
    UnsavedClose {
        ids: Vec<String>,
        reclaim: bool,
    },
    /// Cmd+W on a folder editor's dirty active tab (#572): the card and the
    /// index of the tab to close after a save, or without one.
    UnsavedTabClose {
        id: String,
        index: usize,
    },
    NavigateBrowser(String),
    /// Naming an untitled buffer (`open_save_as`); `then_close` is the
    /// close the save sheet's Save is waiting to finish.
    SaveAs {
        id: String,
        then_close: Option<(Vec<String>, bool)>,
    },
    /// The typed path is a file already: replace it?
    SaveAsReplace {
        id: String,
        path: String,
        then_close: Option<(Vec<String>, bool)>,
    },
    /// The About window (`app.about`): yes is "Check for Updates".
    About,
    /// The custom hex colour of a window (`window.color`).
    WindowColor,
    /// Width and height typed for the selection (`card.size.custom`).
    CustomSize,
    /// `editor.goToLine`: the number typed lands in `card.line` for the body.
    GoToLine(String),
    /// `editor.findInFiles`: the text typed is the pattern to look for.
    FindInFiles {
        card_id: String,
        regex: bool,
    },
    /// `editor.replaceInFiles`: the first of two questions, the pattern.
    ReplaceFind {
        card_id: String,
        regex: bool,
    },
    /// The second: what to put there.
    ReplaceWith {
        card_id: String,
        regex: bool,
        find: String,
    },
    /// "Replace N matches in M files?", asked once the ui has counted them.
    ReplaceInFilesYes,
    /// A message with one button that needs no follow-up.
    Notice,
}

/// What a colour change asks to be saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowColorSave {
    /// A preview while the picker is open: nothing is written.
    No,
    Save,
    /// Back to the default: the host's hashed colour, or none.
    Forget,
}

/// How long the "what's new" sheet flashes when a key is typed into it.
pub const WHATS_NEW_FLASH_MS: f64 = 450.;

/// How long a short notice stays up after the last one.
pub const NOTICE_MS: f64 = 5000.;
/// A notice longer than this many characters gets `NOTICE_MS_PER_CHAR` more
/// for each one, up to `NOTICE_MAX_MS`: "infiniterm 0.5.12 (884) is ready:
/// restart to install (Cmd+Ctrl+Shift+R)" is a sentence to read, and five
/// seconds was too short for it (Ekin, 2026-10-14).
const NOTICE_FREE_CHARS: usize = 40;
const NOTICE_MS_PER_CHAR: f64 = 60.;
const NOTICE_MAX_MS: f64 = 12000.;
/// A result sent with `notify_after_read` waits this long behind the notice
/// on screen: a quick result ("up to date") must not wipe the line before "checking for
/// updates…" could be read. The newer one waits its turn.
pub const NOTICE_MIN_SHOW_MS: f64 = 1500.;

/// How long `text` stays in the status bar.
/// Where a host run's revisions start: a random EPOCH in the high 32 bits,
/// the count in the low ones. Revisions used to restart at 1 with every run
/// of the host app, so a viewer that kept an old run's revision could name a
/// revision a NEW run had also made, and the host compared its edit with a
/// different canvas (#588). With the epoch in the number, two runs never
/// share a revision: an edit on another run's revision is stale, applies
/// nothing, and the viewer resyncs. 31 bits from the clock and the pid; they
/// need to differ between runs, not to be secret.
pub fn new_run_revision() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mixed = nanos ^ (u64::from(std::process::id()) << 17) ^ (nanos >> 29);
    ((mixed & 0x7fff_ffff).max(1)) << 32
}

/// The run a revision belongs to.
pub fn revision_epoch(rev: u64) -> u64 {
    rev >> 32
}

pub fn notice_duration_ms(text: &str) -> f64 {
    let extra = text.chars().count().saturating_sub(NOTICE_FREE_CHARS) as f64 * NOTICE_MS_PER_CHAR;
    (NOTICE_MS + extra).min(NOTICE_MAX_MS)
}

/// How long a done card is looked at before it counts as seen: the
/// switcher's dwell, so a card walked past is not a card read.
pub const SEEN_MS: f64 = crate::switcher::TRAIL_DWELL_MS;

/// Every card's rect on one canvas at one moment. Cards closed since are
/// skipped on the way back; cards made since are left where they are.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutSnapshot {
    pub workspace_id: String,
    pub rects: Vec<(String, Rect)>,
}

/// One step of the canvas's undo trail (Cmd+Z / Cmd+Shift+Z): a move or
/// resize, or a close. Undoing a close reopens the card in its slot (a
/// fresh shell there, the way `card.reopen` does). One trail, in the order
/// things happened, because a close among moves is the thing worth walking
/// back.
///
/// Undo never CLOSES a card. Making a card was a step from 2026-09-21 to
/// 09-26, so Cmd+Z on a card you had opened and started working in closed
/// it, shell and all (Ekin: "pretty dangerous"); an unwanted new card is a
/// Cmd+W away. For the same reason there is no redo of a close.
#[derive(Clone, Debug, PartialEq)]
pub enum UndoStep {
    Rects(LayoutSnapshot),
    /// The card as `close_card` kept it: runtime facts stripped. Boxed
    /// because a Card is ten times a snapshot and the trail is a Vec.
    Closed(Box<Card>),
}

/// How many layout changes Cmd+Z can walk back. Every close is a step, so
/// the trail must hold a full reopen ring of closes plus ordinary moves
/// between them, or undoing a closed workspace would run out first (#605).
pub const LAYOUT_UNDO_DEPTH: usize = lifecycle::CLOSED_RING + 100;

/// How long a joined window keeps a card it made, reopened or closed against
/// the host's canvases while the host has not confirmed it (#609). The upload
/// waits 500 ms to debounce and the host answers in a frame or two; this is
/// the ceiling for a slow link, after which the host's canvas wins as before.
pub const UNCONFIRMED_MS: f64 = 5_000.;

/// What a viewer can change about where a card is and how it is grouped:
/// the part of a card `apply_snapshot` holds back while the host has not
/// echoed the viewer's change (#721).
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub rect: Rect,
    pub z: f64,
    pub workspace_id: String,
    pub group_id: Option<String>,
    pub soft_group_id: Option<String>,
}

pub struct Model {
    pub cards: Vec<Card>,
    pub groups: Vec<Group>,
    pub workspaces: Vec<Workspace>,
    pub active_workspace: Option<String>,
    pub selection: Selection,
    /// The card last focused inside each group (`UNGROUPED` for the loose
    /// set), so stepping back into a group returns to where you were.
    pub last_focused: HashMap<String, String>,
    /// The window is the key window; the ui sets it before each tick. A
    /// done card is only SEEN while the app is in front.
    pub app_active: bool,
    /// App links a browser card's page asked for (#668), waiting for their
    /// question: one prompt is open at a time, so the next waits for it.
    pub app_links: std::collections::VecDeque<String>,
    /// The focused done card and since when it has been watched, with the
    /// app in front (`clear_seen_done`). Session-only.
    pub done_watch: Option<(String, f64)>,
    /// The card states `push_tick` saw last; `None` until its first look,
    /// so what was already there at startup is not a change (#616).
    pub push_prev: Option<std::collections::BTreeMap<String, AgentState>>,
    /// Card id to the wall-clock second its pushable state began, for the
    /// relay's colour list (#649). Only pushable cards have an entry.
    pub push_since: std::collections::BTreeMap<String, f64>,
    /// Card id to the state `push_tick` is holding back and the wall-clock
    /// second it first saw it, while the hold lasts (`push_notify::hold_secs`:
    /// done #674, waiting #858).
    pub held_since: std::collections::BTreeMap<String, (AgentState, f64)>,
    /// When a drop-only relay push is due. A card leaving a coloured state
    /// waits a moment so a quick flip back does not cost a push.
    pub relay_drop_due: Option<f64>,
    /// The Mac's name on the phone; the runtime sets it at startup.
    pub host_label: String,
    /// Every card focused this session, oldest first, each once. Closing
    /// the focused card goes back along it; not saved, a restart has no
    /// "before".
    pub focus_trail: Vec<String>,
    /// In-place editors (`cover.rs`): cover card id to the terminal card it
    /// lies over, where each pair was last synced, and the `ift` request
    /// each one answers when it closes. Session-only.
    pub covers: HashMap<String, String>,
    pub cover_at: HashMap<String, Rect>,
    pub edit_waiters: HashMap<String, u64>,
    /// Set by an `ift` verb that answers later (`edit`): the ui must not
    /// reply to this request now.
    pub reply_deferred: bool,
    /// A close waiting for its Save to land (`save_then_close`): the ids,
    /// `reclaim`, and when to give up.
    pub close_after_save: Option<(Vec<String>, bool, f64)>,
    /// The same wait for one tab of a folder editor (`UnsavedTabClose`): the
    /// card, the tab's index, and when to give up.
    pub close_tab_after_save: Option<(String, usize, f64)>,
    /// Each terminal card's escape-sequence scanner and the command in
    /// flight (`program_state`), by card id. Session-only: a command
    /// running across a restart is simply not known about.
    pub programs: std::collections::HashMap<
        String,
        (crate::program_state::Scanner, crate::program_state::Track),
    >,
    /// The focus as it stands: which card, when it took the focus, and
    /// whether that visit has earned a place in the trail yet
    /// (`switcher::earns_trail`). A card crossed with Cmd+Alt+Arrow on the
    /// way to another never earns one, which is what makes the switcher's
    /// first row the card you actually work in.
    pub focus_visit: Option<FocusVisit>,
    /// The card switcher (Ctrl+Tab), while it is up.
    pub switcher: Option<Switcher>,
    /// A right-click menu the app draws itself, while it is up (Linux and
    /// Windows; the Mac's is an `NSMenu` and never sets this). `menu_nav.rs`.
    pub menu: Option<crate::menu_nav::OpenMenu>,
    /// Layout undo (Cmd+Z / Cmd+Shift+Z): every card's rect on the active
    /// canvas as it was before each move, swap, drop, split or resize.
    /// Session-only. A snapshot is taken by `remember_layout` at the top
    /// of each of those; undo applies one and pushes the present onto
    /// `redo`, which a new change empties.
    pub layout_undo: Vec<UndoStep>,
    pub layout_redo: Vec<UndoStep>,
    /// Set while an undo or redo runs, so the close or the create it
    /// performs is not recorded as a new step.
    pub undoing: bool,
    pub viewport: Viewport,
    /// The CONTENT area, not the window.
    pub view_size: Size,
    /// The workspaces that still have to open at "fit all" (#659): every one
    /// when a canvas is loaded or a viewer gets its first snapshot, and each
    /// leaves the list once it has been shown fitted, so a workspace you
    /// zoomed in on stays as you left it.
    pub fit_pending: Vec<String>,
    /// Whether the view is FRAMING one card (`canvas.zoom.fitCard`): while
    /// it holds, moving focus re-fits the view instead of nudging.
    pub framing: bool,
    /// The command was picked in the palette with Shift+Enter: its other way,
    /// for a command that has one ("Git: open the repository on GitHub" opens
    /// a browser card instead of the system browser). Cleared after every run
    /// (`register::run_with_effects`), so it never leaks into the next command.
    pub run_shifted: bool,
    /// The card `canvas.zoom.fitCard` framed, while framing holds: Cmd+1 on
    /// it again enters reading mode.
    pub framed_card: Option<String>,
    /// Reading mode (`reading_cmd.rs`), set only while the view is on one
    /// terminal card's bottom at `ui.readZoom`.
    pub reading: Option<reading_cmd::Reading>,
    /// The scale an in-flight zoom is heading for, set by the animator, so a
    /// held key ramps from the target rather than the passing scale.
    pub pending_scale: Option<f64>,
    /// The same for a keyboard pan (`canvas.pan.*`, #398): the corner the
    /// animation in flight is heading for.
    pub pending_pan: Option<crate::grid::Point>,
    pub ui_scale: f64,
    pub usage: Usage,
    pub palette: PaletteState,
    pub prompt: crate::prompt::Prompt<Pending>,
    pub shortcuts_open: bool,
    /// The "what's new" overlay (#402) is up, and until when it is flashing
    /// because a key was typed into it (`whats_new_flash_until`, ms).
    pub whats_new_open: bool,
    pub whats_new_flash_until: f64,
    /// Set when this instance runs its cards on a host (`ift connect`, #118):
    /// what the window shows, and the reason browser cards are refused.
    pub remote: Option<crate::remote_identity::RemoteIdentity>,
    pub omni: omni_cmd::OmniState,
    pub find: find_cmd::FindState,
    /// Where browser cards have been. Loaded once at startup and written
    /// back debounced; the model only records into it.
    pub history: crate::omni::history::History,
    pub notice: Option<String>,
    notice_until: f64,
    /// When the notice on screen first appeared, and the one waiting for
    /// `NOTICE_MIN_SHOW_MS` to pass before it replaces it.
    notice_since: f64,
    notice_pending: Option<String>,
    /// Saved-layout state: nothing is saved until `loaded`; nothing is ever
    /// saved while `read_only` (the file was written by a newer build).
    pub loaded: bool,
    /// No save file existed at load: the very first launch on this Mac (or
    /// in this data dir). It is what makes the first seed the welcome canvas
    /// rather than one bare terminal (`seed_first_card`, `welcome.rs`).
    pub first_run: bool,
    pub read_only: bool,
    pub dirty_layout: bool,
    /// A viewer has applied at least one host snapshot, so its viewport,
    /// zoom, focus and workspace are its own from here on.
    pub snapshot_seen: bool,
    /// A viewer's host's config folder, once the file service has said where
    /// it is (#559). The viewer's own is empty and never opened.
    pub host_config_dir: Option<String>,
    /// A viewer asked its host to open a path (#565): the cards it had then
    /// and when it asked. The first card a snapshot brings that is not in the
    /// list is the one the host made, and the viewer goes to it, as the host
    /// does in its own window. It lapses after `OPEN_WAIT`.
    pub awaiting_open: Option<(Vec<String>, std::time::Instant)>,
    /// The revision of the canvas a viewer and its host share (#423). On the
    /// host: the number of the last layout it published. On a viewer: the
    /// revision of the last snapshot it applied, which an edit it sends up
    /// names, so the host can tell an edit made on an old canvas from one made
    /// on the current one.
    pub layout_rev: u64,
    /// The ids of the cards THIS viewer closed since the host's last canvas
    /// reached it (#588). The upload carries them, and the host closes exactly
    /// those: a card missing from an uploaded layout is never read as closed.
    pub closed_by_viewer: Vec<String>,
    /// A viewer's cards the host has not confirmed yet, with the time
    /// (`now_ms`) the wait ends (#609): ones it made or reopened, which a
    /// canvas older than the upload does not list, and ones it closed, which
    /// that canvas still lists. `apply_snapshot` leaves both alone until the
    /// host's canvas agrees or the time is up.
    pub unconfirmed_new: Vec<(String, f64)>,
    pub unconfirmed_closed: Vec<(String, f64)>,
    /// Where the host's last canvas put each card (#721), and the cards whose
    /// placement the viewer changed that the host has not echoed yet, with
    /// the placement the viewer holds and when the hold ends. A canvas older
    /// than the viewer's upload carries the OLD placement; applying it moved
    /// the card back, and the next canvas moved it again.
    pub host_placed: std::collections::HashMap<String, Placement>,
    pub unconfirmed_placed: std::collections::HashMap<String, (Placement, f64)>,
    /// The last canvases the host published, by revision (#423). A viewer's
    /// edit names the revision it was made on; the host works out WHAT the
    /// viewer changed by comparing the edit with that canvas, and applies only
    /// that to its current state.
    pub published: std::collections::VecDeque<(u64, crate::saved_layout::SavedLayout)>,
    pub config: Config,
    pub keymap: Keymap,
    /// Bindings with a `when` from keybindings.json (#269); the last one whose
    /// clause holds wins over `keymap` (`conditional_for`).
    pub conditional_keys: Vec<crate::keymap::CondBinding>,
    /// Off the Mac: the two-way chord table for `keymap`, and the keymap it
    /// was built from (`sync_platform_keys`, `platform_keys.rs`).
    pub platform_keys: crate::platform_keys::PlatformKeys,
    pub platform_keys_for: Keymap,
    /// What only the ui knows about the keyboard's context, written by it each
    /// frame (the completion popup, the editor's find panel and selection).
    pub ui_context: UiContext,
    /// What the open browser page menu was opened on (`PageHit`).
    pub page_hit: Option<PageHit>,
    pub settings_error: Option<String>,
    /// The ui theme in force (#511): its bar overrides (#425) and look keys,
    /// kept while a later edit is bad. Per client: a joined viewer keeps its own.
    pub ui_theme: crate::ui_theme::UiTheme,
    /// The ui theme's name that `ui_theme` came from; empty before the first
    /// load. A preview changes it; cancelling puts the old one back.
    pub ui_theme_name: String,
    /// The last `ui.theme` setting seen, so only a CHANGE of it loads a file.
    pub ui_theme_setting: String,
    /// The folder's names, read by the ui when the picker opens.
    pub ui_theme_names: Vec<String>,
    /// The ui theme in force when its picker opened, which cancel puts back.
    pub ui_theme_before_preview: Option<String>,
    /// The look keys of `ui_theme` run through the settings reader, so a
    /// settings.json apply can lay them over its own fresh `config.ui`.
    pub look_ui: crate::config::Ui,
    pub theme_names: Vec<String>,
    /// the snippets folder's files, read by the ui when the picker opens
    /// (`Effect::RefreshSnippets`), the way `theme_names` is.
    pub snippets: Vec<crate::snippets::Snippet>,
    /// The saved workspaces' names (#715), read by the ui when their picker
    /// opens (`Effect::RefreshSavedWorkspaces`).
    pub saved_workspace_names: Vec<String>,
    /// The hosts this Mac has joined (#891), read by the ui when their
    /// picker opens (`Effect::RefreshJoinedHosts`).
    pub joined_hosts: Vec<crate::joined_hosts::JoinedHost>,
    /// The symbols Go to Symbol lists while its palette is up.
    pub symbols: Option<SymbolsState>,
    /// The files Go to File (Cmd+P) lists, read by the ui when it opens
    /// (`EditorAction::GoToFile`) and kept while its palette is up.
    pub quick_open: Option<QuickOpen>,
    /// The branches "Git: switch branch…" lists while its palette is up.
    pub branches: Option<BranchesState>,
    /// The guesses the spelling palette lists while it is up (#850).
    pub spelling: Option<SpellingState>,
    /// The matches Find in Files (Cmd+Shift+F) lists while its palette is up.
    pub grep: Option<GrepState>,
    /// What the typed find and replace of a project-wide search say, between
    /// the prompts and the ui that runs them (`EditorAction::FindInFiles`).
    pub files_job: Option<FilesJob>,
    pub theme_current: Option<String>,
    pub theme_before_preview: Option<String>,
    /// The colour the window had when its colour picker opened (`Some(None)`:
    /// none), which a dismissed picker puts back (`color_cmd.rs`).
    pub window_color_before_preview: Option<Option<crate::remote_identity::Rgb>>,
    /// The last size typed in "Custom size…", in px, for the next prompt to
    /// start from. Not saved: a restart starts from the default size again.
    pub custom_size_last: Option<Size>,
    /// The size `card.size.copy` took, in px, for `card.size.paste` (#645).
    /// Session only: never saved and never on the system clipboard.
    pub copied_size: Option<Size>,
    /// The local instance's colour, from `ui.windowColor` (`None`: the normal
    /// title bar). A remote instance wears its host's instead.
    pub local_color: Option<crate::remote_identity::Rgb>,
    /// The Dock picture last handed to the ui (`Effect::AppIcon`).
    pub app_icon: crate::app_icon::AppIcon,
    /// Where the FIRST card starts; every card after inherits from the one it
    /// was opened next to. The home directory, or `startingDir`.
    pub start_dir: String,
    pub home: String,
    pub dev_build: bool,
    /// What the updater last said, set by the ui; `ift update status` reads it.
    pub update_state: crate::update::UpdateState,
    /// How this install is updated (`update::METHOD_*`), set by the ui with
    /// the updater; `ift update status --method` adds it (#840).
    pub update_method: &'static str,
    /// Config pairs that are open: both ids and the card to return to.
    pub config_pairs: Vec<ConfigPair>,
    /// The last few cards closed, newest last, so a close can be undone.
    /// Runtime-only: a card nobody reopened before a quit is gone, the same
    /// as every other runtime fact. Cheap closing is what keeps a canvas
    /// from silting up, and it is only cheap if it is undoable.
    pub closed: Vec<Card>,
    /// Closed terminal cards whose program is still running and watched
    /// (lifecycle.rs, `Parked`). Runtime-only: a relaunch's orphan sweep
    /// ends whatever is left.
    pub parked: Vec<lifecycle::Parked>,
    /// The backend can keep a closed card's program for a reopen (the
    /// daemon); set by the ui at startup. False in tests unless set.
    pub can_park: bool,
    /// `dev.stress.zoom` in progress: the step taken so far and when the
    /// next is due. Steps run from `tick`, which is the model's only clock.
    pub stress_zoom: Option<(u32, f64)>,
    pub now_ms: f64,
    pub effects: Vec<Effect>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigPair {
    pub ids: Vec<String>,
    pub return_to: Option<String>,
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

impl Default for Model {
    fn default() -> Self {
        Model::new()
    }
}

/// The rule behind `Model::uses_platform_keys`, apart so it is tested for
/// every platform on any one.
pub fn uses_platform_keys(macos: bool, choice: crate::config::CommandModifier) -> bool {
    !macos && choice == crate::config::CommandModifier::Ctrl
}

/// The lowest card number from 1 up that `used` does not hold. Pure, for
/// `Model::take_number`, the load and a reopened card.
pub fn lowest_free_number(used: &[u32]) -> u32 {
    (1..).find(|n| !used.contains(n)).unwrap_or(1)
}

impl Model {
    /// What to call the app's modifier and the terminal's when a chord is
    /// shown to somebody: the panel, the palette's hints, the keycast. A
    /// function of `keyboard.commandModifier`, which is why it lives here
    /// rather than being a constant in `shortcuts.rs`.
    pub fn modifier_labels(&self) -> crate::shortcuts::ModifierLabels {
        crate::shortcuts::ModifierLabels::new(self.config.keyboard.command_modifier)
    }

    /// Whether chords are shown and read through the platform table: off
    /// the Mac with `keyboard.commandModifier` = `ctrl` (`platform_keys.rs`).
    pub fn uses_platform_keys(&self) -> bool {
        uses_platform_keys(
            cfg!(target_os = "macos"),
            self.config.keyboard.command_modifier,
        )
    }

    /// Rebuilds the two-way chord table when the keymap changed since it was
    /// built; what could not be mapped comes back, for a notice. The ui
    /// calls it before reading keys and before drawing chords.
    pub fn sync_platform_keys(&mut self) -> Vec<String> {
        if self.platform_keys_for == self.keymap {
            return vec![];
        }
        let chords = self
            .keymap
            .iter()
            .map(|(c, _)| c.as_str())
            .chain(self.conditional_keys.iter().map(|b| b.chord.as_str()));
        let (table, problems) = crate::platform_keys::PlatformKeys::build(chords);
        self.platform_keys = table;
        self.platform_keys_for = self.keymap.clone();
        problems
    }

    /// A Mac chord as this platform shows it: itself on the Mac and with
    /// `super`; the platform chord with `ctrl` (Ctrl+Shift+T for Cmd+T);
    /// `None` for one with no key here (palette only). Every place a chord
    /// is drawn goes through this or `shown_keymap`.
    pub fn shown_chord(&self, mac: &str) -> Option<String> {
        self.shown_chord_with(self.uses_platform_keys(), mac)
    }

    /// `shown_chord` with the platform rule given, so either side is tested
    /// on any machine.
    pub fn shown_chord_with(&self, platform_keys: bool, mac: &str) -> Option<String> {
        if platform_keys {
            self.platform_keys.platform(mac).map(String::from)
        } else {
            Some(mac.to_string())
        }
    }

    /// The keymap as this platform shows it, chords with no key here left
    /// out (`shown_chord`).
    pub fn shown_keymap(&self) -> Keymap {
        self.shown_keymap_with(self.uses_platform_keys())
    }

    pub fn shown_keymap_with(&self, platform_keys: bool) -> Keymap {
        self.keymap
            .iter()
            .filter_map(|(chord, id)| {
                Some((self.shown_chord_with(platform_keys, chord)?, id.clone()))
            })
            .collect()
    }
    pub fn new() -> Model {
        Model {
            cards: vec![],
            groups: vec![],
            workspaces: vec![],
            active_workspace: None,
            selection: Selection::default(),
            last_focused: HashMap::new(),
            app_active: true,
            app_links: std::collections::VecDeque::new(),
            done_watch: None,
            push_prev: None,
            push_since: std::collections::BTreeMap::new(),
            held_since: std::collections::BTreeMap::new(),
            relay_drop_due: None,
            host_label: "Mac".into(),
            focus_trail: Vec::new(),
            covers: HashMap::new(),
            cover_at: HashMap::new(),
            edit_waiters: HashMap::new(),
            reply_deferred: false,
            close_after_save: None,
            close_tab_after_save: None,
            programs: std::collections::HashMap::new(),
            focus_visit: None,
            switcher: None,
            menu: None,
            layout_undo: Vec::new(),
            layout_redo: Vec::new(),
            undoing: false,
            viewport: INITIAL_VIEWPORT,
            view_size: Size { w: 0., h: 0. },
            fit_pending: Vec::new(),
            framing: false,
            run_shifted: false,
            framed_card: None,
            reading: None,
            pending_scale: None,
            pending_pan: None,
            ui_scale: 1.,
            usage: Usage::default(),
            palette: PaletteState::default(),
            prompt: crate::prompt::Prompt::default(),
            shortcuts_open: false,
            whats_new_open: false,
            whats_new_flash_until: 0.,
            remote: None,
            omni: omni_cmd::OmniState::default(),
            find: find_cmd::FindState::default(),
            history: crate::omni::history::History::default(),
            notice: None,
            notice_until: 0.,
            notice_since: 0.,
            notice_pending: None,
            loaded: false,
            first_run: false,
            read_only: false,
            dirty_layout: false,
            snapshot_seen: false,
            host_config_dir: None,
            awaiting_open: None,
            layout_rev: new_run_revision(),
            closed_by_viewer: Vec::new(),
            unconfirmed_new: Vec::new(),
            unconfirmed_closed: Vec::new(),
            host_placed: std::collections::HashMap::new(),
            unconfirmed_placed: std::collections::HashMap::new(),
            published: std::collections::VecDeque::new(),
            config: default_config(),
            keymap: default_keymap(),
            conditional_keys: vec![],
            platform_keys: Default::default(),
            platform_keys_for: Vec::new(),
            ui_context: UiContext::default(),
            page_hit: None,
            settings_error: None,
            ui_theme: Default::default(),
            ui_theme_name: String::new(),
            ui_theme_setting: String::new(),
            ui_theme_names: vec![],
            ui_theme_before_preview: None,
            look_ui: default_config().ui,
            theme_names: vec![],
            snippets: vec![],
            saved_workspace_names: vec![],
            joined_hosts: vec![],
            symbols: None,
            quick_open: None,
            branches: None,
            spelling: None,
            grep: None,
            files_job: None,
            theme_current: None,
            theme_before_preview: None,
            window_color_before_preview: None,
            custom_size_last: None,
            copied_size: None,
            local_color: None,
            app_icon: crate::app_icon::AppIcon::Default,
            start_dir: "/".into(),
            home: String::new(),
            dev_build: cfg!(debug_assertions),
            update_state: crate::update::UpdateState::Off,
            update_method: crate::update::METHOD_NONE,
            config_pairs: vec![],
            closed: vec![],
            parked: vec![],
            can_park: false,
            stress_zoom: None,
            now_ms: 0.,
            effects: vec![],
        }
    }

    /// The ui calls this once per frame with the wall clock in epoch ms.
    /// Notices expire here; the staleness sweep is `sweep_stale`.
    pub fn tick(&mut self, now_ms: f64) {
        self.now_ms = now_ms;
        self.ask_next_app_link();
        self.fit_open_view();
        // A card sat in earns its place without waiting for the focus to
        // leave it: the trail is read by the switcher and by a close.
        self.promote_focus();
        self.promote_programs();
        self.clear_seen_done();
        self.end_parked();
        self.sync_covers();
        self.close_when_saved();
        self.close_tab_when_saved();
        if self.pending_notice_due(now_ms) {
            if let Some(text) = self.notice_pending.take() {
                self.show_notice(text);
            }
        }
        if self.notice.is_some() && now_ms >= self.notice_until {
            self.notice = None;
        }
        if let Some((n, due)) = self.stress_zoom {
            if now_ms >= due {
                self.stress_zoom_step(n, now_ms);
            }
        }
    }

    /// The notice's time is up: the next tick clears it, so a frame is due.
    /// A notice on screen needs no other frame; it does not move.
    pub fn notice_expired(&self, now_ms: f64) -> bool {
        (self.notice.is_some() && now_ms >= self.notice_until) || self.pending_notice_due(now_ms)
    }

    fn pending_notice_due(&self, now_ms: f64) -> bool {
        self.notice_pending.is_some() && now_ms >= self.notice_since + NOTICE_MIN_SHOW_MS
    }

    fn show_notice(&mut self, text: String) {
        if self.notice.as_deref() != Some(text.as_str()) {
            self.notice_since = self.now_ms;
        }
        self.notice_until = self.now_ms + notice_duration_ms(&text);
        self.notice = Some(text);
    }

    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    /// A line of transient text in the status bar. Anything that refuses to
    /// do something says why here: a command that silently does nothing is
    /// indistinguishable from an unbound key. The timer restarts, so holding
    /// a key leaves the notice up throughout.
    pub fn notify(&mut self, text: impl Into<String>) {
        self.notice_pending = None;
        self.show_notice(text.into());
    }

    /// Like `notify`, but a notice younger than `NOTICE_MIN_SHOW_MS` is not
    /// wiped: this one waits its turn. For a result that follows a progress
    /// line ("checking for updates…" then "up to date"), which a quick
    /// answer erased before it could be read. A refusal after a keypress
    /// must NOT wait, so `notify` stays immediate.
    pub fn notify_after_read(&mut self, text: impl Into<String>) {
        let text = text.into();
        let young = self.notice.is_some() && self.now_ms < self.notice_since + NOTICE_MIN_SHOW_MS;
        if young && self.notice.as_deref() != Some(text.as_str()) {
            self.notice_pending = Some(text);
        } else {
            self.notify(text);
        }
    }

    /// Arms a move animation for `ids`, BEFORE their rects change.
    pub fn mark_swap(&mut self, ids: &[String]) {
        let rects: Vec<(String, Rect)> = ids
            .iter()
            .filter_map(|id| self.card(id).map(|c| (id.clone(), c.rect)))
            .collect();
        self.effects.push(Effect::MarkSwap(rects));
    }

    pub fn log(&mut self, line: impl Into<String>) {
        self.effects.push(Effect::Log(line.into()));
    }

    // ----- cards -----------------------------------------------------------

    pub fn card(&self, id: &str) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id)
    }

    pub fn card_mut(&mut self, id: &str) -> Option<&mut Card> {
        self.cards.iter_mut().find(|c| c.id == id)
    }

    /// The card's state comes from the command in flight (`program_state`),
    /// not from an agent's hooks: a long `brew upgrade` in a card that once
    /// ran Claude Code, whose `agent_session` is never cleared.
    pub fn program_owns_state(&self, id: &str) -> bool {
        self.programs.get(id).is_some_and(|(_, t)| t.owns_working())
    }

    pub fn focused(&self) -> Option<&Card> {
        self.selection
            .focused_id
            .as_deref()
            .and_then(|id| self.card(id))
    }

    /// The cards on one workspace, in their stored order.
    pub fn cards_on(&self, workspace_id: Option<&str>) -> Vec<&Card> {
        match workspace_id {
            Some(ws) => self.cards.iter().filter(|c| c.workspace_id == ws).collect(),
            None => vec![],
        }
    }

    /// The cards on the active canvas you can see: a terminal under an
    /// in-place editor (`cover.rs`) is left out, so navigation, tidy and
    /// fit-all treat the pair as the one card on screen.
    /// The number the status bar shows: every card, or this workspace's
    /// with `ui.workspaceIsolation` (#101).
    pub fn card_count(&self) -> usize {
        if self.config.ui.workspace_isolation {
            self.here().len()
        } else {
            self.cards.len()
        }
    }

    /// A browser card in a remote instance: its page would load on THIS Mac,
    /// not through the host, which is not what the window says it is. Off
    /// until browsing through the server is built. True when it was refused.
    pub(super) fn browser_refused(&mut self) -> bool {
        if self.remote.is_none() {
            return false;
        }
        self.notify("browser cards are off in a remote instance");
        true
    }

    pub fn here(&self) -> Vec<&Card> {
        self.cards_on(self.active_workspace.as_deref())
            .into_iter()
            .filter(|c| self.covered_by(&c.id).is_none())
            .collect()
    }

    pub fn placed(&self, cards: &[&Card]) -> Vec<crate::cards::PlacedCard> {
        cards
            .iter()
            .map(|c| crate::cards::PlacedCard {
                id: c.id.clone(),
                rect: c.rect,
                group_id: c.group_id.clone(),
            })
            .collect()
    }

    /// The fixed default card, in world units at scale 1: a new card is the
    /// same size whether you were zoomed out or not.
    pub fn default_size(&self) -> Size {
        default_size(
            Size {
                w: self.config.cards.width,
                h: self.config.cards.height,
            },
            self.view_size,
            crate::cards::parse_shape(&self.config.cards.shape).unwrap_or(Some(16. / 9.)),
        )
    }

    /// Where a new card goes. With a card focused on this workspace, in that
    /// card's cluster (`layout::cluster_slot`, Ekin 2026-12-07: the cluster
    /// you pressed Cmd+T in, not the first hole of the whole canvas);
    /// otherwise the first free slot of the workspace's lattice
    /// (`layout::fill_slot`), holes first. `origin` moves the grid's anchor
    /// (a card joining a group starts from its siblings). Only cards on the
    /// SAME canvas are in the way.
    fn next_slot(&self, origin: Option<Point>, avoid: &[Rect], workspace_id: &str) -> Rect {
        let size = self.default_size();
        let anchor = Point {
            x: HALF_CELL,
            y: HALF_CELL,
        };
        let mut taken: Vec<Rect> = self
            .cards
            .iter()
            .filter(|c| c.workspace_id == workspace_id)
            .map(|c| c.rect)
            .collect();
        taken.extend_from_slice(avoid);
        if let Some(origin) = origin {
            // A card joining a group starts from its siblings.
            return block_slot(&taken, size, origin, self.gap());
        }
        let here: Vec<Rect> = self
            .cards
            .iter()
            .filter(|c| c.workspace_id == workspace_id)
            .map(|c| c.rect)
            .collect();
        let focused = self.selection.focused_id.as_deref().and_then(|id| {
            self.cards
                .iter()
                .filter(|c| c.workspace_id == workspace_id)
                .position(|c| c.id == id)
        });
        match focused {
            Some(i) => {
                let cluster: Vec<Rect> = crate::layout::cluster_of(&here, i, self.gap())
                    .into_iter()
                    .map(|j| here[j])
                    .collect();
                crate::layout::cluster_slot(&cluster, &taken, size, self.gap())
            }
            None => crate::layout::fill_slot(&taken, size, anchor, self.gap()),
        }
    }

    pub fn add_card(&mut self, cwd: &str, opts: NewCard) -> String {
        let workspace_id = opts.workspace_id.unwrap_or_default();
        // Start the slot scan at the group's existing cards, so a new member
        // lands beside its siblings.
        let siblings: Vec<Rect> = match &opts.group_id {
            Some(g) => self
                .cards
                .iter()
                .filter(|c| c.group_id.as_ref() == Some(g))
                .map(|c| c.rect)
                .collect(),
            None => vec![],
        };
        let origin = bounding_rect(&siblings).map(|b| Point { x: b.x, y: b.y });
        let rect = opts
            .rect
            .unwrap_or_else(|| self.next_slot(origin, &opts.avoid, &workspace_id));
        let card = Card {
            id: opts.id.unwrap_or_else(new_id),
            kind: opts.kind,
            path: opts.path,
            root: opts.root,
            explorer: opts.explorer,
            sidebar: opts.sidebar,
            sidebar_top: opts.sidebar_top,
            url: opts.url,
            zoom: opts.zoom,
            tabs: vec![],
            active_tab: 0,
            closed_tabs: vec![],
            tab_moves: vec![],
            locked: false,
            command: opts.command,
            transcript_path: None,
            agent_session: None,
            agent_kind: None,
            offer_resume: false,
            live_session: None,
            number: self.take_number(),
            session: None,
            kitty_keys: false,
            osc_title: None,
            page_title: None,
            dirty: false,
            line: opts.line,
            language: None,
            read_only: false,
            masked: false,
            displaced: false,
            protected: false,
            rect,
            z: self.cards.len() as f64,
            title: String::new(),
            cwd: cwd.into(),
            pane_id: None,
            last_output_at: 0.,
            agent: AgentState::None,
            last_event_at: 0.,
            notified_at: 0.,
            error: None,
            remote: None,
            proc: None,
            workspace_id,
            group_id: opts.group_id,
            soft_group_id: opts.soft_group_id,
            split_from: opts.split_from,
        };
        let id = card.id.clone();
        self.cards.push(card);
        self.dirty_layout = true;
        self.note_unconfirmed_new(&id);
        id
    }

    /// A viewer's new card waits for the host to have it (#609). The host's
    /// own cards, added by `apply_snapshot`, are dropped from the list there.
    pub fn note_unconfirmed_new(&mut self, id: &str) {
        if self.read_only && self.snapshot_seen {
            self.unconfirmed_new
                .push((id.to_string(), self.now_ms + UNCONFIRMED_MS));
        }
    }

    /// The number a new card gets: the lowest one no card has. It counted
    /// up forever until 2026-09-24, so a week of cards on Ekin's canvas
    /// would have read #2332; a closed card's number goes back into use.
    /// The price, taken knowingly: `#7` from last week may be another card
    /// now.
    pub fn take_number(&self) -> u32 {
        let used: Vec<u32> = self.cards.iter().map(|c| c.number).collect();
        lowest_free_number(&used)
    }

    /// The one door for a mask. The ui reconciles its decoy panes from
    /// the flag each frame (`decoys.rs`), the way terminal bodies follow
    /// the cards, so there is no effect to keep in step with it.
    pub fn set_mask(&mut self, id: &str, on: bool) {
        if let Some(card) = self.card_mut(id) {
            card.masked = on;
        }
    }

    pub fn remove_card(&mut self, id: &str) {
        self.cards.retain(|c| c.id != id);
        self.focus_trail.retain(|t| t != id);
        if self.focus_visit.as_ref().is_some_and(|v| v.id == id) {
            self.focus_visit = None;
        }
        if let Some(s) = &mut self.switcher {
            s.list.retain(|t| t != id);
            s.index = s.index.min(s.list.len().saturating_sub(1));
        }
        self.dirty_layout = true;
    }

    // ----- selection -------------------------------------------------------

    /// How far back a close can walk. The trail is pruned as cards close,
    /// so this bounds memory, not the reach.
    const FOCUS_TRAIL: usize = 64;

    /// The one door for a plain focus change. A plain move of focus empties
    /// the extras (the text-field rule: Shift+Arrow grows a selection, a
    /// plain arrow collapses it); a focused card dismisses any phantom and
    /// slot picking; the card is remembered as its group's last focus.
    pub fn set_focus(&mut self, id: Option<&str>) {
        self.selection.extra.clear();
        self.land_focus(id, true);
    }

    /// Focus moved by WALKING the canvas (Cmd+Alt+Arrow): the card is
    /// focused like any other, but the visit only reaches the switcher's
    /// list if it is stayed in (`switcher::earns_trail`). Ekin crosses
    /// three cards on the way to a fourth; a plain most-recent list filled
    /// with those and the one press that should return him to the card he
    /// was working in landed on a card he passed.
    pub fn focus_traversing(&mut self, id: Option<&str>) {
        self.selection.extra.clear();
        self.land_focus(id, false);
    }

    /// Focus moved by EXTENDING: the extras are kept as the caller set them.
    pub fn focus_extended(&mut self, id: &str, extra: Vec<String>) {
        self.selection.extra = extra;
        self.land_focus(Some(id), true);
    }

    /// A key reached the focused card's body: the visit is earned, whatever
    /// brought the focus there. The ui calls this from `key_down`.
    pub fn note_input(&mut self) {
        if let Some(v) = &mut self.focus_visit {
            v.typed = true;
        }
        self.promote_focus();
        // Typing while reading: the view goes back to the bottom, where the
        // prompt is.
        self.read_to_bottom();
        // Typing into a done card is reading it.
        if let Some(id) = self
            .focused()
            .filter(|c| c.agent == AgentState::Done)
            .map(|c| c.id.clone())
        {
            self.mark_seen(&id);
        }
    }

    /// Done means "finished and you have not looked": once the focused done
    /// card has been watched `SEEN_MS` with the app in front, it goes grey.
    /// Before 2026-09-27 a done card stayed green until its next turn, and
    /// seven green cards on one canvas said nothing (Ekin). The dwell is
    /// the switcher's (`TRAIL_DWELL_MS`), so walking past a card with
    /// Cmd+Alt+Arrow does not count as reading it.
    fn clear_seen_done(&mut self) {
        let watched = self
            .focused()
            .filter(|c| self.app_active && c.agent == AgentState::Done)
            .map(|c| c.id.clone());
        let Some(id) = watched else {
            self.done_watch = None;
            return;
        };
        match &self.done_watch {
            Some((w, since)) if *w == id => {
                if self.now_ms - since >= SEEN_MS {
                    self.mark_seen(&id);
                }
            }
            _ => self.done_watch = Some((id, self.now_ms)),
        }
    }

    fn mark_seen(&mut self, id: &str) {
        self.done_watch = None;
        if let Some(c) = self.card_mut(id) {
            c.agent = AgentState::None;
        }
        self.effects.push(Effect::AgentLog(format!(
            "{}  seen -> none",
            &id[..8.min(id.len())]
        )));
    }

    /// A seen done card is due to go grey: the ui asks for a frame then,
    /// since nothing else may be drawing.
    pub fn done_seen_due(&self, now_ms: f64) -> bool {
        self.done_watch
            .as_ref()
            .is_some_and(|(_, since)| now_ms - since >= SEEN_MS)
    }

    /// Put the current visit in the trail if it has earned its place. Run
    /// when the focus leaves, when a key arrives, and on every tick, so a
    /// card sat in is in the trail before you leave it: closing a card
    /// walks the same trail.
    fn promote_focus(&mut self) {
        let now = self.now_ms;
        let Some(v) = &self.focus_visit else { return };
        if v.earned {
            return;
        }
        if !crate::switcher::earns_trail(false, v.typed, now - v.since) {
            return;
        }
        let id = v.id.clone();
        self.remember_focus(&id);
        if let Some(v) = &mut self.focus_visit {
            v.earned = true;
        }
    }

    /// The trail, most recent last, each card once.
    fn remember_focus(&mut self, id: &str) {
        self.focus_trail.retain(|t| t != id);
        self.focus_trail.push(id.to_string());
        if self.focus_trail.len() > Self::FOCUS_TRAIL {
            self.focus_trail.remove(0);
        }
    }

    fn land_focus(&mut self, id: Option<&str>, deliberate: bool) {
        // The visit that is ending: it keeps its place only if it earned
        // one. Then the new visit starts, earned at once when it was
        // chosen rather than walked into.
        self.promote_focus();
        self.focus_visit = id.map(|id| FocusVisit {
            id: id.to_string(),
            since: self.now_ms,
            earned: false,
            typed: false,
        });
        if deliberate {
            if let Some(id) = id {
                self.remember_focus(id);
            }
            if let Some(v) = &mut self.focus_visit {
                v.earned = true;
            }
        }
        // A find bar belongs to the card it was opened on, the way a
        // browser's belongs to its tab: looking at something else closes it
        // and clears the highlights behind it.
        if self.find.open && self.find.card_id.as_deref() != id {
            self.close_find();
        }
        self.selection.focused_id = id.map(String::from);
        if let Some(id) = id {
            self.selection.phantom = None;
            self.selection.phantom_extra.clear();
            self.selection.slot_picks.clear();
            if let Some(card) = self.card(id) {
                let key = card
                    .group_id
                    .clone()
                    .unwrap_or_else(|| UNGROUPED.to_string());
                self.last_focused.insert(key, id.to_string());
            }
        }
        self.dirty_layout = true;
    }

    /// The selection: the focused card and everything extending added.
    pub fn selected(&self) -> Vec<&Card> {
        let here = self.here();
        let placed = self.placed(&here);
        crate::multi_select::selected_cards(
            &placed,
            self.selection.focused_id.as_deref(),
            &self.selection.extra,
        )
        .into_iter()
        .filter_map(|p| self.card(&p.id))
        .collect()
    }

    /// The OTHER selected terminals, which get what is typed or pasted into
    /// the focused one (Ekin, 2026-12-10: "send the same input to all
    /// selected cards"). Empty unless the focused card is a terminal itself:
    /// text typed into an editor must not run in the shells beside it. A
    /// masked card takes no keys, and a displaced or failed one has no
    /// program at the other end.
    pub fn typing_along(&self) -> Vec<String> {
        let takes = |c: &Card| {
            c.kind == CardKind::Terminal && !c.masked && !c.displaced && c.error.is_none()
        };
        if !self.focused().is_some_and(takes) {
            return vec![];
        }
        self.selected()
            .into_iter()
            .skip(1)
            .filter(|c| takes(c))
            .map(|c| c.id.clone())
            .collect()
    }

    /// Whether `id` is one of several selected cards: a right-click on it keeps
    /// the selection and the menu acts on all of it (#346), as in Finder.
    pub fn in_multi_selection(&self, id: &str) -> bool {
        let selected = self.selected_ids();
        selected.len() > 1 && selected.iter().any(|s| s == id)
    }

    pub fn selected_ids(&self) -> Vec<String> {
        self.selected().into_iter().map(|c| c.id.clone()).collect()
    }

    // ----- groups ----------------------------------------------------------

    pub fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    pub fn add_group(&mut self, name: &str) -> String {
        let id = new_id();
        self.groups.push(Group {
            id: id.clone(),
            name: name.into(),
        });
        self.dirty_layout = true;
        id
    }

    /// A group's frame, derived from its members on `workspace_id`.
    /// The space between cards (`cards.gap`).
    pub fn gap(&self) -> f64 {
        self.config.cards.gap
    }

    /// A group's frame sits half a gap outside its cards, so two frames fit
    /// in one gap and groups line up on the grid like cards.
    pub fn group_pad(&self) -> f64 {
        self.gap() / 2.
    }

    pub fn group_frame(&self, group_id: &str, workspace_id: &str) -> Option<Rect> {
        let rects: Vec<Rect> = self
            .cards
            .iter()
            .filter(|c| c.group_id.as_deref() == Some(group_id) && c.workspace_id == workspace_id)
            .map(|c| c.rect)
            .collect();
        group_bounds(&rects, self.group_pad())
    }

    /// Every group's frame except one, on one canvas: what placement treats
    /// as occupied so a growing group does not walk through its neighbours.
    pub fn other_frames(&self, except: Option<&str>, workspace_id: &str) -> Vec<Rect> {
        self.groups
            .iter()
            .filter(|g| Some(g.id.as_str()) != except)
            .filter_map(|g| self.group_frame(&g.id, workspace_id))
            .collect()
    }

    /// Deletes a group and releases its cards where they stand: positions
    /// are permanent, and a group labels cards rather than owning them.
    pub fn remove_group(&mut self, id: &str) {
        for card in &mut self.cards {
            if card.group_id.as_deref() == Some(id) {
                card.group_id = None;
            }
        }
        self.groups.retain(|g| g.id != id);
        self.dirty_layout = true;
    }

    /// Drops groups nobody belongs to: no frame to draw, no way to select.
    /// Called after the operations that can empty a group.
    pub fn prune_empty_groups(&mut self) {
        let live: Vec<String> = self
            .cards
            .iter()
            .filter_map(|c| c.group_id.clone())
            .collect();
        self.groups.retain(|g| live.contains(&g.id));
    }

    // ----- workspaces ------------------------------------------------------

    pub fn active_ws(&self) -> Option<&Workspace> {
        self.workspaces
            .iter()
            .find(|w| Some(&w.id) == self.active_workspace.as_ref())
    }

    pub fn add_workspace(&mut self, name: Option<&str>) -> String {
        let existing: Vec<String> = self.workspaces.iter().map(|w| w.name.clone()).collect();
        let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => n.to_string(),
            None => next_name(&existing, "workspace"),
        };
        let id = new_id();
        self.workspaces.push(Workspace {
            id: id.clone(),
            name,
            viewport: INITIAL_VIEWPORT,
            focused: None,
        });
        self.dirty_layout = true;
        id
    }

    /// Shows a workspace, saving where you were looking in the one you leave.
    /// The viewport is one thing every workspace takes a turn owning. Focus
    /// belongs to a workspace too: a focused card on a canvas you cannot see
    /// is a keystroke going somewhere invisible.
    pub fn show_workspace(&mut self, id: &str) {
        if self.active_workspace.as_deref() == Some(id) {
            return;
        }
        let vp = self.viewport;
        // What the workspace being left remembers: where the view was, and
        // which card had the focus, if it was one of its own.
        let leaving_focus = self
            .focused()
            .filter(|c| Some(c.workspace_id.as_str()) == self.active_workspace.as_deref())
            .map(|c| c.id.clone());
        if let Some(leaving) = self
            .active_workspace
            .clone()
            .and_then(|a| self.workspaces.iter_mut().find(|w| w.id == a))
        {
            leaving.viewport = vp;
            leaving.focused = leaving_focus;
        }
        // A workspace that has not been shown since the app opened shows ALL
        // its cards (#659), instead of the view it was saved with.
        let fitted = self.open_fit_for(id);
        let Some(entering) = self.workspaces.iter().find(|w| w.id == id) else {
            return;
        };
        self.viewport = fitted.unwrap_or(entering.viewport);
        let remembered = entering.focused.clone();
        self.active_workspace = Some(id.to_string());
        self.stop_framing();
        self.effects.push(Effect::CancelAnimation);
        let here = self.focused().is_some_and(|c| c.workspace_id == id);
        if !here {
            // The card that was focused here last time, if it still is
            // here; else the first one, as before.
            let back = remembered
                .filter(|f| {
                    self.cards
                        .iter()
                        .any(|c| &c.id == f && c.workspace_id == id)
                })
                .or_else(|| self.first_card_in(id));
            self.set_focus(back.as_deref());
        }
        self.selection.maximized = false;
        self.dirty_layout = true;
    }

    /// The card of workspace `id` that reads first (the top row, left to
    /// right), or `None` for an empty workspace (#659).
    pub fn first_card_in(&self, id: &str) -> Option<String> {
        let cards: Vec<(String, Rect)> = self
            .cards
            .iter()
            .filter(|c| c.workspace_id == id)
            .map(|c| (c.id.clone(), c.rect))
            .collect();
        crate::window_fit::first_in_reading_order(&cards)
    }

    /// Every workspace is to open at "fit all" once (#659): called when a
    /// canvas is loaded and when a viewer gets its first snapshot.
    pub fn mark_open_fit(&mut self) {
        self.fit_pending = self.workspaces.iter().map(|w| w.id.clone()).collect();
    }

    /// The view that shows every card of workspace `id`, when it is still
    /// waiting to open fitted and the window has a size. Takes it off the
    /// waiting list; a workspace with no cards has nothing to fit and is
    /// taken off too.
    fn open_fit_for(&mut self, id: &str) -> Option<Viewport> {
        if !self.fit_pending.iter().any(|w| w == id) {
            return None;
        }
        if self.view_size.w <= 0. || self.view_size.h <= 0. {
            return None;
        }
        self.fit_pending.retain(|w| w != id);
        let rects: Vec<Rect> = self
            .cards
            .iter()
            .filter(|c| c.workspace_id == id)
            .map(|c| c.rect)
            .collect();
        crate::viewport::bounding_rect(&rects).map(|bounds| self.fit_viewport(bounds))
    }

    /// The workspace on screen opens fitted as soon as the window has a size
    /// (#659), with its first card focused when no card of it has the focus.
    fn fit_open_view(&mut self) {
        let Some(active) = self.active_workspace.clone() else {
            return;
        };
        let Some(fitted) = self.open_fit_for(&active) else {
            return;
        };
        self.viewport = fitted;
        self.selection.maximized = false;
        let focus_here = self.focused().is_some_and(|c| c.workspace_id == active);
        if !focus_here {
            let first = self.first_card_in(&active);
            self.set_focus(first.as_deref());
        }
    }

    /// Ensures there is somewhere to put cards, and that every card is
    /// somewhere. A file from before workspaces has cards with no workspace;
    /// a hand-edited one can point a card at a workspace that is gone.
    pub fn ensure_workspace(&mut self) {
        if self.workspaces.is_empty() {
            self.add_workspace(Some("workspace 1"));
        }
        let ids: Vec<String> = self.workspaces.iter().map(|w| w.id.clone()).collect();
        if !self
            .active_workspace
            .as_ref()
            .is_some_and(|a| ids.contains(a))
        {
            self.active_workspace = Some(ids[0].clone());
            self.viewport = self.workspaces[0].viewport;
        }
        for card in &mut self.cards {
            if card.workspace_id.is_empty() || !ids.contains(&card.workspace_id) {
                card.workspace_id = ids[0].clone();
            }
        }
    }

    /// Removes a workspace, returning the cards to close: killing a shell is
    /// the caller's job, and a card on no workspace is invisible and running.
    pub fn remove_workspace(&mut self, id: &str) -> Vec<String> {
        let doomed: Vec<String> = self
            .cards
            .iter()
            .filter(|c| c.workspace_id == id)
            .map(|c| c.id.clone())
            .collect();
        self.workspaces.retain(|w| w.id != id);
        self.dirty_layout = true;
        doomed
    }

    /// The live viewport IS the active workspace's; written back before a save.
    pub fn sync_workspace_viewport(&mut self) {
        let vp = self.viewport;
        if let Some(ws) = self
            .active_workspace
            .clone()
            .and_then(|a| self.workspaces.iter_mut().find(|w| w.id == a))
        {
            ws.viewport = vp;
        }
    }
}

/// Options for `Model::add_card`; `Default` is a terminal wherever the scan
/// puts it.
#[derive(Clone, Debug, Default)]
pub struct NewCard {
    pub rect: Option<Rect>,
    pub group_id: Option<String>,
    pub workspace_id: Option<String>,
    /// A restored card's saved id, set at creation: the id is what agent
    /// hooks address through INFINITERM_CARD_ID.
    pub id: Option<String>,
    /// Occupied space beyond the cards: the frames of the OTHER groups.
    pub avoid: Vec<Rect>,
    pub soft_group_id: Option<String>,
    pub split_from: Option<String>,
    pub kind: CardKind,
    pub path: Option<String>,
    pub root: Option<String>,
    pub explorer: bool,
    pub sidebar: Option<f64>,
    pub sidebar_top: bool,
    pub url: Option<String>,
    pub zoom: Option<f64>,
    pub command: Option<String>,
    pub line: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_card_starts_with_no_tabs_and_unlocked() {
        let mut m = Model::new();
        m.home = "/h".into();
        m.start_dir = "/h".into();
        let id = m.add_card("/h", NewCard::default());
        let card = m.card(&id).unwrap();
        assert!(card.tabs.is_empty());
        assert_eq!(card.active_tab, 0);
        assert!(card.closed_tabs.is_empty());
        assert!(!card.locked);
    }

    #[test]
    fn a_terminal_awaits_its_shell_until_it_has_a_pane_or_an_error() {
        let mut m = Model::new();
        m.home = "/h".into();
        m.start_dir = "/h".into();
        let id = m.add_card("/h", NewCard::default());
        assert_eq!(m.card(&id).unwrap().kind, CardKind::Terminal);
        assert!(m.card(&id).unwrap().awaits_shell());
        m.card_mut(&id).unwrap().pane_id = Some(1);
        assert!(!m.card(&id).unwrap().awaits_shell());
        let c = m.card_mut(&id).unwrap();
        c.pane_id = None;
        c.error = Some("no shell".into());
        assert!(!c.awaits_shell());
        c.error = None;
        c.displaced = true;
        assert!(!c.awaits_shell());
        c.displaced = false;
        c.kind = CardKind::Editor;
        assert!(!c.awaits_shell());
    }
}
