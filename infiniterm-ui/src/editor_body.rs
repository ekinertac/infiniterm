//! The editor inside a card: one buffer bound to one file, drawn as lines
//! of shaped text with a gutter, a find panel and a file tree. Port of
//! `EditorCard.svelte` and `Explorer.svelte`; the logic is
//! `infiniterm-editor` (buffer, search, tree, highlighting) and this file
//! is the drawing and the key routing.
//!
//! Treated like a terminal card in every way that shows: the same font at
//! the same metrics (`Metrics`, measured once for both), the terminal
//! theme's colours for text and syntax (`editor_theme.rs`), a block
//! cursor in the cursor colour. What it does not have: LSP, completion,
//! lint, by decision.
//!
//! Files: loaded here, saved atomically, polled every two seconds so a
//! clean buffer takes the disk's version and a dirty one is told once and
//! keeps its text. A draft goes out half a second after a change and is
//! deleted when the buffer matches the file again; `closeCard` deletes
//! the rest. The card's `dirty`, `language` and `read_only` are copied
//! from here by `editors.rs` each frame, which is how the badges know.
//!
//! A picture (`Language::is_image`) is the same card with the text pane
//! showing the image instead: gpui decodes it through its asset cache
//! (`ImageAssetLoader`), it is fitted to the pane and never enlarged past
//! its own pixels at the canvas zoom, and the buffer stays empty and
//! read-only so nothing can save text over it. The tree, Cmd+K and the
//! disk poll work as for a file, so a screenshot taken again shows again.
use crate::body::{BodyAction, CardBody};
use crate::field::{Edit, Field};
use crate::host_dirs::HostDirs;
use crate::terminal_body::Metrics;
use gpui::{
    fill, outline, point, px, size, App, Bounds, ClipboardItem, Corners, Font, FontStyle, Hsla,
    ImageAssetLoader, Keystroke, Pixels, Resource, SharedString, TextRun, Window,
};
use infiniterm_core::complete::{provider_for, Offer, Provider};
use infiniterm_core::editor_theme::{EditorColors, SyntaxRule};
use infiniterm_core::file_source::{FileError, FileSource, LocalSource, Watch};
use infiniterm_core::files::{
    dir_list, draft_delete, draft_read, draft_write, file_mtime, file_read, file_write,
};
use infiniterm_core::git::git_show_head;
use infiniterm_core::grid::{Point, Size};
use infiniterm_core::model::FindToggle;
use infiniterm_core::viewport::ease_out_cubic;
use infiniterm_core::words::{complete_words, unique_words, Other};
use infiniterm_editor::buffer::{Buffer, CommentStyle};
use infiniterm_editor::decor;
use infiniterm_editor::diff::{gutter_marks, hunk_at, hunks, revert_hunk, GutterMark, Hunk};
use infiniterm_editor::explorer::{Entry, Tree, TreeAction};
use infiniterm_editor::highlight::{Highlighting, Span};
use infiniterm_editor::jumps::Jumps;
use infiniterm_editor::language::Language;
use infiniterm_editor::search::Search;
use infiniterm_editor::spell::Spell;
use infiniterm_editor::wrap::wrap_line;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

// The read-only diff mode (a diff card's body); a child so it can reach this
// body's private state.
mod diff;

/// One row on screen: a line, or a piece of a wrapped one, as a char range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct VRow {
    line: usize,
    a: usize,
    b: usize,
}

/// The terminal host's inset, so the first column lines up across cards.
const PAD_X: f64 = 8.;
const PAD_Y: f64 = 6.;
/// The status bar under the text, in lines: a line of text and some air,
/// the height VS Code and Zed give theirs.
const STATUS_HEIGHT_LINES: f64 = 1.4;
/// Spaces between the status bar's fields on the right.
const STATUS_FIELD_GAP: &str = "   ";
/// A blink is slower than the terminal's: CodeMirror's 1200 ms period.
const BLINK_MS: f64 = 600.;
const DISK_POLL_MS: f64 = 2000.;
/// Spell check waits for a pause in typing this long, so a word is not
/// underlined while it is still being typed.
const SPELL_PAUSE_MS: f64 = 400.;
/// One idle step's share of a spell pass: the checker takes tens of
/// microseconds a line, so 32 lines stay well inside a 16 ms frame, and a
/// large file's known lines are walked 4000 at a time.
const SPELL_BUDGET: infiniterm_editor::spell::Budget = infiniterm_editor::spell::Budget {
    asks: 32,
    walk: 4000,
};
/// How much of the text the language guess reads: enough to tell any
/// language, little enough to redo after every pause in typing.
const SPELL_LANGUAGE_SAMPLE: usize = 20_000;
/// The wavy line under a misspelled word, in world px before the zoom.
const SPELL_UNDERLINE_PX: f64 = 1.;

/// How often a host file's HEAD is asked for again: a commit is rare and each
/// ask is a `git show` over the link, so far slower than the disk poll.
/// shortcut: a commit on the host shows in the gutter within this long; a
/// watch on the repository's HEAD would make it instant.
const HOST_GIT_POLL_MS: f64 = 10_000.;
/// A click this many lines from the caret is a leap worth a Ctrl+- back;
/// a click within the screenful is just placing the caret.
const JUMP_CLICK_LINES: usize = 20;
const DRAFT_MS: f64 = 500.;

/// Digits reserved in the gutter before it grows past three: line numbers
/// up to 999 fit without a mid-file resize.
/// Half the width of the tree divider's grab zone, in world px each side of the line.
const DIVIDER_GRAB: f64 = 4.;
/// The divider's width in screen px while it is hovered or held.
const DIVIDER_ACTIVE_PX: f32 = 3.;
const MIN_GUTTER_DIGITS: usize = 3;
/// Breathing room between the gutter's line numbers and the text that
/// follows; also the margin a line number is right-aligned by.
const GUTTER_EXTRA_PAD_PX: f64 = 16.;
/// The offset from the gutter's right edge to its separator line: the same
/// margin as the padding reserved beyond the line numbers.
const GUTTER_SEPARATOR_OFFSET_PX: f64 = 8.;
/// The git gutter's mark: a thin bar in the pad between the line numbers
/// and the separator, which has room to spare (`GUTTER_EXTRA_PAD_PX` is
/// wider than this plus `GUTTER_SEPARATOR_OFFSET_PX`), so it costs no
/// extra gutter width.
const GUTTER_MARK_W_PX: f64 = 3.;
const GUTTER_MARK_INSET_PX: f64 = 2.;
/// Shared with the tree's git status (`tree_git.rs`), one colour each.
const GUTTER_MARK_ADDED: &str = crate::tree_git::MARK_ADDED;
const GUTTER_MARK_MODIFIED: &str = crate::tree_git::MARK_MODIFIED;
const GUTTER_MARK_DELETED: &str = crate::tree_git::MARK_DELETED;
/// The deleted-lines marker's height: a notch, not a full row.
const GUTTER_MARK_DELETED_H_PX: f64 = 3.;
/// The completion popup shows this many rows and scrolls past them.
const COMPLETION_ROWS: usize = 8;
/// The completion popup is not offered in a text longer than this: the
/// provider is given the whole text on every key.
const COMPLETION_MAX_CHARS: usize = 512 * 1024;
/// Its width in cells: wide enough for a long key and its default, never
/// wider than this.
const COMPLETION_MAX_COLS: usize = 72;
const COMPLETION_MIN_COLS: usize = 56;
/// The selected row's wash, as an alpha of the selection colour.
const COMPLETION_SELECTED_ALPHA: f32 = 0.45;
/// The folded-block chip after a header: this many cells wide, at this
/// alpha of the text colour.
const FOLD_CHIP_CELLS: f32 = 3.;
const FOLD_CHIP_ALPHA: f32 = 0.25;
/// The find-and-replace panel's height in line-heights: two field rows.
const SEARCH_PANEL_ROWS_REPLACE: f64 = 2.6;
/// The find-only panel's height in line-heights: one field row.
const SEARCH_PANEL_ROWS_FIND: f64 = 1.6;
/// Two spaces per tree depth level, CodeMirror's indent.
const TREE_INDENT: &str = "  ";
/// A tree icon's side in font sizes (`editor.explorer.icons`): about the
/// height of a capital, and narrower than the arrow's two cells it replaces,
/// so a gap is left before the name.
const TREE_ICON_RATIO: f32 = 1.;
/// Space between the git status letter's cell (`editor.explorer.git`) and
/// the indent, so a letter never touches an arrow or an icon.
const TREE_GIT_GAP_PX: f64 = 4.;
/// The search field's label text is smaller than the buffer's, like a
/// caption next to the value it labels.
const SEARCH_LABEL_FONT_SCALE: f64 = 0.85;
/// A search-panel row is taller than a line, so its field has click padding.
const SEARCH_ROW_HEIGHT_SCALE: f64 = 1.3;
/// Columns reserved for the "find"/"replace" label plus its gap before the
/// field box starts.
const SEARCH_LABEL_COLS: f64 = 9.;
/// The panel's right-hand column: the match count (label-font columns), and
/// before it the toggle buttons, each its label's width plus this padding.
const SEARCH_COUNT_COLS: f64 = 11.;
const SEARCH_TOGGLE_PAD_COLS: f64 = 2.;
/// The toggles, left to right, with what each button says.
const FIND_TOGGLES: [(FindToggle, &str); 4] = [
    (FindToggle::Regex, ".*"),
    (FindToggle::MatchCase, "Aa"),
    (FindToggle::WholeWord, "W"),
    (FindToggle::InSelection, "Sel"),
];
/// An engaged toggle's ground is the selection colour at this alpha.
const FIND_TOGGLE_ON_ALPHA: f32 = 0.6;
/// The panel's inset from its own top edge.
const SEARCH_PANEL_TOP_PAD_PX: f64 = 3.;
/// A field box sits this far inside its row, top and bottom.
const FIELD_ROW_INSET_PX: f64 = 2.;
/// A field box is shorter than its row by both insets combined.
const FIELD_ROW_INSET_TOTAL_PX: f64 = 4.;
/// Gap between a field's border and the text or caret inside it.
const FIELD_TEXT_PAD_PX: f64 = 4.;
/// The selected-match highlight sits this far inside the field box.
const SELECTION_BG_INSET_PX: f64 = 1.;
/// The selected-match highlight is shorter than the field box by both
/// insets combined.
const SELECTION_BG_INSET_TOTAL_PX: f64 = 2.;
/// The caret in a search field sits this far below the field's top.
const CARET_TOP_INSET_PX: f64 = 3.;
/// The caret is narrower than a cell: a hairline-and-a-half reads as a
/// caret rather than a block.
const CARET_WIDTH_PX: f64 = 1.5;
/// The caret is shorter than the field box by its top and bottom insets.
const CARET_HEIGHT_INSET_PX: f64 = 6.;
/// The block cursor is 0.6 em wide, CodeMirror's ratio.
const CURSOR_BLOCK_WIDTH_RATIO: f64 = 0.6;
/// The blinking cursor's alpha when it is on.
const CURSOR_ALPHA: f32 = 0.85;
/// The active-line wash is barely-there: a hint, not a highlight.
const ACTIVE_LINE_ALPHA: f32 = 0.10;
/// A horizontal wheel gesture below this magnitude is noise from a
/// vertical scroll, not an intentional side-scroll.
const WHEEL_HORIZONTAL_THRESHOLD: f64 = 0.5;
/// Scrolling right to follow the cursor leaves this many columns of margin
/// past it, so the next character typed is never flush with the edge.
const CURSOR_SCROLL_MARGIN_COLS: f64 = 2.;
/// A search field's border is dimmer than its focused text.
const FIELD_BORDER_ALPHA: f32 = 0.6;
/// The matching-bracket outline is a soft hint, not a full-strength one.
const BRACKET_ALPHA: f32 = 0.5;
/// A search match that isn't the current one is dimmed to this alpha, so
/// the current match still reads as the one under the caret.
const MATCH_DIM_ALPHA: f32 = 0.45;
// The polish set (#778). Washes and hairlines in the text colour, never an
// agent colour, faint enough to sit under the syntax colours.
/// The word under the caret, elsewhere: a grey wash, apart from the
/// search's yellow.
const OCCURRENCE_ALPHA: f32 = 0.14;
/// An indent guide, and the caret's block's guide. A guide is a short
/// segment per line, so it needs more than a ruler's full-height line to
/// show at all: 0.10 was invisible on a dark theme at canvas zoom.
const GUIDE_ALPHA: f32 = 0.18;
const GUIDE_ACTIVE_ALPHA: f32 = 0.42;
const RULER_ALPHA: f32 = 0.12;
/// The dot for a selected space: this share of a cell, in the selection's
/// text colour, half strength.
const WHITESPACE_DOT_RATIO: f32 = 0.18;
const WHITESPACE_DOT_ALPHA: f32 = 0.55;
/// Sticky scroll pins at most this many headers: past three the band
/// hides more text than it explains.
const STICKY_MAX_ROWS: usize = 3;
/// Smooth caret: how long a glide takes (VS Code's is about 80 ms), and the
/// rows a move may cross and still glide; a longer one (a search jump, a
/// page) lands at once.
const CARET_GLIDE_MS: f64 = 80.;
const CARET_GLIDE_MAX_ROWS: f64 = 6.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Buffer,
    Query,
    Replace,
    Tree,
}

/// What a body event asks the card frame to do besides repaint.
#[derive(Clone, Debug, PartialEq)]
pub enum EditorEvent {
    None,
    /// A line for the status bar.
    Notice(String),
    /// The card's path and directory changed (a save-as, a picture the
    /// tree's cursor landed on).
    PathChanged {
        path: String,
        cwd: String,
    },
    /// Enter on a file in the tree: a tab for it, or a switch to the tab
    /// that already shows it. `editor_tabs.rs` turns it into `Card.tabs`.
    OpenTab(String),
    /// The tree's divider was dragged to this many world px from the card's
    /// edge: `editors.rs` clamps it into `Card.sidebar` (#258).
    Sidebar(f64),
}

/// The completion popup: what the provider offered and the row picked.
#[derive(Clone)]
struct CompletionPopup {
    offer: Offer,
    selected: usize,
    /// Up or Down moved the row: only then does it stay on its item while
    /// the list narrows; otherwise the best match is always the top row.
    moved: bool,
}

pub struct EditorBody {
    pub card_id: String,
    pub buffer: Buffer,
    pub path: Option<String>,
    pub cwd: String,
    /// The text as last read from or written to disk; dirty is "differs".
    saved: String,
    disk_stamp: Option<u64>,
    warned_stale: bool,
    last_disk_check: f64,
    draft_due: Option<f64>,
    pub language: Option<Language>,
    highlighting: Highlighting,
    /// Keyed by the buffer's version AND a load count: every loaded file
    /// starts a fresh buffer at version 0, and a cache keyed by version
    /// alone handed the previous file's spans (or none) to the next one.
    spans: (u64, u64, Vec<Span>),
    /// Bumped by every load, for the span cache's key.
    loads: u64,
    /// HEAD's text for the current path (`refresh_git_head`); `None`
    /// outside a git repo, or for a file HEAD does not have.
    git_head: Option<String>,
    /// What this buffer held before the file last changed under it (#602):
    /// an agent, a formatter or a `git checkout` rewrote it on disk and the
    /// clean buffer took the new text. While it is set, the gutter marks the
    /// lines changed since then instead of since HEAD, and the changed parts
    /// can be stepped through, reverted one at a time, or accepted
    /// (`change_*`). A second change on disk keeps the first baseline.
    agent_base: Option<String>,
    last_git_check: f64,
    /// The git gutter's marks, cached the same way `spans` is: the
    /// buffer's version and the load count, so switching files does not
    /// paint the previous one's marks for one frame.
    gutter: (u64, u64, Vec<GutterMark>, Vec<usize>),
    /// Where the caret was before it last leapt: Ctrl+- and Ctrl+Shift+-.
    jumps: Jumps,
    /// The file's completion provider (`complete::completer_for`) and the
    /// popup it feeds. `completion_closed_at` is the buffer version at which
    /// Escape or an accept closed it: it stays closed until the text changes.
    completer: Option<Box<dyn Provider>>,
    completion: Option<CompletionPopup>,
    completion_closed_at: Option<u64>,
    /// `editor.completeWords`: plain words when nothing else answers.
    pub complete_words: bool,
    /// `editor.formatOnSave` and `editor.formatters`, set by the reconcile.
    pub format_on_save: bool,
    pub formatters: std::collections::BTreeMap<String, String>,
    /// `editor.lsp.enabled` and `editor.lsp.servers`, set by the reconcile,
    /// and this buffer's connection to its language server, made on the
    /// first completion it needs (`lsp_offer`).
    pub lsp_enabled: bool,
    pub lsp_servers: std::collections::BTreeMap<String, String>,
    lsp: Option<LspState>,
    /// A server that would not start or died: not tried again for this buffer.
    lsp_failed: bool,
    /// The other tabs of the card, for the word list (`EditorTabs::key`).
    pub other_words: Vec<(String, Arc<Vec<String>>)>,
    /// This text's distinct words, for the other tabs' lists, cached like
    /// the spans: the buffer's version and the load count.
    word_cache: (u64, u64, Arc<Vec<String>>),
    /// The column a visual up/down keeps aiming at, with the caret it was
    /// set for: a caret moved by anything else forgets it.
    visual_goal: Option<(usize, usize)>,
    pub search: Option<Search>,
    /// What the last replace all did ("14 replaced"), shown in the panel's
    /// replace row until the query or the replacement changes.
    find_note: Option<String>,
    query: Field,
    replacement: Field,
    focus: Focus,
    /// First visible line, and the horizontal offset in world px.
    scroll_line: usize,
    scroll_x: f64,
    pub wrap: bool,
    /// Alt+Z's choice for this tab (#798), over `editor.wrap`; not saved.
    pub wrap_override: Option<bool>,
    pub highlight_line: bool,
    /// Spell check (#850): whether this buffer is checked, set by the
    /// reconcile (`editor.spellcheck` and `spell::checks`), the misspelled
    /// words found so far, when the next pass may start (a pause in typing),
    /// and the suggestions last offered for the word at the caret, with the
    /// buffer version and range they were for (`spell_use` replaces it).
    pub spellcheck: bool,
    spell: Spell,
    spell_due: Option<(infiniterm_editor::spell::Key, f64)>,
    /// The text's language (`spelling::language_of`) and the version it was
    /// read from.
    spell_language: (Option<infiniterm_editor::spell::Key>, Option<String>),
    spell_offer: Option<(u64, std::ops::Range<usize>, Vec<String>)>,
    /// The polish set (#778), set by the reconcile, all off by default:
    /// `editor.highlightOccurrences`, `indentGuides`, `smoothCaret` (already
    /// false under reduced motion), `rulers`, `whitespaceInSelection`,
    /// `stickyScroll`, `trimTrailingWhitespaceOnSave`, `insertFinalNewlineOnSave`.
    pub highlight_occurrences: bool,
    pub indent_guides: bool,
    pub smooth_caret: bool,
    pub rulers: Vec<u32>,
    pub whitespace_in_selection: bool,
    pub sticky_scroll: bool,
    pub trim_on_save: bool,
    pub final_newline_on_save: bool,
    /// The file's indent width for the guides, cached like the spans: the
    /// buffer's version and the load count it was measured at.
    indent_unit: (u64, u64, usize),
    /// The symbols sticky scroll pins headers from, cached the same way.
    sticky_symbols: (u64, u64, Vec<infiniterm_editor::symbols::Symbol>),
    /// Expand selection's steps: the selections it grew from (anchor,
    /// cursor), newest last, and the range it last grew to. Shrink pops
    /// only while the selection is still that range.
    syntax_steps: Vec<(Option<usize>, usize)>,
    syntax_grown: Option<std::ops::Range<usize>>,
    /// Smooth caret: the primary caret's char offset at the last paint and
    /// where it was drawn (world px from the text origin), and the glide in
    /// flight: its start's offset from the new place, and when it began.
    caret_drawn: Option<(usize, f64, f64)>,
    caret_glide: Option<(f64, f64, f64)>,
    /// `editor.explorer.icons`: file and folder icons in the tree.
    pub tree_icons: bool,
    /// `editor.explorer.git`: git status in the tree (#798). The store is
    /// shared by every tab (`tree_git.rs`); `tree_git_status` is the answer
    /// this tab last took from it, so painting takes no lock.
    pub tree_git: bool,
    pub tree_git_store: crate::tree_git::TreeGitStore,
    tree_git_status: Option<Arc<infiniterm_core::git_tree_status::TreeStatus>>,
    pub read_only: bool,
    pub colors: EditorColors,
    pub rules: Vec<SyntaxRule>,
    pub metrics: Metrics,
    /// App chrome typography for the editor's own status bar. Buffer text,
    /// search and completion remain on terminal typography.
    pub status_font: Font,
    pub status_font_px: f64,
    pub status_cell_w: f64,
    pub blink: bool,
    blink_epoch: f64,
    painted_phase: bool,
    /// The caret's cell at the last paint, in window pixels; `None` while
    /// the tree has the focus. What `caret_bounds` answers with.
    painted_caret: Option<Bounds<Pixels>>,
    painted_focused: bool,
    dirty: bool,
    /// The wheel's fraction of a line, carried between events.
    wheel_carry: crate::chrome::WheelCarry,
    /// The file tree, once Cmd+K or `ift <dir>` asked for one.
    pub tree: Option<Tree>,
    pub tree_focused: bool,
    /// The tree's width in world px; `sidebar.rs` decides from the card.
    pub sidebar_w: f64,
    pub sidebar_top: bool,
    /// The pointer is on the tree's divider, or it is being dragged: the line
    /// thickens and the cursor says it moves.
    divider_hover: bool,
    divider_drag: bool,
    /// The tree row a right-click menu was opened on: lit while the menu is up
    /// and the row its commands act on (#281).
    menu_row: Option<usize>,
    selecting: bool,
    /// The file on disk had Windows line endings, for the status bar.
    crlf: bool,
    /// Selected text in the status bar, as (anchor, end) columns of the
    /// bar's line (`status_line`); `selecting_status` while it is dragged.
    status_sel: Option<(usize, usize)>,
    selecting_status: bool,
    /// The rows visible at the last paint, for scrolling the cursor into view.
    rows_visible: usize,
    /// A `go_to_line` that ran before the first paint, when `rows_visible`
    /// was not known yet: the paint that learns it centres the line then.
    /// Without this `file:20` opened with line 20 at the TOP (2026-09-26).
    centre_pending: bool,
    /// Shaped rows by (line, first char), keyed by what they were shaped from.
    shaped: HashMap<(usize, usize), (u64, gpui::ShapedLine)>,
    /// Pending events for the frame, drained by `take_event`.
    events: Vec<EditorEvent>,
    /// The line a link or `ift file:42` asked for, once the text is in.
    pub pending_line: Option<u64>,
    /// The file is a picture: shown, not read. `image_stale` says the
    /// disk poll saw it change, so the next paint drops gpui's cached copy.
    image: Option<String>,
    image_stale: bool,
    /// The card's size in world px, for hit tests between paints.
    world: Size,
    /// Where this card's file lives (#560): this machine's disk, or a host's
    /// in a joined window. A host's is asked on threads and answers in `idle`.
    pub source: Arc<dyn FileSource>,
    /// Typing is refused while a host's file is loading, and after a read
    /// that failed for any reason but "not there": a buffer that stands in
    /// for a file nobody could read must never be saved over it.
    pub host_locked: bool,
    host_load: Option<(Receiver<HostRead>, bool)>,
    host_save: Option<Receiver<SaveAnswer>>,
    host_disk: Option<Receiver<DiskAnswer>>,
    /// The tree's folders, from `source` (made at the first need, and again
    /// if the source is replaced).
    dirs: Option<HostDirs>,
    /// The cached copy of a host's picture, once fetched: the host path it
    /// is for, and where it is on this Mac with its mtime on the host.
    host_picture: Option<Receiver<PictureFetched>>,
    /// Where host pictures are cached (`host_pictures::cache_dir`; a test's
    /// own folder).
    picture_dir: std::path::PathBuf,
    /// The answer to a HEAD question, asked on a thread for a local file as
    /// for a host's (#717): `git` is a process, and the UI never waits for one.
    git_ask: Option<Receiver<GitAnswer>>,
    /// A local file's place in its repo from the last answer, and the
    /// `head_stamp` taken before that ask: the poll asks again only when
    /// the stamp moves.
    git_seen: Option<GitSeen>,
    /// Folder to repository root, shared by every editor tab of the app, so
    /// tabs in one repo run `git rev-parse` once, not once each.
    pub git_repos: GitRepos,
    /// A watch on the open host file, with the path it is on; `file_watch_start`
    /// is one being set up on a thread. `file_watch_unsupported`: the host's
    /// helper cannot watch, so the file is polled.
    file_watch: Option<(String, Watch)>,
    file_watch_start: Option<Receiver<(String, Result<Watch, FileError>)>>,
    file_watch_unsupported: bool,
    /// When the open host file was last asked about without a watch.
    last_host_poll: f64,
    /// `Some` for a diff card: this body is then read-only, holds the merged
    /// text of HEAD and the working tree, and its tree is the changed files
    /// (`diff.rs`). Every file-touching path below checks it.
    diff: Option<diff::DiffView>,
}

/// Folder to repository root, learned from `git_head` answers (`git_repos`).
pub type GitRepos = Arc<std::sync::Mutex<std::collections::HashMap<String, String>>>;

/// The one map every editor tab shares; a test gives its bodies their own.
fn shared_git_repos() -> GitRepos {
    static REPOS: std::sync::OnceLock<GitRepos> = std::sync::OnceLock::new();
    REPOS.get_or_init(GitRepos::default).clone()
}

/// What a HEAD question answered: the path it was for, HEAD's text (`None`
/// outside a repo), and for a local file its repo and relative path with the
/// stamp taken before the ask (`None` on the first ask, before the repo is
/// known).
struct GitAnswer {
    path: String,
    head: Option<String>,
    place: Option<(String, String)>,
    stamp: Option<infiniterm_core::git_repo::HeadStamp>,
}

/// A local tab's last answer: where its file is in which repo, and the
/// stamp that answer was asked under.
struct GitSeen {
    path: String,
    repo: String,
    rel: String,
    stamp: Option<infiniterm_core::git_repo::HeadStamp>,
}

/// The folder a path is in, the key of `git_repos`.
fn folder_of(path: &str) -> String {
    std::path::Path::new(path)
        .parent()
        .map_or_else(String::new, |p| p.to_string_lossy().into_owned())
}

/// What a host's `read` answered, for a load.
type HostRead = Result<infiniterm_core::file_source::FileData, FileError>;

/// What a host's `write` answered, with the text that was sent.
struct SaveAnswer {
    result: Result<Option<u64>, FileError>,
    text: String,
}

/// A host picture fetched into the cache: the host path asked for, and the
/// cached copy with the file's mtime, or why not.
type PictureFetched = (String, Result<(std::path::PathBuf, Option<u64>), FileError>);

/// What the host's poll of the open file found.
enum DiskAnswer {
    Same,
    /// The open picture changed on the host: its new cached copy.
    Picture {
        cached: std::path::PathBuf,
        mtime: Option<u64>,
    },
    /// The file the card read is gone from the host.
    Gone,
    Changed {
        mtime: Option<u64>,
        text: String,
    },
}

fn hex(s: &str) -> Hsla {
    crate::chrome::hex(s).unwrap_or(gpui::white())
}

impl EditorBody {
    pub fn new(
        card_id: &str,
        path: Option<String>,
        cwd: String,
        metrics: &Metrics,
        world: Size,
    ) -> EditorBody {
        EditorBody {
            card_id: card_id.to_string(),
            buffer: Buffer::new(""),
            language: path.as_deref().and_then(Language::for_path),
            path,
            cwd,
            saved: String::new(),
            disk_stamp: None,
            warned_stale: false,
            last_disk_check: 0.,
            draft_due: None,
            highlighting: Highlighting::default(),
            spans: (u64::MAX, 0, vec![]),
            loads: 0,
            git_head: None,
            agent_base: None,
            last_git_check: 0.,
            gutter: (u64::MAX, 0, vec![], vec![]),
            jumps: Jumps::default(),
            completer: None,
            completion: None,
            completion_closed_at: None,
            complete_words: true,
            format_on_save: false,
            formatters: Default::default(),
            lsp_enabled: false,
            lsp_servers: Default::default(),
            lsp: None,
            lsp_failed: false,
            other_words: vec![],
            word_cache: (u64::MAX, 0, Arc::new(vec![])),
            visual_goal: None,
            search: None,
            find_note: None,
            query: Field::default(),
            replacement: Field::default(),
            focus: Focus::Buffer,
            scroll_line: 0,
            scroll_x: 0.,
            wrap: false,
            wrap_override: None,
            highlight_line: false,
            spellcheck: false,
            spell: Spell::default(),
            spell_due: None,
            spell_language: (None, None),
            spell_offer: None,
            highlight_occurrences: false,
            indent_guides: false,
            smooth_caret: false,
            rulers: vec![],
            whitespace_in_selection: false,
            sticky_scroll: false,
            trim_on_save: false,
            final_newline_on_save: false,
            indent_unit: (u64::MAX, 0, 0),
            sticky_symbols: (u64::MAX, 0, vec![]),
            syntax_steps: vec![],
            syntax_grown: None,
            caret_drawn: None,
            caret_glide: None,
            tree_icons: false,
            tree_git: false,
            tree_git_store: crate::tree_git::shared(),
            tree_git_status: None,
            read_only: false,
            colors: EditorColors {
                background: "#0e101a".into(),
                foreground: "#b9c4d2".into(),
                cursor: "#b9c4d2".into(),
                cursor_text: "#0e101a".into(),
                selection: "#e39500".into(),
                selection_text: "#0e101a".into(),
                gutter: "#5a6472".into(),
                misspelled: "#f85149".into(),
            },
            rules: vec![],
            metrics: metrics.clone(),
            status_font: metrics.font(),
            status_font_px: metrics.font_px,
            status_cell_w: metrics.cell_w,
            blink: true,
            blink_epoch: 0.,
            painted_phase: true,
            painted_caret: None,
            painted_focused: false,
            dirty: true,
            wheel_carry: crate::chrome::WheelCarry::default(),
            tree: None,
            tree_focused: false,
            sidebar_w: 0.,
            sidebar_top: false,
            divider_hover: false,
            divider_drag: false,
            menu_row: None,
            selecting: false,
            crlf: false,
            status_sel: None,
            selecting_status: false,
            rows_visible: 1,
            centre_pending: false,
            shaped: HashMap::new(),
            events: vec![],
            pending_line: None,
            image: None,
            image_stale: false,
            world,
            source: Arc::new(LocalSource),
            host_locked: false,
            host_load: None,
            host_save: None,
            host_disk: None,
            dirs: None,
            host_picture: None,
            picture_dir: infiniterm_core::host_pictures::cache_dir(),
            git_ask: None,
            git_seen: None,
            git_repos: shared_git_repos(),
            file_watch: None,
            file_watch_start: None,
            file_watch_unsupported: false,
            last_host_poll: 0.,
            diff: None,
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
        self.shaped.clear();
    }

    pub fn take_events(&mut self) -> Vec<EditorEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn is_dirty(&self) -> bool {
        !self.buffer.equals(&self.saved)
    }

    fn line_h(&self) -> f64 {
        self.metrics.font_px * self.metrics.line_height
    }

    fn now_dirty(&mut self, now: f64) {
        self.dirty = true;
        self.blink_epoch = now;
        self.draft_due = Some(now + DRAFT_MS);
    }

    /// Loads a file into this card: at creation, and from the tree. With
    /// the draft only at creation; a file picked from the tree is a fresh
    /// read. The card's path and directory follow.
    pub fn load(&mut self, path: &str, with_draft: bool, now: f64) {
        self.path = Some(path.to_string());
        self.cwd = parent_of(path);
        self.language = Language::for_path(path);
        self.completer = provider_for(path);
        self.completion = None;
        self.warned_stale = false;
        self.agent_base = None;
        self.scroll_line = 0;
        self.scroll_x = 0.;
        self.shaped.clear();
        self.loads += 1;
        // A host's picture is fetched into a cache folder on this Mac and
        // drawn from there (`host_pictures.rs`); a local one is as ever.
        let host = !self.source.is_local();
        self.image = (Language::is_image(path) && !host).then(|| path.to_string());
        if host && Language::is_image(path) {
            self.start_host_picture(path, now);
            return;
        }
        if host {
            self.start_host_load(path, with_draft, now);
            return;
        }
        if self.image.is_some() {
            // Nothing to read: the decoder reads the file at paint time.
            self.buffer = Buffer::new("");
            self.saved.clear();
            self.disk_stamp = file_mtime(path);
            self.dirty = true;
            self.blink_epoch = now;
            return;
        }
        match file_read(path) {
            Ok(text) => {
                self.crlf = text.contains("\r\n");
                self.saved = text.clone();
                self.disk_stamp = file_mtime(path);
                let draft = if with_draft {
                    draft_read(&self.card_id).ok().flatten()
                } else {
                    None
                };
                self.buffer = Buffer::new(draft.as_deref().unwrap_or(&text));
            }
            // Not there yet: a new file, vim's way. The buffer starts
            // empty (or from its draft) and the first save creates it;
            // closing without one leaves nothing on disk.
            Err(_) if !std::path::Path::new(path).exists() => {
                self.saved.clear();
                self.disk_stamp = None;
                let draft = if with_draft {
                    draft_read(&self.card_id).ok().flatten()
                } else {
                    None
                };
                self.buffer = Buffer::new(draft.as_deref().unwrap_or(""));
                self.events.push(EditorEvent::Notice(format!(
                    "new file: {}",
                    infiniterm_core::paths::base_name(path)
                )));
            }
            Err(e) => {
                eprintln!("[infiniterm/warn] could not read {path}: {e}");
                self.events.push(EditorEvent::Notice(format!(
                    "could not open {}",
                    infiniterm_core::paths::base_name(path)
                )));
            }
        }
        if let Some(line) = self.pending_line.take() {
            self.go_to_line(line as usize);
        }
        self.refresh_git_head();
        self.dirty = true;
        self.blink_epoch = now;
    }

    /// Untitled: the draft is all there is.
    pub fn load_untitled(&mut self) {
        if let Ok(Some(draft)) = draft_read(&self.card_id) {
            self.buffer = Buffer::new(&draft);
        }
        self.loads += 1;
        self.git_head = None;
        self.dirty = true;
    }

    /// Writes the buffer to `path`, which the card now carries. A picture
    /// has an empty buffer, and writing that would erase the file.
    pub fn save(&mut self, path: &str, now: f64) {
        // A diff's buffer is the merged text of two files: writing it to
        // `path` would put the removed lines into the source.
        if self.image.is_some() || self.diff.is_some() {
            return;
        }
        if self.path.as_deref() != Some(path) {
            self.path = Some(path.to_string());
            self.cwd = parent_of(path);
            self.language = Language::for_path(path);
            self.completer = provider_for(path);
            self.completion = None;
            // A save-as can change the grammar without changing the text.
            self.loads += 1;
        }
        self.tidy_before_save(now);
        if !self.source.is_local() {
            self.start_host_save(path, now);
            return;
        }
        // Format on save (#602): the text is formatted first, so what goes to
        // disk is what the buffer shows. Whatever goes wrong leaves the text
        // as it is and the save goes on.
        let formatted = if self.format_on_save && !self.read_only {
            self.format_buffer(path, now)
        } else {
            FormatOutcome::NoFormatter
        };
        let text = self.buffer.text();
        match file_write(path, &text) {
            Ok(()) => {
                self.saved = text;
                self.disk_stamp = file_mtime(path);
                self.draft_due = None;
                let _ = draft_delete(&self.card_id);
                let name = infiniterm_core::paths::base_name(path);
                self.events.push(EditorEvent::Notice(match formatted {
                    FormatOutcome::Changed => format!("saved {name}, formatted"),
                    FormatOutcome::Failed(why) => format!("saved {name}, not formatted: {why}"),
                    _ => format!("saved {name}"),
                }));
            }
            Err(e) => {
                eprintln!("[infiniterm/warn] could not save {path}: {e}");
                self.events
                    .push(EditorEvent::Notice(format!("could not save: {e}")));
            }
        }
        self.dirty = true;
        self.blink_epoch = now;
    }

    /// Runs the language's formatter over the text (`infiniterm_editor::
    /// format`): the `editor.formatters.<language>` command, else the
    /// built-in one. The caret keeps its line and column, and the result is
    /// one undo step. Local files only.
    pub fn format_buffer(&mut self, path: &str, now: f64) -> FormatOutcome {
        use infiniterm_editor::format;
        if !self.source.is_local() {
            return FormatOutcome::Failed("only files on this machine".into());
        }
        let Some(lang) = self.language else {
            return FormatOutcome::NoFormatter;
        };
        let Some(command) = self
            .formatters
            .get(lang.badge())
            .map(String::as_str)
            .or_else(|| format::default_command(lang))
        else {
            return FormatOutcome::NoFormatter;
        };
        let text = self.buffer.text();
        let new = match format::run(command, path, &text, format::TIMEOUT) {
            Ok(new) => new,
            Err(why) => return FormatOutcome::Failed(why),
        };
        if new == text {
            return FormatOutcome::Unchanged;
        }
        self.replace_keeping_caret(&new, now);
        FormatOutcome::Changed
    }

    /// The whole text replaced as one undo step, the caret kept on its line
    /// and column: what a formatter or a save's tidy hands back.
    fn replace_keeping_caret(&mut self, new: &str, now: f64) {
        let (line, col) = (
            self.buffer.line_of(self.buffer.cursor()),
            self.buffer.col_of(self.buffer.cursor()),
        );
        self.buffer.set_text(new, now);
        let line = line.min(self.buffer.line_count().saturating_sub(1));
        let room = self.buffer.line(line).chars().count();
        self.buffer
            .set_cursor(self.buffer.line_start(line) + col.min(room));
        self.now_dirty(now);
    }

    /// `editor.trimTrailingWhitespaceOnSave` and `insertFinalNewlineOnSave`
    /// (#778): applied to the buffer before it is written, so the buffer and
    /// the file agree, as one undo step. Nothing when both are off.
    fn tidy_before_save(&mut self, now: f64) {
        if self.read_only || !(self.trim_on_save || self.final_newline_on_save) {
            return;
        }
        let text = self.buffer.text();
        let new = infiniterm_editor::transforms::tidy_on_save(
            &text,
            self.trim_on_save,
            self.final_newline_on_save,
        );
        if new != text {
            self.replace_keeping_caret(&new, now);
        }
    }

    /// `editor.format`: format now, and say what happened in the status bar.
    pub fn format_document(&mut self, path: &str, now: f64) {
        let note = match self.format_buffer(path, now) {
            FormatOutcome::Changed => "formatted".to_string(),
            FormatOutcome::Unchanged => "already formatted".to_string(),
            FormatOutcome::NoFormatter => "no formatter for this file".to_string(),
            FormatOutcome::Failed(why) => format!("not formatted: {why}"),
        };
        self.events.push(EditorEvent::Notice(note));
    }

    /// Housekeeping between frames: the draft, the disk poll.
    pub fn idle(&mut self, now: f64) {
        // A diff has its own poll: the disk poll below would read `path` into
        // the buffer, and the git gutter would diff the merged text.
        if self.diff.is_some() {
            self.diff_idle(now);
            return;
        }
        self.take_host_answers(now);
        self.lsp_poll();
        self.spell_idle(now);
        if self.draft_due.is_some_and(|due| now >= due) {
            self.draft_due = None;
            if self.is_dirty() {
                if let Err(e) = draft_write(&self.card_id, &self.buffer.text()) {
                    eprintln!("[infiniterm/warn] could not keep the draft: {e}");
                }
            } else {
                let _ = draft_delete(&self.card_id);
            }
        }
        if !self.source.is_local() {
            self.host_tick(now);
        } else if now - self.last_disk_check >= DISK_POLL_MS {
            self.last_disk_check = now;
            self.check_disk(now);
            // The tree follows the disk too: a file made outside the app
            // (a build, a download, another card's shell) appears.
            if let Some(tree) = self.tree.as_mut() {
                if tree.refresh(&mut list_dir) {
                    self.dirty = true;
                }
                // Its git status, on a thread (#717); a tab on the same tree
                // that asked this poll already makes this a no-op.
                if self.tree_git {
                    let root = tree.root.clone();
                    crate::tree_git::ask(
                        &self.tree_git_store,
                        &tree.root,
                        now,
                        DISK_POLL_MS,
                        move || {
                            infiniterm_core::git_tree_status::status(std::path::Path::new(&root))
                                .ok()
                        },
                    );
                }
            }
        }
        // A landed answer (this tab's ask or another's) redraws the tree.
        let status = match (&self.tree, self.tree_git && self.source.is_local()) {
            (Some(tree), true) => crate::tree_git::get(&self.tree_git_store, &tree.root),
            _ => None,
        };
        let same = match (&status, &self.tree_git_status) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.tree_git_status = status;
            self.dirty = true;
        }
        // The gutter's own poll: HEAD moves on a commit, checkout or
        // stash elsewhere, not on every keystroke, so it is not worth a
        // shell-out that often either. Same cadence as the disk poll, its
        // own timer so the two do not have to land on the same frame.
        let git_poll = if self.source.is_local() {
            DISK_POLL_MS
        } else {
            HOST_GIT_POLL_MS
        };
        if now - self.last_git_check >= git_poll {
            self.last_git_check = now;
            self.refresh_git_head();
            self.dirty = true;
        }
    }

    /// Spell check's share of the idle step (#850): once typing pauses, a
    /// slice of the pass over the text; the underlines change when it ends.
    fn spell_idle(&mut self, now: f64) {
        if !self.spellcheck || !crate::spelling::AVAILABLE || self.image.is_some() {
            return;
        }
        let key = (self.buffer.version, self.loads);
        let generation = crate::spelling::generation();
        if self.spell.is_done(key, generation) {
            return;
        }
        match self.spell_due {
            Some((k, at)) if k == key => {
                if now < at {
                    return;
                }
            }
            _ => {
                self.spell_due = Some((key, now + SPELL_PAUSE_MS));
                return;
            }
        }
        // The text's language, once per version; a different one makes
        // every answer so far wrong.
        if self.spell_language.0 != Some(key) {
            let sample: String = self
                .buffer
                .text()
                .chars()
                .take(SPELL_LANGUAGE_SAMPLE)
                .collect();
            let language = crate::spelling::language_of(&sample);
            if language != self.spell_language.1 {
                self.spell.clear();
            }
            self.spell_language = (Some(key), language);
        }
        let language = self.spell_language.1.clone();
        let buffer = &self.buffer;
        let finished = self.spell.run(
            key,
            generation,
            buffer.line_count(),
            &|l| buffer.line(l),
            infiniterm_editor::spell::is_markdown(self.path.as_deref()),
            SPELL_BUDGET,
            &mut |text| crate::spelling::misspelled(text, language.as_deref()),
        );
        if finished {
            self.spell_due = None;
            self.dirty = true;
        }
    }

    /// The misspelled word at the caret, or at the start of the selection
    /// (a right-click or Next selects one): its char range in the buffer
    /// and its text.
    fn spell_word(&self) -> Option<(std::ops::Range<usize>, String)> {
        if !self.spellcheck {
            return None;
        }
        let pos = self
            .buffer
            .selection()
            .map_or(self.buffer.cursor(), |s| s.start);
        let line = self.buffer.line_of(pos);
        let text = self.buffer.line(line);
        let r = self.spell.word_at(line, &text, self.buffer.col_of(pos))?;
        let start = self.buffer.line_start(line);
        let word = text.chars().skip(r.start).take(r.len()).collect();
        Some((start + r.start..start + r.end, word))
    }

    /// The checker's guesses for the misspelled word at the caret, for the
    /// right-click menu and the palette: the word and its guesses, kept for
    /// `spell_use`. `None` off a misspelled word.
    pub fn spell_offer(&mut self) -> Option<(String, Vec<String>)> {
        let (range, word) = self.spell_word()?;
        let guesses = crate::spelling::guesses(&word, self.spell_language.1.as_deref());
        self.spell_offer = Some((self.buffer.version, range, guesses.clone()));
        Some((word, guesses))
    }

    /// Replaces the offered word with guess `i`, unless the text changed
    /// since the offer.
    pub fn spell_use(&mut self, i: usize, now: f64) {
        let Some((version, range, guesses)) = self.spell_offer.take() else {
            return;
        };
        let Some(guess) = guesses.get(i).filter(|_| version == self.buffer.version) else {
            return;
        };
        if self.read_only {
            return;
        }
        self.buffer.replace_range(range, guess, now);
        self.now_dirty(now);
        self.ensure_cursor_visible();
    }

    /// Selects the next misspelled word after the caret, wrapping to the top.
    pub fn spell_next(&mut self) {
        if !self.spellcheck {
            return self.note("spell check is off for this file");
        }
        let pos = self.buffer.cursor();
        let line = self.buffer.line_of(pos);
        let col = self.buffer.col_of(pos);
        let buffer = &self.buffer;
        let Some((l, r)) = self.spell.next_after(line, col, &|l| buffer.line(l)) else {
            return self.note("no misspelled words");
        };
        let start = self.buffer.line_start(l);
        self.note_jump();
        self.buffer.select_range(start + r.start..start + r.end);
        self.ensure_cursor_visible();
        self.dirty = true;
    }

    /// Learn (into the user's dictionary) or Ignore (until the app quits)
    /// the misspelled word at the caret.
    pub fn spell_accept(&mut self, learn: bool) {
        let Some((_, word)) = self.spell_word() else {
            return self.note("no misspelled word at the caret");
        };
        if learn {
            crate::spelling::learn(&word);
        } else {
            crate::spelling::ignore(&word);
        }
    }

    /// A right-click at `local`: a misspelled word under it is selected, so
    /// the menu's spelling rows are for it (TextEdit does the same). True
    /// when one was.
    pub fn select_misspelled_at(&mut self, local: Point) -> bool {
        if !self.spellcheck || self.tree_row_at(local).is_some() {
            return false;
        }
        let idx = self.index_at(local, self.world);
        let line = self.buffer.line_of(idx);
        let text = self.buffer.line(line);
        let col = self.buffer.col_of(idx);
        let Some(r) = self.spell.word_at(line, &text, col) else {
            return false;
        };
        let start = self.buffer.line_start(line);
        self.buffer.select_range(start + r.start..start + r.end);
        self.dirty = true;
        true
    }

    /// The file changing under the editor: the theme picker writes
    /// settings.json while it may be open. A clean buffer takes the disk
    /// version silently; a dirty one is told once and keeps its changes.
    fn check_disk(&mut self, now: f64) {
        let Some(path) = self.path.clone().filter(|_| self.diff.is_none()) else {
            return;
        };
        let stamp = file_mtime(&path);
        if stamp.is_none() || stamp == self.disk_stamp {
            return;
        }
        self.disk_stamp = stamp;
        if self.image.is_some() {
            self.image_stale = true;
            self.dirty = true;
            return;
        }
        let Ok(text) = file_read(&path) else { return };
        self.apply_disk_text(&path, text, now);
    }

    /// The text the disk has now, when it is not the one this card last read
    /// or wrote: a clean buffer takes it, a dirty one keeps its changes.
    fn apply_disk_text(&mut self, path: &str, text: String, now: f64) {
        if text == self.saved {
            return;
        }
        if self.is_dirty() {
            if !self.warned_stale {
                self.events.push(EditorEvent::Notice(format!(
                    "{} changed on disk; your unsaved changes are kept",
                    infiniterm_core::paths::base_name(path)
                )));
            }
            self.warned_stale = true;
            self.saved = text; // dirty now means "differs from the disk now"
            return;
        }
        // The text before the change is what a reviewer compares with. Kept
        // from the first change until accepted, so two edits in a row review
        // as one. Not for a buffer that was empty or loading.
        let before = self.buffer.text();
        self.saved = text.clone();
        // The caret and the top line follow their code through lines added
        // or removed above them (#778), rather than keeping a char offset
        // that now points somewhere else.
        let caret = self.buffer.cursor();
        let (line, col) = (self.buffer.line_of(caret), self.buffer.col_of(caret));
        let line = infiniterm_editor::diff::follow_line(&before, &text, line);
        self.scroll_line = infiniterm_editor::diff::follow_line(&before, &text, self.scroll_line);
        self.buffer.set_text(&text, now);
        let line = line.min(self.buffer.line_count().saturating_sub(1));
        let room = self.buffer.line(line).chars().count();
        self.buffer
            .set_cursor(self.buffer.line_start(line) + col.min(room));
        self.dirty = true;
        if self.agent_base.is_none() && !before.is_empty() && self.diff.is_none() {
            self.agent_base = Some(before);
        }
        self.gutter.0 = u64::MAX;
        match self.agent_base.as_deref().map(|b| hunks(b, &text).len()) {
            Some(0) => self.agent_base = None,
            Some(n) => self.events.push(EditorEvent::Notice(format!(
                "{} changed on disk: {n} changed part{} marked in the gutter, \
                 see Editor: revert change in the palette",
                infiniterm_core::paths::base_name(path),
                if n == 1 { " is" } else { "s are" },
            ))),
            None => {}
        }
    }

    /// The changed parts since the file last changed under this buffer
    /// (`agent_base`), empty when there is nothing to review.
    fn change_hunks(&self) -> Vec<Hunk> {
        self.agent_base
            .as_deref()
            .map(|b| hunks(b, &self.buffer.text()))
            .unwrap_or_default()
    }

    fn note(&mut self, text: &str) {
        self.events.push(EditorEvent::Notice(text.to_string()));
    }

    /// `editor.change.revert`: put the changed part under the caret back as
    /// it was. One undo step; the buffer is then different from the disk, so
    /// saving writes the reverted text.
    pub fn change_revert(&mut self, now: f64) {
        let list = self.change_hunks();
        let line = self.buffer.line_of(self.buffer.cursor());
        let Some(h) = hunk_at(&list, line).map(|i| &list[i]) else {
            return self.note(if list.is_empty() {
                "no changes to review"
            } else {
                "no changed part at the caret"
            });
        };
        let new = revert_hunk(&self.buffer.text(), h);
        self.replace_text_keeping_caret(&new, now);
        let left = self.change_hunks().len();
        if left == 0 {
            self.agent_base = None;
        }
        self.note(&format!(
            "reverted; {left} changed part{} left",
            if left == 1 { "" } else { "s" }
        ));
    }

    /// `editor.change.revertAll`: the text as it was before the file changed.
    pub fn change_revert_all(&mut self, now: f64) {
        let Some(base) = self.agent_base.take() else {
            return self.note("no changes to review");
        };
        self.replace_text_keeping_caret(&base, now);
        self.note("reverted every change");
    }

    /// `editor.change.accept`: the changes are the new baseline.
    pub fn change_accept(&mut self) {
        if self.agent_base.take().is_none() {
            return self.note("no changes to review");
        }
        self.gutter.0 = u64::MAX;
        self.dirty = true;
        self.note("changes accepted");
    }

    /// `editor.change.next` and `.prev`: the caret to the next or previous
    /// changed part, wrapping.
    pub fn change_jump(&mut self, forward: bool) {
        let list = self.change_hunks();
        if list.is_empty() {
            return self.note("no changes to review");
        }
        let line = self.buffer.line_of(self.buffer.cursor());
        let target = if forward {
            list.iter().find(|h| h.new.start > line).unwrap_or(&list[0])
        } else {
            list.iter()
                .rev()
                .find(|h| h.new.start < line)
                .unwrap_or(&list[list.len() - 1])
        };
        self.note_jump();
        let at = self
            .buffer
            .line_start(target.new.start.min(self.buffer.line_count() - 1));
        self.buffer.set_cursor(at);
        self.ensure_cursor_visible();
        self.dirty = true;
    }

    /// A whole-text replace that leaves the caret on its line and column,
    /// as one undo step.
    fn replace_text_keeping_caret(&mut self, text: &str, now: f64) {
        let (line, col) = (
            self.buffer.line_of(self.buffer.cursor()),
            self.buffer.col_of(self.buffer.cursor()),
        );
        self.buffer.set_text(text, now);
        let line = line.min(self.buffer.line_count().saturating_sub(1));
        let room = self.buffer.line(line).chars().count();
        self.buffer
            .set_cursor(self.buffer.line_start(line) + col.min(room));
        self.gutter.0 = u64::MAX;
        self.now_dirty(now);
    }

    // ---- A host's file (#560): every call is asked on a thread and its
    // answer taken in `idle`, so a slow link never stops a frame. ----

    /// Starts reading the host's file; the card says so and takes no typing
    /// until the text is in.
    fn start_host_load(&mut self, path: &str, with_draft: bool, now: f64) {
        self.buffer = Buffer::new("Loading from the host...");
        self.saved.clear();
        self.disk_stamp = None;
        self.host_locked = true;
        self.host_save = None;
        self.host_disk = None;
        let (tx, rx) = channel();
        self.host_load = Some((rx, with_draft));
        let (source, path) = (self.source.clone(), path.to_string());
        std::thread::spawn(move || {
            let _ = tx.send(source.read(&path));
        });
        self.dirty = true;
        self.blink_epoch = now;
    }

    /// A picture on the host: fetched on a thread into the cache folder; the
    /// card says so until it is in, and draws the cached copy then.
    fn start_host_picture(&mut self, path: &str, now: f64) {
        self.buffer = Buffer::new("Loading from the host...");
        self.saved.clear();
        self.disk_stamp = None;
        self.host_locked = true;
        self.host_save = None;
        self.host_disk = None;
        let (tx, rx) = channel();
        self.host_picture = Some(rx);
        let (source, path, dir) = (
            self.source.clone(),
            path.to_string(),
            self.picture_dir.clone(),
        );
        std::thread::spawn(move || {
            let result = infiniterm_core::host_pictures::fetch(&*source, &dir, &path);
            let _ = tx.send((path, result));
        });
        self.dirty = true;
        self.blink_epoch = now;
    }

    /// The picture's cached copy is in (or why it is not).
    fn finish_picture(
        &mut self,
        path: &str,
        result: Result<(std::path::PathBuf, Option<u64>), FileError>,
    ) {
        if self.path.as_deref() != Some(path) {
            return;
        }
        match result {
            Ok((cached, mtime)) => {
                self.image = Some(cached.to_string_lossy().into_owned());
                self.buffer = Buffer::new("");
                self.disk_stamp = mtime;
                self.host_locked = false;
            }
            Err(e) => {
                self.buffer =
                    Buffer::new(&format!("Could not read this picture from the host:\n{e}"));
                self.image = None;
                self.events.push(EditorEvent::Notice(format!(
                    "could not open {} from the host",
                    infiniterm_core::paths::base_name(path)
                )));
            }
        }
        self.dirty = true;
    }

    /// The host's answer to a load: the text, a new file (vim's way, as a
    /// local one), or the reason it could not be read.
    fn finish_load(&mut self, answer: HostRead, with_draft: bool, now: f64) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let draft = if with_draft {
            draft_read(&self.card_id).ok().flatten()
        } else {
            None
        };
        match answer {
            Ok(data) => {
                let text = data.text();
                self.crlf = text.contains("\r\n");
                self.saved = text.clone();
                self.disk_stamp = data.mtime_ms;
                self.buffer = Buffer::new(draft.as_deref().unwrap_or(&text));
                self.host_locked = false;
            }
            // Not there yet: a new file on the host; the first save makes it.
            Err(e) if e.code == infiniterm_core::file_source::Code::NotFound => {
                self.saved.clear();
                self.disk_stamp = None;
                self.buffer = Buffer::new(draft.as_deref().unwrap_or(""));
                self.host_locked = false;
                self.events.push(EditorEvent::Notice(format!(
                    "new file on the host: {}",
                    infiniterm_core::paths::base_name(&path)
                )));
            }
            // Anything else: the card says why and stays locked, so nothing
            // typed into a stand-in buffer can be saved over a file nobody
            // could read.
            Err(e) => {
                self.buffer = Buffer::new(&format!("Could not read this file from the host:\n{e}"));
                self.saved.clear();
                self.host_locked = true;
                self.events.push(EditorEvent::Notice(format!(
                    "could not open {} from the host",
                    infiniterm_core::paths::base_name(&path)
                )));
            }
        }
        if let Some(line) = self.pending_line.take() {
            self.go_to_line(line as usize);
        }
        // The gutter's HEAD, now that the file is in (a local load does this
        // at its end).
        self.refresh_git_head();
        self.dirty = true;
        self.blink_epoch = now;
    }

    /// Sends the buffer to the host, expecting the file as it was read (or as
    /// the last save left it). One save at a time.
    fn start_host_save(&mut self, path: &str, now: f64) {
        if self.host_save.is_some() {
            self.events.push(EditorEvent::Notice(
                "still saving; try again in a moment".into(),
            ));
            return;
        }
        if self.host_locked {
            self.events.push(EditorEvent::Notice(
                "this file is not loaded from the host".into(),
            ));
            return;
        }
        let text = self.buffer.text();
        let (tx, rx) = channel();
        self.host_save = Some(rx);
        let (source, path, expect, sent) = (
            self.source.clone(),
            path.to_string(),
            self.disk_stamp,
            text.clone(),
        );
        std::thread::spawn(move || {
            let result = source.write(&path, sent.as_bytes(), expect);
            let _ = tx.send(SaveAnswer { result, text: sent });
        });
        self.dirty = true;
        self.blink_epoch = now;
    }

    /// The host's answer to a save. A refusal is the same story as an external
    /// edit under a dirty buffer: the changes are kept, it is said once, and
    /// a second save overwrites on purpose (it now expects the host's file).
    fn finish_save(&mut self, answer: SaveAnswer, now: f64) {
        let name = self
            .path
            .as_deref()
            .map(infiniterm_core::paths::base_name)
            .unwrap_or_default()
            .to_string();
        match answer.result {
            Ok(mtime) => {
                self.saved = answer.text;
                self.disk_stamp = mtime;
                self.warned_stale = false;
                if self.is_dirty() {
                    // Typed while it was going: the draft keeps that.
                    self.draft_due = Some(now + DRAFT_MS);
                } else {
                    self.draft_due = None;
                    let _ = draft_delete(&self.card_id);
                }
                self.events
                    .push(EditorEvent::Notice(format!("saved {name} on the host")));
                // What the host's watch said during the save was ours; this
                // finds a change by somebody else made at the same moment.
                self.ask_host_disk();
            }
            Err(e) if e.code == infiniterm_core::file_source::Code::ChangedOnHost => {
                self.disk_stamp = e.mtime_ms;
                self.warned_stale = true;
                self.events.push(EditorEvent::Notice(format!(
                    "{name} changed on the host since you opened it; your changes are kept. Save again to overwrite it"
                )));
            }
            Err(e) => {
                eprintln!("[infiniterm/warn] could not save to the host: {e}");
                self.events
                    .push(EditorEvent::Notice(format!("could not save: {e}")));
            }
        }
        self.dirty = true;
        self.blink_epoch = now;
    }

    /// Asks the host whether the open file moved: its mtime first, the text
    /// only when it did. One question at a time.
    fn ask_host_disk(&mut self) {
        // Not while saving: the watch fires for our own write, and the
        // answer to a save asks again (`finish_save`).
        if self.host_disk.is_some()
            || self.host_load.is_some()
            || self.host_save.is_some()
            || self.host_locked
        {
            return;
        }
        let Some(path) = self.path.clone().filter(|_| self.diff.is_none()) else {
            return;
        };
        let (tx, rx) = channel();
        self.host_disk = Some(rx);
        let (source, known, dir) = (
            self.source.clone(),
            self.disk_stamp,
            self.picture_dir.clone(),
        );
        std::thread::spawn(move || {
            let answer = (|| {
                let stat = match source.stat(&path) {
                    Ok(stat) => stat,
                    // Said only for a file the card had read: a new file that
                    // is not made yet is not "gone".
                    Err(e)
                        if e.code == infiniterm_core::file_source::Code::NotFound
                            && known.is_some() =>
                    {
                        return Some(DiskAnswer::Gone);
                    }
                    Err(_) => return None,
                };
                if stat.mtime_ms.is_none() || stat.mtime_ms == known {
                    return Some(DiskAnswer::Same);
                }
                // A picture is not read as text: its new version is fetched
                // into the cache.
                if Language::is_image(&path) {
                    let (cached, mtime) =
                        infiniterm_core::host_pictures::fetch(&*source, &dir, &path).ok()?;
                    return Some(DiskAnswer::Picture { cached, mtime });
                }
                let data = source.read(&path).ok()?;
                Some(DiskAnswer::Changed {
                    mtime: data.mtime_ms,
                    text: data.text(),
                })
            })()
            // The host gone, or the file: nothing to say; the poll asks again.
            .unwrap_or(DiskAnswer::Same);
            let _ = tx.send(answer);
        });
    }

    /// What a host card keeps up to date between frames: the tree's folders
    /// (listings that arrived, folders the host changed) and the open file.
    /// A watch on the host says when something moved; where there is none
    /// (an older host, a link that dropped) the poll asks instead.
    fn host_tick(&mut self, now: f64) {
        if let Some(tree) = self.tree.as_mut() {
            let dirs = host_dirs(&mut self.dirs, &self.source);
            let shown = tree.shown_dirs();
            let root = tree.root.clone();
            let up = dirs.tick(&shown, &root, now);
            if !up.listings.is_empty() || !up.notices.is_empty() {
                self.dirty = true;
            }
            for (dir, entries) in up.listings {
                tree.set_listing(&dir, entries);
            }
            for text in up.notices {
                self.events.push(EditorEvent::Notice(text));
            }
        }
        self.host_file_watch(now);
    }

    /// Keeps a watch on the open host file and asks about it when the watch
    /// fires; without one, asks every `DISK_POLL_MS`.
    fn host_file_watch(&mut self, now: f64) {
        let Some(path) = self.path.clone().filter(|_| self.diff.is_none()) else {
            self.file_watch = None;
            return;
        };
        if let Some(rx) = &self.file_watch_start {
            if let Ok((on, result)) = rx.try_recv() {
                self.file_watch_start = None;
                match result {
                    // What changed before the watch was set is not an event.
                    Ok(watch) if on == path => {
                        self.file_watch = Some((on, watch));
                        self.ask_host_disk();
                    }
                    Ok(_) => {}
                    Err(e) if e.code == infiniterm_core::file_source::Code::Unsupported => {
                        self.file_watch_unsupported = true;
                    }
                    Err(_) => {}
                }
            }
        }
        match &self.file_watch {
            Some((on, watch)) if *on == path => {
                let seen = watch.poll();
                if seen.closed {
                    // The link dropped: look now, and a new watch is set below.
                    self.file_watch = None;
                    self.ask_host_disk();
                } else if seen.changed {
                    self.ask_host_disk();
                }
            }
            // On another file than the open one (a load from the tree).
            _ => self.file_watch = None,
        }
        if self.file_watch.is_some() {
            return;
        }
        if now - self.last_host_poll >= DISK_POLL_MS {
            self.last_host_poll = now;
            self.ask_host_disk();
            if !self.file_watch_unsupported && self.file_watch_start.is_none() && !self.host_locked
            {
                let (tx, rx) = channel();
                self.file_watch_start = Some(rx);
                let source = self.source.clone();
                std::thread::spawn(move || {
                    let _ = tx.send((path.clone(), source.watch(&path)));
                });
            }
        }
    }

    /// Takes whatever the host answered since the last tick.
    fn take_host_answers(&mut self, now: f64) {
        if let Some(rx) = &self.host_picture {
            match rx.try_recv() {
                Ok((path, result)) => {
                    self.host_picture = None;
                    self.finish_picture(&path, result);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.host_picture = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some((rx, with_draft)) = &self.host_load {
            let with_draft = *with_draft;
            match rx.try_recv() {
                Ok(answer) => {
                    self.host_load = None;
                    self.finish_load(answer, with_draft, now);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.host_load = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.host_save {
            match rx.try_recv() {
                Ok(answer) => {
                    self.host_save = None;
                    self.finish_save(answer, now);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.host_save = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.git_ask {
            match rx.try_recv() {
                Ok(answer) => {
                    self.git_ask = None;
                    // Not for the file the card shows any more: asked again.
                    if self.path.as_deref() == Some(answer.path.as_str()) {
                        self.take_git_answer(answer);
                    } else {
                        self.refresh_git_head();
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.git_ask = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.host_disk {
            match rx.try_recv() {
                Ok(answer) => {
                    self.host_disk = None;
                    match (answer, self.path.clone()) {
                        (DiskAnswer::Changed { mtime, text }, Some(path)) => {
                            self.disk_stamp = mtime;
                            self.apply_disk_text(&path, text, now);
                        }
                        // The picture changed on the host: its new copy is
                        // drawn (a new path, so gpui's cache cannot serve
                        // the old one).
                        (DiskAnswer::Picture { cached, mtime }, Some(_)) => {
                            self.image = Some(cached.to_string_lossy().into_owned());
                            self.disk_stamp = mtime;
                            self.dirty = true;
                        }
                        // The text stays in the card; a save makes the file
                        // again, as a local one does. Said once: with no
                        // stamp left the next look finds nothing new.
                        (DiskAnswer::Gone, Some(path)) => {
                            self.disk_stamp = None;
                            self.events.push(EditorEvent::Notice(format!(
                                "{} was deleted on the host; saving writes it again",
                                infiniterm_core::paths::base_name(&path)
                            )));
                            self.dirty = true;
                        }
                        _ => {}
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.host_disk = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    /// The caret is about to leap: remember where it is.
    fn note_jump(&mut self) {
        self.jumps.record(self.buffer.cursor());
    }

    /// Ctrl+- (`forward` false) and Ctrl+Shift+-: back to where the caret
    /// last leapt from, and again forward.
    fn jump_history(&mut self, forward: bool) {
        let here = self.buffer.cursor();
        let to = if forward {
            self.jumps.forward(here)
        } else {
            self.jumps.back(here)
        };
        if let Some(to) = to {
            self.buffer.collapse_to_primary();
            self.buffer.set_cursor(to.min(self.buffer.len_chars()));
            self.centre_cursor();
            self.centre_pending = true;
        }
    }

    /// The functions, types and headings of the text, for Go to Symbol
    /// (`infiniterm_editor::symbols`); none for a language without a table.
    pub fn symbol_rows(&self) -> Vec<infiniterm_core::model::SymbolRow> {
        let Some(lang) = self.language else {
            return vec![];
        };
        infiniterm_editor::symbols::symbols(lang, &self.buffer.text())
            .into_iter()
            .map(|s| infiniterm_core::model::SymbolRow {
                name: s.name,
                kind: s.kind.to_string(),
                line: s.line,
                depth: s.depth,
            })
            .collect()
    }

    pub fn go_to_line(&mut self, line: usize) {
        self.note_jump();
        self.buffer.go_to_line(line);
        self.buffer.reveal_cursors();
        // Centre it: the cursor row halfway down the visible rows.
        self.centre_cursor();
        self.centre_pending = true;
        self.dirty = true;
    }

    fn centre_cursor(&mut self) {
        let target = self.buffer.line_of(self.buffer.cursor());
        self.scroll_line = target.saturating_sub(self.rows_visible / 2);
    }

    /// The paint's measure of the view; a pending `go_to_line` is centred
    /// against it once.
    fn set_rows_visible(&mut self, rows: usize) {
        self.rows_visible = rows;
        if std::mem::take(&mut self.centre_pending) {
            self.centre_cursor();
        }
    }

    /// A palette-only transform (Batch 1, 2026-09-24): runs the pure
    /// function on the selection, or the whole document when there is
    /// none, and puts the result back with the same range selected so the
    /// next transform can chain onto it. A no-op change (already sorted,
    /// already upper case) still records an undo step the way replacing a
    /// selection with itself would; harmless, and simpler than detecting it.
    pub fn apply_transform(&mut self, t: infiniterm_core::model::TextTransform, now: f64) {
        if self.read_only {
            return;
        }
        use infiniterm_core::model::TextTransform;
        use infiniterm_editor::buffer::INDENT;
        use infiniterm_editor::transforms as tf;
        let width = INDENT.chars().count();
        let f: fn(&str) -> String = match t {
            TextTransform::Upper => tf::to_upper,
            TextTransform::Lower => tf::to_lower,
            TextTransform::Title => tf::to_title_case,
            TextTransform::Snake => tf::to_snake_case,
            TextTransform::Kebab => tf::to_kebab_case,
            TextTransform::Camel => tf::to_camel_case,
            TextTransform::SortLines => tf::sort_lines,
            TextTransform::UniqueLines => tf::unique_lines,
            TextTransform::ReverseLines => tf::reverse_lines,
            TextTransform::TrimTrailingWhitespace => tf::trim_trailing_whitespace,
            TextTransform::RemoveBlankLines => tf::remove_blank_lines,
            TextTransform::StripLineNumbers => tf::strip_line_numbers,
            TextTransform::IndentTabsToSpaces => {
                return self.replace_transform_range(|s| tf::indent_tabs_to_spaces(s, width), now)
            }
            TextTransform::IndentSpacesToTabs => {
                return self.replace_transform_range(|s| tf::indent_spaces_to_tabs(s, width), now)
            }
        };
        self.replace_transform_range(f, now);
    }

    /// `editor.selection.expand` (#778): the selection grows to the syntax
    /// node around it (`syntax_select`), the one it grew from remembered for
    /// shrink. One cursor: the others are dropped, as a search jump does.
    pub fn expand_selection(&mut self) {
        let Some(lang) = self.language else { return };
        let cursor = self.buffer.cursor();
        let anchor = self.buffer.anchor();
        let sel = self.buffer.selection().unwrap_or(cursor..cursor);
        if self.syntax_grown.as_ref() != Some(&sel) {
            self.syntax_steps.clear();
        }
        let text = self.buffer.text();
        let Some(grown) = infiniterm_editor::syntax_select::expand(lang, &text, sel) else {
            return;
        };
        self.syntax_steps.push((anchor, cursor));
        self.buffer.collapse_to_primary();
        self.buffer.select_range(grown.clone());
        self.syntax_grown = Some(grown);
        self.dirty = true;
    }

    /// `editor.selection.shrink` (#778): back one expand, while the
    /// selection is still what the last expand made.
    pub fn shrink_selection(&mut self) {
        if self.buffer.selection() != self.syntax_grown {
            self.syntax_steps.clear();
            return;
        }
        let Some((anchor, cursor)) = self.syntax_steps.pop() else {
            return;
        };
        match anchor {
            Some(a) => self.buffer.select_range(a..cursor),
            None => self.buffer.set_cursor(cursor),
        }
        self.syntax_grown = self.buffer.selection();
        self.dirty = true;
    }

    /// `editor.toggleComment` (#697): the lines under every cursor, in the
    /// language's style; a file with no language gets `//`.
    pub fn toggle_comment(&mut self, now: f64) {
        if self.read_only {
            return;
        }
        let style = self
            .language
            .map_or(CommentStyle::Line("//"), Language::comment_style);
        self.buffer.toggle_comment(style, now);
        self.now_dirty(now);
    }

    fn replace_transform_range(&mut self, f: impl FnOnce(&str) -> String, now: f64) {
        let r = self
            .buffer
            .selection()
            .unwrap_or(0..self.buffer.len_chars());
        let text = self.buffer.slice(r.clone());
        let new = f(&text);
        self.buffer.replace_range(r.clone(), &new, now);
        self.buffer
            .select_range(r.start..r.start + new.chars().count());
        self.now_dirty(now);
    }

    pub fn open_search(&mut self, replacing: bool) {
        let mut s = self.search.take().unwrap_or_default();
        // The selection seeds the query, as every editor's find does. One
        // that spans lines is not a query but the place to look: replace in
        // selection, as VS Code does.
        match self.buffer.selected_text() {
            Some(sel) if !sel.contains('\n') => s.query = sel,
            Some(_) => s.scope = self.buffer.selection().map(|r| (r.start, r.end)),
            None => {}
        }
        self.find_note = None;
        s.replacing = s.replacing || replacing;
        self.query = Field::open(&s.query, !s.query.is_empty());
        self.replacement = Field::open(&s.replacement, false);
        s.refresh(&self.buffer.text(), self.buffer.cursor());
        self.search = Some(s);
        self.focus = if replacing {
            Focus::Replace
        } else {
            Focus::Query
        };
        self.dirty = true;
    }

    /// A find-panel switch (a button, the palette or the keymap). It opens
    /// the panel when it is closed. In-selection takes the buffer's selection
    /// as the place to look and, pressed again, lets go of it.
    pub fn toggle_find(&mut self, t: FindToggle) {
        if self.search.is_none() {
            self.open_search(false);
        }
        let selection = self.buffer.selection().map(|r| (r.start, r.end));
        if let Some(s) = self.search.as_mut() {
            match t {
                FindToggle::Regex => s.regex = !s.regex,
                FindToggle::MatchCase => s.match_case = !s.match_case,
                FindToggle::WholeWord => s.whole_word = !s.whole_word,
                FindToggle::InSelection => {
                    s.scope = if s.scope.is_some() { None } else { selection };
                }
            }
        }
        self.find_note = None;
        self.refresh_search();
        self.dirty = true;
    }

    fn close_search(&mut self) {
        self.find_note = None;
        self.search = None;
        self.focus = Focus::Buffer;
        self.dirty = true;
    }

    fn refresh_search(&mut self) {
        if let Some(s) = self.search.as_mut() {
            s.query = self.query.text.clone();
            s.replacement = self.replacement.text.clone();
            s.refresh(&self.buffer.text(), self.buffer.cursor());
        }
    }

    /// Puts the caret on the current match and shows it.
    fn show_match(&mut self) {
        if let Some((a, b)) = self.search.as_ref().and_then(|s| s.current_range()) {
            // Jumping to a match is a reset, the same as `go_to_line`.
            self.note_jump();
            self.buffer.collapse_to_primary();
            self.buffer.select_range(a..b);
            self.buffer.reveal_cursors();
            self.ensure_cursor_visible();
        }
    }

    fn ensure_cursor_visible(&mut self) {
        let line = self.buffer.line_of(self.buffer.cursor());
        if line < self.scroll_line {
            self.scroll_line = line;
        } else {
            // The first line that still lets the cursor's line fit, found
            // by walking BACK from the cursor's line summing the rows
            // wrapped lines take: a walk of at most one screen. Walking
            // forward from `scroll_line` and re-summing each step was
            // quadratic, and Cmd+End in a long file hung for it.
            let cols = self.cols_visible(self.world);
            let mut rows = self.rows_of(line, cols);
            let mut first = line;
            while first > self.scroll_line {
                let above = self.rows_of(first - 1, cols);
                if rows + above > self.rows_visible {
                    break;
                }
                rows += above;
                first -= 1;
            }
            if first > self.scroll_line {
                self.scroll_line = first;
            }
        }
        // Horizontal: the cursor's column, when lines do not wrap.
        if !self.wrap {
            let col = self.buffer.col_of(self.buffer.cursor()) as f64 * self.metrics.cell_w;
            let width = self.cols_visible(self.world) as f64 * self.metrics.cell_w;
            if col < self.scroll_x {
                self.scroll_x = col;
            } else if col > self.scroll_x + width - self.metrics.cell_w {
                self.scroll_x = col - width + self.metrics.cell_w * CURSOR_SCROLL_MARGIN_COLS;
            }
        }
        self.dirty = true;
    }

    /// Cmd+K's three states: tree hidden -> shown and focused -> (from the
    /// buffer) focused again -> (from the tree) hidden. `root` is the
    /// card's, defaulting to its directory. Returns whether the tree shows.
    pub fn toggle_tree(&mut self, root: &str) -> bool {
        let shown = match self.tree.as_mut() {
            Some(t) => {
                t.root = root.to_string();
                if self.tree_focused {
                    self.tree = None;
                    self.tree_focused = false;
                    false
                } else {
                    self.tree_focused = true;
                    true
                }
            }
            None => {
                let mut t = Tree::new(root);
                let dirs = host_dirs(&mut self.dirs, &self.source);
                t.ensure_root(&mut |d| dirs.list(d));
                self.tree = Some(t);
                self.tree_focused = true;
                true
            }
        };
        self.focus = if shown { Focus::Tree } else { Focus::Buffer };
        self.dirty = true;
        shown
    }

    /// The tree is on because the card says so (`ift <dir>`, a restore).
    /// Alt+Z (#798): flips this tab's wrap and remembers it over the
    /// setting. A diff card keeps its own layout. Unwrapped, the horizontal
    /// scroll starts at the left edge again.
    pub fn toggle_wrap(&mut self) {
        if self.diff.is_some() {
            return;
        }
        let wrap = !self.wrap;
        self.wrap_override = Some(wrap);
        self.wrap = wrap;
        self.scroll_x = 0.;
        self.dirty = true;
    }

    pub fn show_tree(&mut self, root: &str) {
        if self.tree.is_none() {
            let mut t = Tree::new(root);
            let dirs = host_dirs(&mut self.dirs, &self.source);
            t.ensure_root(&mut |d| dirs.list(d));
            self.tree = Some(t);
            self.tree_focused = self.path.is_none();
            self.focus = if self.tree_focused {
                Focus::Tree
            } else {
                Focus::Buffer
            };
            self.dirty = true;
        }
    }

    /// A file picked in the tree. Into this card when its buffer is clean;
    /// a dirty buffer is left alone and the file opens beside, because
    /// replacing text you have not saved is the one thing a tree click
    /// must not do.
    /// Enter on a file in the tree: always a tab (Ekin's rule), never a
    /// swap of this buffer, so nothing unsaved is ever in the way.
    /// `keep_tree`: a click keeps the keys in the tree (the arrows walk on
    /// from the row); Enter and the menu hand them to the opened file.
    fn open_from_tree(&mut self, path: String, _now: f64, keep_tree: bool) -> BodyAction {
        // A diff has one body and no tabs: the file's diff replaces the one on show.
        if self.diff.is_some() {
            return self.diff_open(&path);
        }
        if !keep_tree {
            self.tree_focused = false;
            self.focus = Focus::Buffer;
        }
        self.events.push(EditorEvent::OpenTab(path));
        BodyAction::None
    }

    /// Cmd+Alt+Arrow inside the card: between the text and the tree, in
    /// the direction the tree lies (left of the text, or above it). True
    /// when the focus moved; false at the card's edge, where the same key
    /// moves to the next CARD, the app's own rule one level down. Ekin's
    /// ask: one fewer key to remember than a chord for the tree.
    pub fn move_focus_within(&mut self, dir: infiniterm_core::navigate::Direction) -> bool {
        use infiniterm_core::navigate::Direction;
        if self.tree.is_none() {
            return false;
        }
        let toward_tree = match (self.sidebar_top, dir) {
            (false, Direction::Left) | (true, Direction::Up) => true,
            (false, Direction::Right) | (true, Direction::Down) => false,
            _ => return false,
        };
        match (toward_tree, self.tree_focused) {
            (true, false) => {
                self.tree_focused = true;
                self.focus = Focus::Tree;
            }
            (false, true) => {
                self.tree_focused = false;
                self.focus = Focus::Buffer;
            }
            _ => return false,
        }
        self.dirty = true;
        true
    }

    /// The tree moves to the tab that becomes active (`editor_tabs.rs`):
    /// taken from the one that was, with whether it had the focus.
    pub fn take_tree(&mut self) -> Option<(Tree, bool, f64, bool)> {
        let tree = self.tree.take()?;
        let focused = self.tree_focused;
        self.tree_focused = false;
        if self.focus == Focus::Tree {
            self.focus = Focus::Buffer;
        }
        self.dirty = true;
        Some((tree, focused, self.sidebar_w, self.sidebar_top))
    }

    pub fn put_tree(&mut self, tree: Tree, focused: bool, sidebar_w: f64, sidebar_top: bool) {
        // The folders it already shows are listed, not loading again; this
        // tab's own watches follow from its next tick.
        host_dirs(&mut self.dirs, &self.source).adopt(&tree.shown_dirs());
        self.tree = Some(tree);
        self.tree_focused = focused;
        self.sidebar_w = sidebar_w;
        self.sidebar_top = sidebar_top;
        if focused {
            self.focus = Focus::Tree;
        }
        self.dirty = true;
    }

    /// What a keybinding's `when` can ask of this editor (#269).
    pub fn context_flags(&self) -> infiniterm_core::model::UiContext {
        infiniterm_core::model::UiContext {
            suggest_widget_visible: self.completion.is_some(),
            find_widget_visible: self.search.is_some(),
            editor_has_selection: self.buffer.selection().is_some(),
            ..Default::default()
        }
    }

    /// Whether a single Escape still has something to close or drop: the
    /// completion popup, the find panel, extra cursors, a selection. While it
    /// does, Escape does that and the card stays locked; when it does not,
    /// Escape unlocks the card (`input.rs`), like closing a popup with Esc
    /// and leaving with the next one in any editor (#265).
    pub fn escape_has_work(&self) -> bool {
        self.completion.is_some()
            || self.search.is_some()
            || self.buffer.cursor_count() > 1
            || self.buffer.selection().is_some()
            // The tree has the keys: Escape hands them back to the text
            // first, and the next one leaves (#776).
            || (self.tree.is_some() && self.focus == Focus::Tree)
    }

    /// The coordinate across the divider: x for a tree beside the text, y for
    /// one above it.
    fn across(&self, local: Point) -> f64 {
        if self.sidebar_top {
            local.y
        } else {
            local.x
        }
    }

    /// Whether a point is on the line between the tree and the text.
    pub fn on_divider(&self, local: Point) -> bool {
        self.tree.is_some() && (self.across(local) - self.sidebar_w).abs() <= DIVIDER_GRAB
    }

    /// The tree row under a point of the body (below any strip), or `None` off
    /// the tree, on its divider or past its last row.
    pub fn tree_row_at(&self, local: Point) -> Option<usize> {
        let tree = self.tree.as_ref()?;
        if self.across(local) >= self.sidebar_w - DIVIDER_GRAB {
            return None;
        }
        let row = ((local.y - PAD_Y) / self.line_h()).floor() - self.tree_head_rows() as f64;
        if row < 0. {
            return None;
        }
        let index = row as usize + tree.scroll;
        (index < tree.rows().len()).then_some(index)
    }

    /// Rows above the tree's first: the changed-files list has a heading.
    fn tree_head_rows(&self) -> usize {
        usize::from(self.diff.is_some()) + usize::from(self.tree_status().is_some())
    }

    /// A host folder's one line of text over the rows: "Loading from the
    /// host..." until the root is listed, or why it could not be.
    fn tree_status(&self) -> Option<String> {
        let tree = self.tree.as_ref()?;
        if self.diff.is_some() {
            return None;
        }
        self.dirs.as_ref()?.status(&tree.root).map(|s| s.text())
    }

    /// Lights a tree row (the one a menu is open on) or clears it.
    pub fn set_menu_row(&mut self, row: Option<usize>) {
        if self.menu_row != row {
            self.menu_row = row;
            self.dirty = true;
        }
    }

    /// The entry a tree menu command acts on: the row the menu was opened on,
    /// else the tree's cursor row.
    pub fn menu_entry(&self) -> Option<infiniterm_editor::explorer::Entry> {
        let tree = self.tree.as_ref()?;
        tree.rows()
            .get(self.menu_row.unwrap_or(tree.cursor))
            .map(|r| r.entry.clone())
    }

    /// The tree's root folder, for a relative path.
    pub fn tree_root(&self) -> Option<&str> {
        self.tree.as_ref().map(|t| t.root.as_str())
    }

    /// The menu's Open: a file in a tab, a folder opened or closed.
    pub fn tree_open_entry(&mut self) {
        let Some(entry) = self.menu_entry() else {
            return;
        };
        if entry.is_dir {
            let index = self.menu_row.or(self.tree.as_ref().map(|t| t.cursor));
            if let (Some(i), Some(tree)) = (index, self.tree.as_mut()) {
                let dirs = host_dirs(&mut self.dirs, &self.source);
                tree.toggle(i, &mut |d| dirs.list(d));
                self.dirty = true;
            }
        } else {
            self.open_from_tree(entry.path, crate::now_ms(), false);
        }
    }

    /// The cursor for the divider while it is under the pointer or held.
    pub fn divider_cursor(&self) -> Option<gpui::CursorStyle> {
        let held = self.divider_hover || self.divider_drag;
        let style = if self.sidebar_top {
            gpui::CursorStyle::ResizeUpDown
        } else {
            gpui::CursorStyle::ResizeLeftRight
        };
        held.then_some(style)
    }

    fn blink_on(&self, now: f64) -> bool {
        !self.blink || (((now - self.blink_epoch) / BLINK_MS) as u64).is_multiple_of(2)
    }

    // ----- geometry -----

    fn gutter_w(&self) -> f64 {
        if let Some(d) = &self.diff {
            return d.gutter_w(self.metrics.cell_w);
        }
        let digits = self
            .buffer
            .line_count()
            .max(1)
            .to_string()
            .len()
            .max(MIN_GUTTER_DIGITS);
        digits as f64 * self.metrics.cell_w + GUTTER_EXTRA_PAD_PX
    }

    fn panel_h(&self) -> f64 {
        match &self.search {
            None => 0.,
            Some(s) => {
                self.line_h()
                    * if s.replacing {
                        SEARCH_PANEL_ROWS_REPLACE
                    } else {
                        SEARCH_PANEL_ROWS_FIND
                    }
            }
        }
    }

    /// The text area's origin and size in world px, inside the card.
    fn text_area(&self, world: Size) -> (Point, Size) {
        let (mut x, mut y, mut w, mut h) = (0., 0., world.w, world.h);
        if self.tree.is_some() {
            if self.sidebar_top {
                y += self.sidebar_w;
                h -= self.sidebar_w;
            } else {
                x += self.sidebar_w;
                w -= self.sidebar_w;
            }
        }
        y += self.panel_h();
        h -= self.panel_h();
        if self.image.is_none() {
            h -= self.status_h();
        }
        (Point { x, y }, Size { w, h })
    }

    fn status_h(&self) -> f64 {
        self.status_font_px * self.metrics.line_height * STATUS_HEIGHT_LINES
    }

    /// The facts the status bar reports (`infiniterm_editor::status`).
    fn status(&self) -> infiniterm_editor::status::Status {
        let cursor = self.buffer.cursor();
        let selected = self
            .buffer
            .all_selections()
            .iter()
            .filter_map(|(c, a)| a.map(|a| a.abs_diff(*c)))
            .sum();
        infiniterm_editor::status::Status {
            path: self.path.clone(),
            // A diff's buffer line is not the file's: say the file's.
            line: self
                .diff_status_line()
                .unwrap_or(self.buffer.line_of(cursor) + 1),
            col: self.buffer.col_of(cursor) + 1,
            language: self.language,
            selected,
            cursors: self.buffer.cursor_count(),
            indent: infiniterm_editor::status::Indent::Spaces2,
            crlf: self.crlf,
            read_only: self.read_only,
        }
    }

    /// The bar as one line of `cols` monospace cells: the path on the left,
    /// the fields on the right, the path cut from its front with an ellipsis
    /// when both do not fit. One line so a selection is a range of columns.
    fn status_line(&self, cols: usize) -> Vec<char> {
        let s = self.status();
        let home = std::env::var("HOME").unwrap_or_default();
        let left: Vec<char> = infiniterm_editor::status::left(&s, home.trim_end_matches('/'))
            .chars()
            .collect();
        let right: Vec<char> = infiniterm_editor::status::right(&s)
            .join(STATUS_FIELD_GAP)
            .chars()
            .collect();
        let room = cols.saturating_sub(right.len() + STATUS_FIELD_GAP.len());
        let left: Vec<char> = if left.len() > room {
            let keep = room.saturating_sub(1);
            std::iter::once('…')
                .chain(left[left.len() - keep..].iter().copied())
                .take(room)
                .collect()
        } else {
            left
        };
        let mut line = left;
        let pad = cols.saturating_sub(line.len() + right.len());
        line.extend(std::iter::repeat_n(' ', pad));
        line.extend(right);
        line
    }

    fn status_cols(&self, world: Size) -> usize {
        let (_, size) = self.text_area(world);
        ((size.w - PAD_X * 2.) / self.status_cell_w).floor().max(0.) as usize
    }

    /// The column of the bar under `local`, or `None` when it is not on the bar.
    fn status_col_at(&self, local: Point, world: Size) -> Option<usize> {
        if self.image.is_some() {
            return None;
        }
        let (o, size) = self.text_area(world);
        let top = o.y + size.h;
        if local.y < top || local.y > top + self.status_h() || local.x < o.x {
            return None;
        }
        Some(
            ((local.x - o.x - PAD_X) / self.status_cell_w)
                .floor()
                .max(0.) as usize,
        )
    }

    /// The selected text of the bar, trimmed, when there is any.
    fn status_selection(&self) -> Option<String> {
        let (a, b) = self.status_sel?;
        let (a, b) = (a.min(b), a.max(b));
        let line = self.status_line(self.status_cols(self.world));
        let text: String = line.get(a..b.min(line.len()))?.iter().collect();
        let text = text.trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    /// The completion popup under the caret (above it when there is no
    /// room), with the selected item's description in a last row.
    fn paint_completion(
        &self,
        area: Bounds<Pixels>,
        scale: f64,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (Some(popup), Some(caret)) = (self.completion.as_ref(), self.painted_caret) else {
            return;
        };
        let font_size = crate::glyph_size::zoomed(self.metrics.font_px, scale, window);
        let line_h = px((self.line_h() * scale) as f32);
        let cell_w = px((self.metrics.cell_w * scale) as f32);
        let base = self.metrics.font();
        let fg = hex(&self.colors.foreground);
        let dim = hex(&self.colors.gutter);
        let items = &popup.offer.items;
        let rows = items.len().min(COMPLETION_ROWS);
        let first = (popup.selected + 1).saturating_sub(rows);
        let want = items
            .iter()
            .map(|c| c.label.chars().count() + 2 + c.detail.chars().count().min(24))
            .max()
            .unwrap_or(0)
            + 2;
        let cols = want.clamp(COMPLETION_MIN_COLS, COMPLETION_MAX_COLS);
        let width = cell_w * cols as f32;
        let selected = &items[popup.selected.min(items.len() - 1)];
        let has_doc = !selected.doc.is_empty();
        let height = line_h * (rows + usize::from(has_doc)) as f32;
        // Left edge at the start of the text being replaced.
        let mut x = caret.origin.x - cell_w * popup.offer.typed as f32;
        let right = area.origin.x + area.size.width;
        if x + width > right {
            x = right - width;
        }
        x = x.max(area.origin.x);
        let mut y = caret.origin.y + line_h;
        if y + height > area.origin.y + area.size.height {
            y = (caret.origin.y - height).max(area.origin.y);
        }
        let panel = Bounds::new(point(x, y), size(width, height));
        window.paint_quad(fill(panel, hex(&self.colors.background)));
        window.paint_quad(
            outline(
                panel,
                crate::chrome::with_alpha(dim, 0.6),
                gpui::BorderStyle::Solid,
            )
            .border_widths(px(crate::chrome::HAIRLINE_PX as f32)),
        );
        let pad = cell_w;
        let text_cols = cols.saturating_sub(2);
        for (i, item) in items.iter().enumerate().skip(first).take(rows) {
            let row_y = y + line_h * (i - first) as f32;
            if i == popup.selected {
                window.paint_quad(fill(
                    Bounds::new(point(x, row_y), size(width, line_h)),
                    crate::chrome::with_alpha(
                        hex(&self.colors.selection),
                        COMPLETION_SELECTED_ALPHA,
                    ),
                ));
            }
            let label = crate::text::shape(window, &item.label, font_size, &base, fg);
            let _ = label.paint(point(x + pad, row_y), line_h, window, cx);
            let room = text_cols.saturating_sub(item.label.chars().count() + 2);
            let detail: String = item.detail.chars().take(room.min(24)).collect();
            if !detail.is_empty() {
                let d = crate::text::shape(window, &detail, font_size, &base, dim);
                let at = x + pad + cell_w * (item.label.chars().count() + 2) as f32;
                let _ = d.paint(point(at, row_y), line_h, window, cx);
            }
        }
        if has_doc {
            let row_y = y + line_h * rows as f32;
            let text = if selected.doc.chars().count() > text_cols {
                let cut: String = selected
                    .doc
                    .chars()
                    .take(text_cols.saturating_sub(1))
                    .collect();
                format!("{}…", cut.trim_end())
            } else {
                selected.doc.clone()
            };
            let d = crate::text::shape(window, &text, font_size, &base, dim);
            let _ = d.paint(point(x + pad, row_y), line_h, window, cx);
        }
    }

    fn paint_status(&self, bounds: Bounds<Pixels>, scale: f64, window: &mut Window, _cx: &mut App) {
        let s = |v: f64| px((v * scale) as f32);
        let (o, area) = self.text_area(self.world);
        let bar = Bounds::new(
            point(bounds.origin.x + s(o.x), bounds.origin.y + s(o.y + area.h)),
            size(s(area.w), s(self.status_h())),
        );
        // A hairline over it in the gutter's colour: the bar is chrome, not text.
        window.paint_quad(fill(
            Bounds::new(
                bar.origin,
                size(
                    bar.size.width,
                    px((scale as f32).max(crate::chrome::HAIRLINE_PX as f32)),
                ),
            ),
            hex(&self.colors.gutter).opacity(0.35),
        ));
        let line = self.status_line(self.status_cols(self.world));
        let text: String = line.iter().collect();
        let font_size = crate::glyph_size::zoomed(self.status_font_px, scale, window);
        let line_h = px((self.status_font_px * self.metrics.line_height * scale) as f32);
        let cell_w = s(self.status_cell_w);
        let x0 = bar.origin.x + s(PAD_X);
        let y0 = bar.origin.y + (bar.size.height - line_h) / 2.;
        if let Some((a, b)) = self.status_sel {
            let (a, b) = (a.min(b), a.max(b).min(line.len()));
            if b > a {
                window.paint_quad(fill(
                    Bounds::new(
                        point(x0 + cell_w * a as f32, y0),
                        size(cell_w * (b - a) as f32, line_h),
                    ),
                    hex(&self.colors.selection),
                ));
            }
        }
        let run = TextRun {
            len: text.len(),
            font: self.status_font.clone(),
            color: hex(&self.colors.gutter),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let slots = fixed_cell_slots(&text);
        let shaped =
            window
                .text_system()
                .shape_line(SharedString::from(text), font_size, &[run], None);
        // A system UI font is proportional, while this bar deliberately
        // lays out in selectable cells. Shape once, then anchor each
        // character in its own cell as the terminal painter does.
        let mut first_x: Vec<Option<Pixels>> = vec![None; line.len()];
        let padding_top = (line_h - shaped.ascent - shaped.descent) / 2.;
        let baseline = y0 + padding_top + shaped.ascent;
        for run in &shaped.runs {
            for glyph in &run.glyphs {
                let Some(&slot) = slots.get(glyph.index) else {
                    continue;
                };
                let anchor = *first_x[slot].get_or_insert(glyph.position.x);
                let at = point(
                    x0 + cell_w * slot as f32 + (glyph.position.x - anchor),
                    baseline + glyph.position.y,
                );
                let _ = if glyph.is_emoji {
                    window.paint_emoji(at, run.font_id, glyph.id, font_size)
                } else {
                    window.paint_glyph(
                        at,
                        run.font_id,
                        glyph.id,
                        font_size,
                        hex(&self.colors.gutter),
                    )
                };
            }
        }
    }

    fn cols_visible(&self, world: Size) -> usize {
        let (_, size) = self.text_area(world);
        (((size.w - PAD_X * 2. - self.gutter_w()) / self.metrics.cell_w).floor()).max(1.) as usize
    }

    /// The rows on screen from `scroll_line`: one per line, or several when
    /// a prose line wraps at `cols`.
    fn visual_rows(&self, cols: usize, max_rows: usize) -> Vec<VRow> {
        let mut out = vec![];
        let count = self.buffer.line_count();
        let mut line = self.scroll_line.min(count.saturating_sub(1));
        while line < count && out.len() < max_rows {
            if self.buffer.is_line_hidden(line) {
                line += 1;
                continue;
            }
            if self.wrap {
                for (a, b) in wrap_line(&self.buffer.line(line), cols) {
                    if out.len() >= max_rows {
                        break;
                    }
                    out.push(VRow { line, a, b });
                }
            } else {
                let len = self.buffer.line(line).chars().count();
                out.push(VRow { line, a: 0, b: len });
            }
            line += 1;
        }
        out
    }

    /// How many visual rows `line` takes.
    fn rows_of(&self, line: usize, cols: usize) -> usize {
        if self.wrap {
            wrap_line(&self.buffer.line(line), cols).len()
        } else {
            1
        }
    }

    /// Up and down by VISUAL row: on a wrapped line the caret moves to the
    /// row above or below within the line, and only past the line's first
    /// or last row to the neighbouring line, which is how every wrapping
    /// editor behaves. Ekin: "it treats multiline wrapped text as a single
    /// line". Unwrapped, this is the buffer's own move. The column aimed
    /// at is kept across rows (`visual_goal`) the way the buffer keeps it
    /// across lines, and forgotten when anything else moves the caret.
    fn move_visual(&mut self, delta: i64, select: bool) {
        if !self.wrap {
            // Multi-cursor (Batch 2, 2026-09-25): every cursor moves, not
            // only the primary. The wrapped path below stays primary-only
            // for now — `visual_goal` is keyed to one cursor and `wrap` is
            // off by default, so this covers the common case.
            self.buffer.for_each_cursor(|b| {
                if delta < 0 {
                    b.move_up(select);
                } else {
                    b.move_down(select);
                }
            });
            return;
        }
        let cols = self.cols_visible(self.world);
        let cursor = self.buffer.cursor();
        let line = self.buffer.line_of(cursor);
        let col = self.buffer.col_of(cursor);
        let rows = wrap_line(&self.buffer.line(line), cols);
        // The row the caret is on: the one whose range holds the column,
        // the last row taking the column at the line's very end.
        let r = rows
            .iter()
            .position(|(a, b)| col >= *a && col < *b)
            .unwrap_or(rows.len() - 1);
        let goal = match self.visual_goal {
            Some((at, g)) if at == cursor => g,
            _ => col - rows[r].0,
        };
        let (target_line, target_row) = if delta < 0 {
            if r > 0 {
                (line, r - 1)
            } else if line == 0 {
                self.place_visual(0, select, goal);
                return;
            } else {
                let prev = wrap_line(&self.buffer.line(line - 1), cols);
                (line - 1, prev.len() - 1)
            }
        } else if r + 1 < rows.len() {
            (line, r + 1)
        } else if line + 1 >= self.buffer.line_count() {
            self.place_visual(self.buffer.len_chars(), select, goal);
            return;
        } else {
            (line + 1, 0)
        };
        let target = wrap_line(&self.buffer.line(target_line), cols)[target_row];
        let len = target.1 - target.0;
        let idx = self.buffer.line_start(target_line) + target.0 + goal.min(len);
        self.place_visual(idx, select, goal);
    }

    fn place_visual(&mut self, idx: usize, select: bool, goal: usize) {
        if select {
            self.buffer.select_to(idx);
        } else {
            self.buffer.set_cursor(idx);
        }
        self.visual_goal = Some((self.buffer.cursor(), goal));
    }

    /// The char index under a point in the text area.
    fn index_at(&self, local: Point, world: Size) -> usize {
        let (origin, _) = self.text_area(world);
        let x = local.x - origin.x - PAD_X - self.gutter_w() + self.scroll_x;
        let y = local.y - origin.y - PAD_Y;
        let row = (y / self.line_h()).floor().max(0.) as usize;
        let cols = self.cols_visible(world);
        let rows = self.visual_rows(cols, row + 1);
        let Some(vrow) = rows.get(row).or(rows.last()) else {
            return 0;
        };
        let col = ((x / self.metrics.cell_w) + 0.5).floor().max(0.) as usize;
        let len = vrow.b - vrow.a;
        self.buffer.line_start(vrow.line) + vrow.a + col.min(len)
    }

    /// The picture, fitted to the pane and centred. Its natural size is
    /// its pixels at the window's scale, times the zoom, so a screenshot
    /// at 100% is pixel for pixel and zooming out shrinks it with the
    /// card; a pane smaller than that shrinks it further, aspect kept.
    fn paint_image(
        &mut self,
        path: &str,
        area: Bounds<Pixels>,
        scale: f64,
        window: &mut Window,
        cx: &mut App,
    ) {
        let source = Resource::Path(std::path::Path::new(path).into());
        if self.image_stale {
            self.image_stale = false;
            cx.remove_asset::<ImageAssetLoader>(&source);
        }
        let pad = px((PAD_X * scale) as f32);
        let font_size = crate::glyph_size::zoomed(self.metrics.font_px, scale, window);
        let line_h = px((self.line_h() * scale) as f32);
        let say = |text: &str, window: &mut Window, cx: &mut App| {
            let run = TextRun {
                len: text.len(),
                font: self.metrics.font(),
                color: hex(&self.colors.gutter),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window.text_system().shape_line(
                SharedString::from(text.to_string()),
                font_size,
                &[run],
                None,
            );
            let _ = line.paint(
                point(
                    area.origin.x + pad,
                    area.origin.y + px((PAD_Y * scale) as f32),
                ),
                line_h,
                window,
                cx,
            );
        };
        let image = match window.use_asset::<ImageAssetLoader>(&source, cx) {
            None => return, // decoding; gpui redraws the view when it lands
            Some(Err(e)) => {
                say(&format!("could not show this picture: {e}"), window, cx);
                return;
            }
            Some(Ok(image)) => image,
        };
        let natural = image.size(0);
        let device_scale = window.scale_factor() as f64;
        let (w, h) = (
            natural.width.0 as f64 / device_scale * scale,
            natural.height.0 as f64 / device_scale * scale,
        );
        if w <= 0. || h <= 0. {
            return;
        }
        let fit_w = (f32::from(area.size.width) as f64 - 2. * PAD_X * scale).max(1.);
        let fit_h = (f32::from(area.size.height) as f64 - 2. * PAD_Y * scale).max(1.);
        let shrink = (fit_w / w).min(fit_h / h).min(1.);
        let (w, h) = (w * shrink, h * shrink);
        let rect = Bounds::new(
            point(
                area.origin.x + px(((f32::from(area.size.width) as f64 - w) / 2.) as f32),
                area.origin.y + px(((f32::from(area.size.height) as f64 - h) / 2.) as f32),
            ),
            size(px(w as f32), px(h as f32)),
        );
        if let Err(e) = window.paint_image(rect, Corners::default(), image, 0, false) {
            say(&format!("could not show this picture: {e}"), window, cx);
        }
    }

    // ----- keys -----

    /// Recomputes the completion popup from the text before the caret.
    /// Only for one plain caret in the text; the selected row stays on the
    /// same item while the list narrows around it.
    /// What the language server offers at the caret, starting it and syncing
    /// the text as needed. Everything here is a no-op with `editor.lsp.enabled`
    /// off, for a file on a host, or for a language with no server.
    fn lsp_offer(&mut self, text: &str, cursor: usize) -> LspAnswer {
        use infiniterm_editor::lsp;
        let Some(lang) = self.language else {
            return LspAnswer::None;
        };
        let name = lang.badge();
        let command = self
            .lsp_servers
            .get(name)
            .cloned()
            .or_else(|| lsp::default_server(name).map(String::from));
        let Some(command) = command else {
            return LspAnswer::None;
        };
        let (Some(path), true) = (self.path.clone(), self.source.is_local()) else {
            return LspAnswer::None;
        };
        if !self.lsp_enabled {
            self.lsp_hint(name, &command, &path);
            return LspAnswer::None;
        }
        if self.read_only || self.lsp_failed {
            return LspAnswer::None;
        }
        if self.lsp.as_ref().is_some_and(|s| s.client.is_dead()) {
            self.lsp = None;
            self.lsp_failed = true;
            self.events
                .push(EditorEvent::Notice("the language server stopped".into()));
            return LspAnswer::None;
        }
        if self.lsp.is_none() {
            match lsp::client_for(name, &lsp::project_root(&path), &command) {
                Ok(client) => {
                    self.lsp = Some(LspState {
                        client,
                        uri: lsp::file_uri(&path),
                        synced: None,
                        request: None,
                        items: None,
                    });
                }
                Err(why) => {
                    self.lsp_failed = true;
                    self.events
                        .push(EditorEvent::Notice(format!("language server: {why}")));
                    return LspAnswer::None;
                }
            }
        }
        let version = self.buffer.version;
        let line = self.buffer.line_of(cursor);
        let col = lsp::utf16_col(&self.buffer.line(line), self.buffer.col_of(cursor));
        let Some(st) = self.lsp.as_mut() else {
            return LspAnswer::None;
        };
        if st.synced != Some(version) {
            st.client.sync(&st.uri, name, version, text);
            st.synced = Some(version);
        }
        if let Some((v, c, items)) = &st.items {
            if (*v, *c) == (version, cursor) {
                return match lsp_popup(items, text, cursor) {
                    Some(offer) => LspAnswer::Offer(offer),
                    None => LspAnswer::None,
                };
            }
        }
        if st
            .request
            .is_none_or(|r| (r.version, r.cursor) != (version, cursor))
        {
            let id = st.client.request_completion(&st.uri, line, col);
            st.request = Some(LspRequest {
                id,
                version,
                cursor,
            });
        }
        LspAnswer::Waiting
    }

    /// Takes the server's answer when it has come, and shows it if the caret
    /// is still where it was asked. Called from `idle`.
    fn lsp_poll(&mut self) {
        let Some(st) = self.lsp.as_mut() else {
            return;
        };
        let Some(req) = st.request else {
            return;
        };
        if let Some(items) = st.client.take_completion(req.id) {
            st.items = Some((req.version, req.cursor, items));
            st.request = None;
            if self.buffer.version == req.version && self.buffer.cursor() == req.cursor {
                self.update_completion();
                self.dirty = true;
            }
        }
    }

    /// With the language server off, a note once per language and session
    /// when its server is installed: the setting is easy to never find.
    fn lsp_hint(&mut self, language: &'static str, command: &str, path: &str) {
        use std::sync::{Mutex, OnceLock};
        static HINTED: OnceLock<Mutex<std::collections::HashSet<&'static str>>> = OnceLock::new();
        let hinted = HINTED.get_or_init(Default::default);
        if hinted.lock().is_ok_and(|h| h.contains(language)) {
            return;
        }
        let program = command.split_whitespace().next().unwrap_or("");
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let dir = std::path::Path::new(path)
            .parent()
            .unwrap_or(std::path::Path::new("/"));
        let found = infiniterm_editor::format::find_program(
            program,
            dir,
            &std::env::var("PATH").unwrap_or_default(),
            &home,
        );
        if let Ok(mut h) = hinted.lock() {
            h.insert(language);
        }
        if found.is_some() {
            self.events.push(EditorEvent::Notice(format!(
                "{program} is installed: set editor.lsp.enabled for {language} completions"
            )));
        }
    }

    fn update_completion(&mut self) {
        if self.buffer.cursor_count() != 1
            || self.buffer.selection().is_some()
            || self.focus != Focus::Buffer
            || self.completion_closed_at == Some(self.buffer.version)
            || self.buffer.len_chars() > COMPLETION_MAX_CHARS
        {
            self.completion = None;
            return;
        }
        // shortcut: the whole text is copied for every key. Fine for a
        // config file or a source file; the cap above is where that stops
        // being true.
        let text = self.buffer.text();
        let cursor = self.buffer.cursor();
        // A language server, when one is on for this file, answers first;
        // while it is still thinking the popup stays as it was.
        let lsp_offer = match self.lsp_offer(&text, cursor) {
            LspAnswer::Waiting => return,
            LspAnswer::Offer(o) => Some(o),
            LspAnswer::None => None,
        };
        let schema_offer = lsp_offer.or_else(|| {
            self.completer
                .as_ref()
                .and_then(|p| p.complete(&text, cursor))
        });
        let words_allowed = self
            .completer
            .as_ref()
            .is_none_or(|p| p.falls_back_to_words());
        let offer = match schema_offer {
            Some(o) => Some(o),
            None if words_allowed => self.word_offer(),
            None => None,
        };
        // A popup is for a word being typed, or a quote that opens a key. After
        // a newline, a space or a comma it offered every key again, so every
        // Enter or space opened one, and the next Enter took a completion
        // instead of making a line (Ekin could not write in settings.json).
        let after_word = cursor > 0
            && text[..text
                .char_indices()
                .nth(cursor)
                .map_or(text.len(), |(i, _)| i)]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '"' | '-'));
        let offer = offer.filter(|_| after_word);
        let kept = self
            .completion
            .as_ref()
            .filter(|p| p.moved)
            .and_then(|p| p.offer.items.get(p.selected))
            .map(|c| c.label.clone());
        let moved = kept.is_some();
        self.completion = offer.map(|offer| {
            let selected = kept
                .and_then(|label| offer.items.iter().position(|c| c.label == label))
                .unwrap_or(0);
            CompletionPopup {
                offer,
                selected,
                moved,
            }
        });
    }

    /// Byte ranges of the comments and strings, from the syntax spans:
    /// words inside them are not collected.
    fn skip_ranges(&mut self) -> Vec<(usize, usize)> {
        let mut skip: Vec<(usize, usize)> = self
            .spans_for()
            .iter()
            .filter(|s| s.capture.starts_with("comment") || s.capture.starts_with("string"))
            .map(|s| (s.start, s.end))
            .collect();
        skip.sort_unstable();
        skip
    }

    /// The words popup: this text's words nearest the caret, then the other
    /// tabs'. Not for a picture, a read-only buffer, or with the setting off.
    fn word_offer(&mut self) -> Option<Offer> {
        if !self.complete_words || self.image.is_some() || self.read_only {
            return None;
        }
        let skip = self.skip_ranges();
        let others: Vec<Other> = self
            .other_words
            .iter()
            .map(|(name, words)| Other {
                name,
                words: words.as_slice(),
            })
            .collect();
        complete_words(&self.buffer.text(), self.buffer.cursor(), &skip, &others)
    }

    /// This text's distinct words, for the other tabs of the card.
    pub fn word_set(&mut self) -> Arc<Vec<String>> {
        if (self.word_cache.0, self.word_cache.1) != (self.buffer.version, self.loads) {
            let skip = self.skip_ranges();
            let words = if self.image.is_some() {
                vec![]
            } else {
                unique_words(&self.buffer.text(), &skip)
            };
            self.word_cache = (self.buffer.version, self.loads, Arc::new(words));
        }
        self.word_cache.2.clone()
    }

    /// A key for the open popup: Up and Down move, Tab accepts, Enter accepts
    /// a row Up or Down chose (else it closes the popup and stays a newline),
    /// Escape closes. True when the popup took it; nothing is taken with a
    /// modifier held or with no popup open.
    fn complete_key(&mut self, k: &Keystroke, now: f64) -> bool {
        let m = &k.modifiers;
        let Some(popup) = self.completion.as_mut() else {
            return false;
        };
        if m.platform || m.control || m.alt || m.shift {
            return false;
        }
        // Enter on words: you typed a word and mean the line break. It takes
        // the top row only once the row was moved on purpose.
        if k.key == "enter" && !popup.moved && !popup.offer.enter_accepts {
            self.completion = None;
            return false;
        }
        let n = popup.offer.items.len();
        match k.key.as_str() {
            "down" => {
                popup.selected = (popup.selected + 1) % n;
                popup.moved = true;
            }
            "up" => {
                popup.selected = (popup.selected + n - 1) % n;
                popup.moved = true;
            }
            "tab" => self.accept_completion(now),
            // Enter takes the row only after Up or Down chose it; otherwise it
            // is the newline it always was, and the popup closes (#247).
            "enter" if popup.moved => self.accept_completion(now),
            "enter" => {
                self.completion = None;
                return false;
            }
            "escape" => {
                self.completion = None;
                self.completion_closed_at = Some(self.buffer.version);
            }
            _ => return false,
        }
        true
    }

    /// Replaces what was typed of the key with the selected item.
    fn accept_completion(&mut self, now: f64) {
        let Some(popup) = self.completion.take() else {
            return;
        };
        let Some(item) = popup.offer.items.get(popup.selected) else {
            return;
        };
        let cursor = self.buffer.cursor();
        let from = cursor.saturating_sub(popup.offer.typed);
        self.buffer.replace_range(from..cursor, &item.insert, now);
        self.completion_closed_at = Some(self.buffer.version);
    }

    fn key_buffer(&mut self, k: &Keystroke, now: f64, cx: &mut App) {
        // An open completion popup takes Up, Down, Tab, Enter and Escape.
        if self.complete_key(k, now) {
            self.now_dirty(now);
            return;
        }
        let version_before = self.buffer.version;
        let m = &k.modifiers;
        let shift = m.shift;
        let key = k.key.as_str();
        let ro = self.read_only;
        if m.platform {
            match key {
                "z" if shift => self.buffer.redo(),
                "z" => self.buffer.undo(),
                "a" => self.buffer.select_all(),
                // A whole line, unselected, is what Sublime's
                // `copy_with_empty_selection` copies and cuts.
                "c" => {
                    // Text selected in the status bar is the copy, when there is some.
                    let t = self
                        .status_selection()
                        .or_else(|| self.selected_for_copy())
                        .or_else(|| {
                            Some(self.buffer.line(self.buffer.line_of(self.buffer.cursor())))
                        });
                    if let Some(t) = t {
                        cx.write_to_clipboard(ClipboardItem::new_string(t));
                    }
                }
                "x" => {
                    if self.buffer.selection().is_some() {
                        if let Some(t) = self.buffer.selected_text() {
                            cx.write_to_clipboard(ClipboardItem::new_string(t));
                            if !ro {
                                self.buffer.backspace(now);
                            }
                        }
                    } else {
                        let t = self.buffer.line(self.buffer.line_of(self.buffer.cursor()));
                        cx.write_to_clipboard(ClipboardItem::new_string(t));
                        if !ro {
                            self.buffer.delete_line(now);
                        }
                    }
                }
                "v" => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        if !ro {
                            self.buffer.insert(&t, now);
                        }
                    }
                }
                "f" if m.alt => self.open_search(true),
                "f" => self.open_search(false),
                // Ctrl+Cmd+G: every occurrence of the selection becomes
                // its own cursor (Batch 2, 2026-09-25); plain Cmd+G stays
                // find-next, unrelated, and only makes sense with a
                // search open.
                "g" if m.control => self.buffer.select_all_occurrences(),
                "g" => {
                    if let Some(s) = self.search.as_mut() {
                        if shift {
                            s.prev()
                        } else {
                            s.next()
                        }
                        self.show_match();
                    }
                }
                "left" => self.buffer.for_each_cursor(|b| b.move_line_start(shift)),
                "right" => self.buffer.for_each_cursor(|b| b.move_line_end(shift)),
                "up" if m.control => {
                    if !ro {
                        self.buffer.for_each_cursor(|b| b.swap_line_up(now))
                    }
                }
                "down" if m.control => {
                    if !ro {
                        self.buffer.for_each_cursor(|b| b.swap_line_down(now))
                    }
                }
                "up" => {
                    self.note_jump();
                    self.buffer.for_each_cursor(|b| b.move_doc_start(shift))
                }
                "down" => {
                    self.note_jump();
                    self.buffer.for_each_cursor(|b| b.move_doc_end(shift))
                }
                "backspace" => {
                    if !ro {
                        self.buffer.for_each_cursor(|b| b.delete_to_line_start(now))
                    }
                }
                "d" if shift => {
                    if !ro {
                        self.buffer.for_each_cursor(|b| b.duplicate_line(now))
                    }
                }
                "d" => self.buffer.select_word_or_next(),
                // Cmd+Shift+L: split first (Ekin's most-used multi-cursor
                // move, 2026-09-27); plain Cmd+L stays expand-to-line.
                "l" if shift => self.buffer.split_into_lines(),
                "l" => self.buffer.expand_line_selection(),
                "j" if shift => {
                    if !ro {
                        self.buffer.join_lines(now)
                    }
                }
                // Cmd+Alt+[ / ] fold and unfold the block at the caret, with
                // Shift every outermost block. By physical key: Option turns
                // the bracket into another glyph on most layouts.
                _ if m.alt
                    && matches!(
                        crate::keycode::last_code(),
                        Some("BracketLeft" | "BracketRight")
                    ) =>
                {
                    let open = crate::keycode::last_code() == Some("BracketRight");
                    match (open, crate::keycode::last_shift()) {
                        (false, false) => self.buffer.fold_at_cursor(),
                        (false, true) => self.buffer.fold_all(),
                        (true, false) => self.buffer.unfold_at_cursor(),
                        (true, true) => self.buffer.unfold_all(),
                    }
                }
                "]" => {
                    if !ro {
                        self.buffer.indent_line(now)
                    }
                }
                "[" => {
                    if !ro {
                        self.buffer.outdent(now)
                    }
                }
                "enter" if shift => {
                    if !ro {
                        self.buffer.add_line_above(now)
                    }
                }
                "enter" => {
                    if !ro {
                        self.buffer.add_line_below(now)
                    }
                }
                _ => return,
            }
        } else if m.alt {
            match key {
                "left" => self.buffer.for_each_cursor(|b| b.move_word_left(shift)),
                "right" => self.buffer.for_each_cursor(|b| b.move_word_right(shift)),
                "backspace" => {
                    if !ro {
                        self.buffer.for_each_cursor(|b| b.delete_word_back(now))
                    }
                }
                // Alt+Up/Down move the lines, Shift+Alt+Up/Down copy them:
                // the VS Code and Cursor chords beside the Sublime ones
                // (#602). They replace the caret moves Option+Up/Down had.
                "up" | "down" => {
                    if !ro {
                        let up = key == "up";
                        self.buffer.for_each_cursor(|b| {
                            if shift {
                                b.copy_lines(up, now)
                            } else {
                                b.move_lines(up, now)
                            }
                        })
                    }
                }
                _ => {
                    // Option+letter types the character macOS composed.
                    if let Some(ch) = k.key_char.as_deref().filter(|c| !ro && !c.is_empty()) {
                        self.buffer.for_each_cursor(|b| {
                            for c in ch.chars() {
                                b.type_char(c, now);
                            }
                        });
                    } else {
                        return;
                    }
                }
            }
        } else if m.control {
            match key {
                // Ctrl+- / Ctrl+Shift+-: jump back / forward. By the physical
                // key, since `key` is the shifted glyph on some layouts.
                _ if crate::keycode::last_code() == Some("Minus") => {
                    self.jump_history(crate::keycode::last_shift())
                }
                "a" => self.buffer.for_each_cursor(|b| b.move_line_start(shift)),
                "e" => self.buffer.for_each_cursor(|b| b.move_line_end(shift)),
                "k" if shift => {
                    if !ro {
                        self.buffer.delete_line(now)
                    }
                }
                "m" if shift => self.buffer.expand_to_brackets(),
                "m" => {
                    if let Some((a, b)) = self.buffer.matching_bracket() {
                        self.note_jump();
                        let c = self.buffer.cursor();
                        let at_open = c == a || c == a + 1;
                        self.buffer.set_cursor(if at_open { b + 1 } else { a + 1 });
                    }
                }
                // Multi-cursor (Batch 2, 2026-09-25): a column of cursors,
                // one more per press.
                "down" if shift => self.buffer.add_cursor_line(true),
                "up" if shift => self.buffer.add_cursor_line(false),
                _ => return,
            }
        } else {
            match key {
                // In a diff, Left at a line's first column goes to the list
                // of changed files (`diff_left_to_list`), as Left did on the
                // old diff card (#372); anywhere else it is the caret's.
                "left" if self.diff_left_to_list(shift) => return,
                "left" => self.buffer.for_each_cursor(|b| b.move_left(shift)),
                "right" => self.buffer.for_each_cursor(|b| b.move_right(shift)),
                "up" => self.move_visual(-1, shift),
                "down" => self.move_visual(1, shift),
                "home" => self.buffer.for_each_cursor(|b| b.move_line_start(shift)),
                "end" => self.buffer.for_each_cursor(|b| b.move_line_end(shift)),
                "pageup" => {
                    let rows = self.rows_visible;
                    self.buffer
                        .for_each_cursor(|b| b.move_page(rows, false, shift));
                }
                "pagedown" => {
                    let rows = self.rows_visible;
                    self.buffer
                        .for_each_cursor(|b| b.move_page(rows, true, shift));
                }
                "backspace" => {
                    if !ro {
                        self.buffer.for_each_cursor(|b| b.backspace(now))
                    }
                }
                "delete" => {
                    if !ro {
                        self.buffer.for_each_cursor(|b| b.delete_forward(now))
                    }
                }
                // On a diff's "N unchanged lines" line Enter opens (or folds)
                // the stretch, as a click in its gutter does.
                "enter" if self.diff_on_placeholder() => {
                    let line = self.buffer.line_of(self.buffer.cursor());
                    self.buffer.toggle_fold_line(line);
                }
                "enter" => {
                    if !ro {
                        self.buffer.for_each_cursor(|b| b.newline(now))
                    }
                }
                "tab" if shift => {
                    if !ro {
                        self.buffer.for_each_cursor(|b| b.outdent(now))
                    }
                }
                "tab" => {
                    if !ro {
                        self.buffer.for_each_cursor(|b| b.tab(now))
                    }
                }
                "escape" => {
                    if self.search.is_some() {
                        self.close_search();
                    } else if self.buffer.cursor_count() > 1 {
                        // Down to one cursor first, Sublime's rule; a
                        // second Escape then drops its selection too.
                        self.buffer.collapse_to_primary();
                    } else {
                        let c = self.buffer.cursor();
                        self.buffer.set_cursor(c);
                    }
                }
                _ => {
                    if let Some(ch) = k.key_char.as_deref().filter(|c| !c.is_empty()) {
                        if ro {
                            self.events
                                .push(EditorEvent::Notice(if self.diff.is_some() {
                                    "a diff is read-only".into()
                                } else {
                                    "read-only: the defaults file is rewritten every launch".into()
                                }));
                            return;
                        }
                        self.buffer.for_each_cursor(|b| {
                            for c in ch.chars() {
                                b.type_char(c, now);
                            }
                        });
                    } else {
                        return;
                    }
                }
            }
        }
        self.buffer.reveal_cursors();
        // The popup opens on typing, not on arriving at a spot; once open,
        // every key (an arrow too) re-asks, so it narrows or closes.
        if self.buffer.version != version_before || self.completion.is_some() {
            self.update_completion();
        }
        self.ensure_cursor_visible();
        self.now_dirty(now);
        if self.search.is_some() {
            self.refresh_search();
        }
    }

    fn key_search(&mut self, k: &Keystroke, now: f64, cx: &mut App) {
        let m = &k.modifiers;
        let key = k.key.as_str();
        match key {
            "escape" => {
                self.close_search();
                return;
            }
            "tab" => {
                if let Some(s) = self.search.as_mut() {
                    s.replacing = true;
                }
                self.focus = if self.focus == Focus::Query {
                    Focus::Replace
                } else {
                    Focus::Query
                };
                self.dirty = true;
                return;
            }
            "enter" if self.focus == Focus::Query => {
                if let Some(s) = self.search.as_mut() {
                    if m.shift {
                        s.prev()
                    } else {
                        s.next()
                    }
                }
                self.show_match();
                return;
            }
            "enter" if self.focus == Focus::Replace => {
                if self.read_only {
                    return;
                }
                self.refresh_search();
                let text = self.buffer.text();
                let edits = match self.search.as_ref() {
                    Some(s) if m.platform => s.edits(&text),
                    Some(s) => s.current_edit(&text).into_iter().collect(),
                    None => vec![],
                };
                // Replace all is one edit, so one Cmd+Z undoes all of it.
                let n = self.buffer.replace_ranges(&edits, now);
                // The scope is a range of the text this just changed.
                let delta: i64 = edits
                    .iter()
                    .map(|(a, b, new)| new.chars().count() as i64 - (b - a) as i64)
                    .sum();
                if let Some(s) = self.search.as_mut() {
                    s.scope = s
                        .scope
                        .map(|(a, b)| (a, (b as i64 + delta).max(a as i64) as usize));
                }
                self.now_dirty(now);
                self.refresh_search();
                self.show_match();
                self.find_note = (m.platform && n > 0).then(|| format!("{n} replaced"));
                return;
            }
            "f" if m.platform && m.alt => {
                if let Some(s) = self.search.as_mut() {
                    s.replacing = !s.replacing;
                    if !s.replacing {
                        self.focus = Focus::Query;
                    }
                }
                self.dirty = true;
                return;
            }
            "g" if m.platform => {
                if let Some(s) = self.search.as_mut() {
                    if m.shift {
                        s.prev()
                    } else {
                        s.next()
                    }
                }
                self.show_match();
                return;
            }
            _ => {}
        }
        let paste = (m.platform && key == "v")
            .then(|| cx.read_from_clipboard().and_then(|c| c.text()))
            .flatten();
        let field = if self.focus == Focus::Query {
            &mut self.query
        } else {
            &mut self.replacement
        };
        let edit = field.key(k, paste.as_deref());
        if let Some(text) = edit.clipboard() {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        }
        match edit {
            Edit::Changed | Edit::Cut(_) => {
                self.find_note = None;
                self.refresh_search();
                if self.focus == Focus::Query {
                    self.show_match();
                }
                self.dirty = true;
            }
            Edit::Handled | Edit::Copy(_) => self.dirty = true,
            Edit::Ignored => {}
        }
    }

    fn key_tree(&mut self, k: &Keystroke, now: f64) -> BodyAction {
        if k.modifiers.platform || k.modifiers.control || k.modifiers.alt {
            return BodyAction::None;
        }
        let Some(tree) = self.tree.as_mut() else {
            return BodyAction::None;
        };
        // In the list of changed files Right is Enter's twin, as it was on
        // the old diff card (#372): the list lies left of the diff, so Right
        // goes into it. A real tree's Right means "next row" on a file.
        let key = if self.diff.is_some() && k.key == "right" {
            "enter"
        } else {
            k.key.as_str()
        };
        let dirs = host_dirs(&mut self.dirs, &self.source);
        let action = tree.key(key, &mut |d| dirs.list(d));
        self.dirty = true;
        match action {
            TreeAction::None => BodyAction::None,
            TreeAction::Close => {
                self.tree_focused = false;
                self.focus = Focus::Buffer;
                BodyAction::None
            }
            TreeAction::Open(path) => self.open_from_tree(path, now, false),
            TreeAction::Landed(path) => {
                self.preview_from_tree(path, now);
                BodyAction::None
            }
        }
    }

    /// A picture the tree's cursor landed on is shown at once, the tree
    /// keeping the focus so the next arrow shows the next one. Text is
    /// not: it waits for Enter. Unsaved text is never swapped out from
    /// under the reader for a preview.
    fn preview_from_tree(&mut self, path: String, now: f64) {
        if self.diff.is_some()
            || !Language::is_image(&path)
            || (self.is_dirty() && self.path.is_some())
        {
            return;
        }
        self.load(&path, false, now);
        self.events.push(EditorEvent::PathChanged {
            path,
            cwd: self.cwd.clone(),
        });
    }

    /// Keys with a possible action for the frame (a file opened beside).
    pub fn key_action(&mut self, k: &Keystroke, now: f64, cx: &mut App) -> BodyAction {
        // A key that produces an EMPTY character and carries no chord is a
        // composition prefix: a dead key on its own (Option+E waiting for
        // its vowel). Nothing here can do anything with it, and taking it
        // would stop macOS composing, so it is left for the input context.
        // The composed text comes back through `insert_text`.
        let m = &k.modifiers;
        if !m.platform && !m.control && k.key_char.as_deref() == Some("") {
            return BodyAction::Ignored;
        }
        match self.focus {
            Focus::Tree => self.key_tree(k, now),
            Focus::Query | Focus::Replace => {
                self.key_search(k, now, cx);
                BodyAction::None
            }
            Focus::Buffer => {
                self.key_buffer(k, now, cx);
                BodyAction::None
            }
        }
    }

    /// The emoji panel, a finished composition, an input method's commit:
    /// into the buffer, or into whichever find field has the focus.
    pub fn insert_composed(&mut self, text: &str, now: f64) {
        match self.focus {
            Focus::Buffer => {
                if !self.read_only {
                    self.buffer.insert(text, now);
                    self.dirty = true;
                }
            }
            Focus::Query | Focus::Replace => {
                let field = if self.focus == Focus::Query {
                    &mut self.query
                } else {
                    &mut self.replacement
                };
                field.insert_text(text);
                self.refresh_search();
                if self.focus == Focus::Query {
                    self.show_match();
                }
                self.dirty = true;
            }
            Focus::Tree => {}
        }
    }

    // ----- paint -----

    /// What `editor.highlightOccurrences` looks for (#778): the selected
    /// text when it is on one line, else the word under the caret, which
    /// matches only as a whole word.
    fn occurrence_needle(&self) -> Option<(String, bool)> {
        if self.buffer.selection().is_some() {
            let text = self.buffer.selected_text()?;
            return (!text.contains('\n')).then_some((text, false));
        }
        let caret = self.buffer.cursor();
        let line = self.buffer.line(self.buffer.line_of(caret));
        let word = decor::word_at(&line, self.buffer.col_of(caret))?;
        Some((
            line.chars().skip(word.start).take(word.len()).collect(),
            true,
        ))
    }

    /// The indent width the guides step by, measured again only when the
    /// text changes.
    fn guide_unit(&mut self) -> usize {
        if (self.indent_unit.0, self.indent_unit.1) != (self.buffer.version, self.loads) {
            let n = self.buffer.line_count().min(decor::UNIT_SAMPLE_LINES);
            let lines: Vec<String> = (0..n).map(|i| self.buffer.line(i)).collect();
            let fallback = infiniterm_editor::buffer::INDENT.chars().count();
            let unit = decor::indent_unit(lines.iter().map(String::as_str), fallback);
            self.indent_unit = (self.buffer.version, self.loads, unit);
        }
        self.indent_unit.2
    }

    /// The header lines sticky scroll pins with `first` the top line; the
    /// parse is redone only when the text changes.
    fn sticky_lines(&mut self, first: usize) -> Vec<usize> {
        let Some(lang) = self.language else {
            return vec![];
        };
        if (self.sticky_symbols.0, self.sticky_symbols.1) != (self.buffer.version, self.loads) {
            let symbols = infiniterm_editor::symbols::symbols(lang, &self.buffer.text());
            self.sticky_symbols = (self.buffer.version, self.loads, symbols);
        }
        decor::sticky_headers(&self.sticky_symbols.2, first, STICKY_MAX_ROWS)
    }

    /// Smooth caret (#778): how far from its true place, in world px, the
    /// primary caret is drawn this frame. A move starts a glide from where
    /// the caret was last drawn (mid-glide included) that eases to nothing
    /// over `CARET_GLIDE_MS`; a long jump lands at once. `x` and `y` are its
    /// true place from the text's origin.
    fn caret_glide_offset(&mut self, pos: usize, x: f64, y: f64, now: f64) -> (f64, f64) {
        if let Some((was, wx, wy)) = self.caret_drawn {
            if was != pos {
                let (dx, dy) = (wx - x, wy - y);
                let near = dy.abs() <= self.line_h() * CARET_GLIDE_MAX_ROWS;
                self.caret_glide = near.then_some((dx, dy, now));
            }
        }
        let (ox, oy) = match self.caret_glide {
            Some((dx, dy, started)) => {
                let left = 1. - ease_out_cubic((now - started) / CARET_GLIDE_MS);
                if left <= 0. {
                    self.caret_glide = None;
                }
                (dx * left.max(0.), dy * left.max(0.))
            }
            None => (0., 0.),
        };
        self.caret_drawn = Some((pos, x + ox, y + oy));
        (ox, oy)
    }

    fn spans_for(&mut self) -> &[Span] {
        // A diff's spans were made per side when its file was loaded
        // (`merged_spans`); parsing the woven text would colour wrongly.
        if let Some(d) = &self.diff {
            return d.spans();
        }
        if (self.spans.0, self.spans.1) != (self.buffer.version, self.loads) {
            let spans = match self.language {
                Some(l) => self.highlighting.spans(l, &self.buffer.text()),
                None => vec![],
            };
            self.spans = (self.buffer.version, self.loads, spans);
        }
        &self.spans.2
    }

    /// Re-reads HEAD's text for this path over git: at load and on the
    /// disk poll's cadence, never per keystroke (a shell-out). `None`
    /// outside a repo, or for a picture, where there is no text to gutter.
    ///
    /// Always on a thread, one question at a time; the answer is taken in
    /// `take_host_answers` (#717: inline, four tabs stopped the UI for 300 ms
    /// every poll). A local file whose repo is known asks only `git show`,
    /// and nothing at all while its `head_stamp` has not moved. A file
    /// outside any repo is asked about on every poll, as before, but off the
    /// UI thread: a `git init` next to it is then seen.
    fn refresh_git_head(&mut self) {
        let Some(path) = self
            .path
            .clone()
            .filter(|_| self.image.is_none() && self.diff.is_none())
        else {
            self.set_git_head(None);
            return;
        };
        if self.git_ask.is_some() {
            return;
        }
        let source = self.source.clone();
        let (tx, rx) = channel();
        if !self.source.is_local() {
            self.git_ask = Some(rx);
            std::thread::spawn(move || {
                let head = source.git_head(&path).ok().map(|h| h.text);
                let _ = tx.send(GitAnswer {
                    path,
                    head,
                    place: None,
                    stamp: None,
                });
            });
            return;
        }
        // Where the file is: this tab's last answer, else a repo another tab
        // learned for the same folder.
        let place = self
            .git_seen
            .as_ref()
            .filter(|s| s.path == path)
            .map(|s| (s.repo.clone(), s.rel.clone()))
            .or_else(|| {
                let repo = self.git_repos.lock().ok()?.get(&folder_of(&path))?.clone();
                let rel =
                    infiniterm_core::file_source::rel_in_repo(std::path::Path::new(&path), &repo)?;
                Some((repo, rel))
            });
        // Taken BEFORE the ask: a commit during it moves the stamp again, so
        // the next poll asks and never keeps an older HEAD.
        let stamp = place.as_ref().and_then(|(repo, _)| {
            infiniterm_core::git_repo::head_stamp(
                std::path::Path::new(repo),
                std::path::Path::new(&path),
            )
        });
        let unchanged = self
            .git_seen
            .as_ref()
            .is_some_and(|s| s.path == path && stamp.is_some() && s.stamp == stamp);
        if unchanged {
            return;
        }
        self.git_ask = Some(rx);
        std::thread::spawn(move || {
            let answer = match place {
                Some((repo, rel)) => match source.git_show(&repo, &rel) {
                    Ok(text) => GitAnswer {
                        path,
                        head: Some(text),
                        place: Some((repo, rel)),
                        stamp,
                    },
                    // The repo is gone: no gutter, and the next ask starts over.
                    Err(_) => GitAnswer {
                        path,
                        head: None,
                        place: None,
                        stamp: None,
                    },
                },
                None => match source.git_head(&path) {
                    Ok(h) => GitAnswer {
                        path,
                        head: Some(h.text),
                        place: Some((h.repo, h.rel)),
                        stamp: None,
                    },
                    Err(_) => GitAnswer {
                        path,
                        head: None,
                        place: None,
                        stamp: None,
                    },
                },
            };
            let _ = tx.send(answer);
        });
    }

    /// An answer for the file the card shows: the gutter's HEAD, and for a
    /// local file where it is, for the next poll and for the other tabs.
    fn take_git_answer(&mut self, answer: GitAnswer) {
        self.set_git_head(answer.head);
        self.dirty = true;
        if !self.source.is_local() {
            return;
        }
        let folder = folder_of(&answer.path);
        let Ok(mut repos) = self.git_repos.lock() else {
            return;
        };
        match answer.place {
            Some((repo, rel)) => {
                repos.insert(folder, repo.clone());
                self.git_seen = Some(GitSeen {
                    path: answer.path,
                    repo,
                    rel,
                    stamp: answer.stamp,
                });
            }
            None => {
                repos.remove(&folder);
                self.git_seen = None;
            }
        }
    }

    /// Takes HEAD's text, and drops the gutter's cache when it is not the
    /// text the marks were made from (a commit moves HEAD without touching
    /// the buffer, so the version the cache is keyed by does not change).
    ///
    /// A HEAD that moved for this file (a commit, a checkout, a pull) counts
    /// as accepting the review of a change on disk (#875): the gutter goes
    /// back to "differs from HEAD", where an agent's edit followed by its
    /// commit left the review bars standing until "accept" was run. The
    /// first answer (`None` before it) and a vanished repo are not a move.
    fn set_git_head(&mut self, head: Option<String>) {
        if self.git_head != head {
            if self.git_head.is_some() && head.is_some() {
                self.agent_base = None;
            }
            self.git_head = head;
            self.gutter.0 = u64::MAX;
        }
    }

    /// The gutter's marks for the buffer's current text against the HEAD
    /// last fetched, cached like `spans_for`. Empty without a git HEAD to
    /// diff against (no repo, or an untitled buffer).
    fn gutter_for(&mut self) -> (&[GutterMark], &[usize]) {
        if (self.gutter.0, self.gutter.1) != (self.buffer.version, self.loads) {
            // While a change on disk is under review the gutter shows what it
            // changed; otherwise what differs from HEAD.
            let (marks, deleted) = match self.agent_base.as_ref().or(self.git_head.as_ref()) {
                Some(base) => gutter_marks(base, &self.buffer.text()),
                None => (vec![], vec![]),
            };
            self.gutter = (self.buffer.version, self.loads, marks, deleted);
        }
        (&self.gutter.2, &self.gutter.3)
    }

    fn rule_for(&self, capture: &str) -> Option<&SyntaxRule> {
        self.rules.iter().find(|r| r.tag == capture)
    }

    fn paint_tree(
        &mut self,
        area: Bounds<Pixels>,
        scale: f64,
        focused: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let line_h = px((self.line_h() * scale) as f32);
        // Whole rows below the top pad, so the last row is never cut.
        let pad_y = (PAD_Y * scale) as f32;
        let visible = (((f32::from(area.size.height) - pad_y) / f32::from(line_h)).floor()
            as usize)
            .saturating_sub(self.tree_head_rows())
            .max(1);
        // A moved cursor comes into view; a wheel scroll is kept.
        let Some(tree) = self.tree.as_mut() else {
            return;
        };
        tree.fit(visible);
        let Some(tree) = &self.tree else { return };
        let scroll = tree.scroll;
        let font_size = crate::glyph_size::zoomed(self.metrics.font_px, scale, window);
        let f = self.metrics.font();
        let rows = tree.rows();
        let fg = hex(&self.colors.foreground);
        let sel_bg = hex(&self.colors.selection);
        let sel_fg = hex(&self.colors.selection_text);
        let current = self.path.clone();
        let pad = px((PAD_X * scale) as f32);
        let mut y = area.origin.y + px((PAD_Y * scale) as f32);
        // Git status (#798): one letter cell on the left of every row while
        // the setting is on, so names do not move as files change status.
        let git = self.tree_git_status.clone();
        let git_col = if self.tree_git && self.source.is_local() && self.diff.is_none() {
            crate::text::shape(window, "M", font_size, &f, fg).width
                + px((TREE_GIT_GAP_PX * scale) as f32)
        } else {
            px(0.)
        };
        let tree_bg = hex(&self.colors.background);
        // The changed-files list opens with its totals, in the gutter's
        // colour, cut at the pane's edge rather than run into the diff.
        if let Some(head) = self.diff_list_heading() {
            let dim = hex(&self.colors.gutter);
            let head = crate::text::elide(
                &head,
                f32::from((area.size.width - pad * 2.).max(px(0.))),
                |t| f32::from(crate::text::shape(window, t, font_size, &f, dim).width),
            );
            let l = crate::text::shape(window, &head, font_size, &f, dim);
            let _ = l.paint(point(area.origin.x + pad, y), line_h, window, cx);
            y += line_h;
        }
        if let Some(status) = self.tree_status() {
            let dim = hex(&self.colors.gutter);
            let status = crate::text::elide(
                &status,
                f32::from((area.size.width - pad * 2.).max(px(0.))),
                |t| f32::from(crate::text::shape(window, t, font_size, &f, dim).width),
            );
            let l = crate::text::shape(window, &status, font_size, &f, dim);
            let _ = l.paint(point(area.origin.x + pad, y), line_h, window, cx);
            y += line_h;
        }
        for (i, row) in rows.iter().enumerate().skip(scroll).take(visible) {
            let is_cursor = i == tree.cursor;
            let row_b = Bounds::new(point(area.origin.x, y), size(area.size.width, line_h));
            // The row a right-click menu is open on: a stronger wash and a
            // hairline, so it is clear which file the menu is about.
            if self.menu_row == Some(i) {
                window.paint_quad(fill(row_b, crate::chrome::with_alpha(sel_bg, 0.75)));
                window.paint_quad(
                    gpui::outline(
                        row_b,
                        crate::chrome::with_alpha(fg, 0.55),
                        gpui::BorderStyle::Solid,
                    )
                    .border_widths(px(crate::chrome::HAIRLINE_PX as f32)),
                );
            }
            let mut color = fg;
            if is_cursor && self.tree_focused && focused {
                window.paint_quad(fill(row_b, sel_bg));
                color = sel_fg;
            } else if is_cursor {
                window.paint_quad(fill(
                    row_b,
                    crate::chrome::with_alpha(fg, crate::chrome::TREE_CURSOR_UNFOCUSED_ALPHA),
                ));
            }
            if current.as_deref() == Some(row.entry.path.as_str())
                && !(is_cursor && self.tree_focused && focused)
            {
                color = hex(&self.colors.selection);
            }
            // A changed file: its name and counts, drawn by the diff mode.
            if self.diff.is_some() {
                self.paint_diff_list_row(i, area, y, pad, line_h, font_size, color, window, cx);
                y += line_h;
                continue;
            }
            let expanded = row.entry.is_dir && tree.is_expanded(&row.entry.path);
            let style = crate::tree_git::row_style(
                git.as_ref()
                    .and_then(|g| g.mark_for(&row.entry.path, row.entry.is_dir)),
            );
            // A changed name takes its status colour, over the open file's
            // colour too; the focused cursor row keeps the selection's text
            // colour so it stays legible on the selection.
            if let Some(tint) = style.tint {
                if !(is_cursor && self.tree_focused && focused) {
                    color = hex(tint);
                }
            }
            color.a *= style.alpha;
            if style.letter != " " {
                let l = crate::text::shape(window, style.letter, font_size, &f, color);
                let _ = l.paint(point(area.origin.x + pad, y), line_h, window, cx);
            }
            // With icons the arrow's two cells hold the icon instead, so a
            // name sits where it does without them.
            let marker = if self.tree_icons {
                "  "
            } else if row.entry.is_dir {
                if expanded {
                    "▾ "
                } else {
                    "▸ "
                }
            } else {
                "  "
            };
            let mut text = format!(
                "{}{}{}",
                TREE_INDENT.repeat(row.depth),
                marker,
                row.entry.name
            );
            let mut line = crate::text::shape(window, &text, font_size, &f, color);
            // A name wider than the tree is cut with an ellipsis, not drawn
            // over the buffer beside it. The row's highlight already stopped
            // at the tree's edge; the text kept going.
            let room = area.size.width - pad * 2. - git_col;
            if line.width > room {
                text = crate::text::elide(&text, f32::from(room), |t| {
                    f32::from(crate::text::shape(window, t, font_size, &f, color).width)
                });
                line = crate::text::shape(window, &text, font_size, &f, color);
            }
            let _ = line.paint(point(area.origin.x + pad + git_col, y), line_h, window, cx);
            if self.tree_icons {
                let icon = infiniterm_core::explorer_icons::icon_for(
                    &row.entry.name,
                    row.entry.is_dir,
                    expanded,
                );
                let source = crate::explorer_icons::resource(icon);
                // `None` while gpui renders it; it redraws when it lands.
                if let Some(Ok(image)) = window.use_asset::<ImageAssetLoader>(&source, cx) {
                    let indent = TREE_INDENT.repeat(row.depth);
                    let x = crate::text::shape(window, &indent, font_size, &f, color).width;
                    let side = font_size * TREE_ICON_RATIO;
                    let at = point(area.origin.x + pad + git_col + x, y + (line_h - side) / 2.);
                    let icon_b = Bounds::new(at, size(side, side));
                    let _ = window.paint_image(icon_b, Corners::default(), image, 0, false);
                    // An ignored row's icon fades with its name. gpui 0.2's
                    // `paint_image` takes no opacity (its element opacity is
                    // crate-private), so the tree's ground is laid over it.
                    // Not on a highlighted row (cursor, menu): the ground
                    // there is the wash, and a plain square would show.
                    if style.alpha < 1. && !is_cursor && self.menu_row != Some(i) {
                        window.paint_quad(fill(
                            icon_b,
                            crate::chrome::with_alpha(tree_bg, 1. - style.alpha),
                        ));
                    }
                }
            }
            y += line_h;
        }
        // A hairline between the tree and the text, thicker and stronger while
        // the pointer is on it or it is held, so it reads as something to grab.
        let active = self.divider_hover || self.divider_drag;
        let hairline = if active {
            px(DIVIDER_ACTIVE_PX)
        } else {
            px(crate::chrome::HAIRLINE_PX as f32)
        };
        let edge = if self.sidebar_top {
            Bounds::new(
                point(area.origin.x, area.origin.y + area.size.height - hairline),
                size(area.size.width, hairline),
            )
        } else {
            Bounds::new(
                point(area.origin.x + area.size.width - hairline, area.origin.y),
                size(hairline, area.size.height),
            )
        };
        window.paint_quad(fill(
            edge,
            crate::chrome::with_alpha(
                hex(&self.colors.gutter),
                if active {
                    0.9
                } else {
                    crate::chrome::HAIRLINE_ALPHA
                },
            ),
        ));
    }

    fn paint_panel(
        &self,
        area: Bounds<Pixels>,
        scale: f64,
        focused: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(s) = &self.search else { return };
        let line_h = px((self.line_h() * scale) as f32);
        let font_size = crate::glyph_size::zoomed(
            self.metrics.font_px * SEARCH_LABEL_FONT_SCALE,
            scale,
            window,
        );
        let f = self.metrics.font();
        let fg = hex(&self.colors.foreground);
        let dim = hex(&self.colors.gutter);
        let sel_bg = hex(&self.colors.selection);
        let sel_fg = hex(&self.colors.selection_text);
        window.paint_quad(fill(area, hex(&self.colors.background)));
        let pad = px((PAD_X * scale) as f32);
        let row_h = line_h * SEARCH_ROW_HEIGHT_SCALE as f32;
        let label_w = px((self.metrics.cell_w * SEARCH_LABEL_COLS * scale) as f32);
        let label_cw_px = self.metrics.cell_w * SEARCH_LABEL_FONT_SCALE * scale;
        let mut y = area.origin.y + px((SEARCH_PANEL_TOP_PAD_PX * scale) as f32);
        let rows: Vec<(&str, &Field, Focus)> = if s.replacing {
            vec![
                ("find", &self.query, Focus::Query),
                ("replace", &self.replacement, Focus::Replace),
            ]
        } else {
            vec![("find", &self.query, Focus::Query)]
        };
        for (label, field, which) in rows {
            let l = crate::text::shape(window, label, font_size, &f, dim);
            let _ = l.paint(point(area.origin.x + pad, y), row_h, window, cx);
            let active = self.focus == which && focused;
            let field_b = Bounds::new(
                point(
                    area.origin.x + pad + label_w,
                    y + px(FIELD_ROW_INSET_PX as f32),
                ),
                size(
                    area.size.width - pad * 2. - label_w - px(find_right_w(label_cw_px) as f32),
                    row_h - px(FIELD_ROW_INSET_TOTAL_PX as f32),
                ),
            );
            window.paint_quad(
                outline(
                    field_b,
                    crate::chrome::with_alpha(if active { fg } else { dim }, FIELD_BORDER_ALPHA),
                    gpui::BorderStyle::Solid,
                )
                .border_widths(px(crate::chrome::HAIRLINE_PX as f32)),
            );
            // Three pieces, measured separately, so the selection's ground
            // covers only the selected part and the caret sits where the
            // caret is rather than at the end.
            let (before, selected, after) = if field.text.is_empty() && !active {
                (String::new(), String::new(), String::new())
            } else {
                field.parts()
            };
            let x0 = field_b.origin.x + px(FIELD_TEXT_PAD_PX as f32);
            let ty = y + px(FIELD_ROW_INSET_PX as f32);
            let th = row_h - px(FIELD_ROW_INSET_TOTAL_PX as f32);
            let mut x = x0;
            if !before.is_empty() {
                let line = crate::text::shape(window, &before, font_size, &f, fg);
                let _ = line.paint(point(x, ty), th, window, cx);
                x += line.width;
            }
            if !selected.is_empty() {
                let line = crate::text::shape(window, &selected, font_size, &f, sel_fg);
                window.paint_quad(fill(
                    Bounds::new(
                        point(x, field_b.origin.y + px(SELECTION_BG_INSET_PX as f32)),
                        size(
                            line.width,
                            field_b.size.height - px(SELECTION_BG_INSET_TOTAL_PX as f32),
                        ),
                    ),
                    sel_bg,
                ));
                let _ = line.paint(point(x, ty), th, window, cx);
                x += line.width;
            } else if active {
                window.paint_quad(fill(
                    Bounds::new(
                        point(x, field_b.origin.y + px(CARET_TOP_INSET_PX as f32)),
                        size(
                            px(CARET_WIDTH_PX as f32),
                            field_b.size.height - px(CARET_HEIGHT_INSET_PX as f32),
                        ),
                    ),
                    fg,
                ));
            }
            if !after.is_empty() {
                let line = crate::text::shape(window, &after, font_size, &f, fg);
                let _ = line.paint(point(x, ty), th, window, cx);
            }
            if which == Focus::Query {
                let count = match (&s.error, s.current, s.matches.len()) {
                    // Fits the count column (`SEARCH_COUNT_COLS`).
                    (Some(_), _, _) => "bad regex".into(),
                    (None, _, 0) if s.query.is_empty() => String::new(),
                    (None, _, 0) => "no matches".into(),
                    (None, Some(i), n) => format!("{} of {n}", i + 1),
                    (None, None, n) => format!("{n}"),
                };
                let count_fg = if s.error.is_some() {
                    hex(&self.colors.foreground)
                } else {
                    dim
                };
                let c = crate::text::shape(window, &count, font_size, &f, count_fg);
                let _ = c.paint(
                    point(area.origin.x + area.size.width - pad - c.width, y),
                    row_h,
                    window,
                    cx,
                );
                // The toggles, an engaged one on the selection's ground.
                let on = |t: FindToggle| match t {
                    FindToggle::Regex => s.regex,
                    FindToggle::MatchCase => s.match_case,
                    FindToggle::WholeWord => s.whole_word,
                    FindToggle::InSelection => s.scope.is_some(),
                };
                for (t, left, right) in find_toggle_rects(
                    f64::from(f32::from(area.origin.x)),
                    f64::from(f32::from(area.size.width)),
                    f64::from(f32::from(pad)),
                    label_cw_px,
                ) {
                    let label = FIND_TOGGLES
                        .iter()
                        .find(|(k, _)| *k == t)
                        .map_or("", |(_, l)| l);
                    let b = Bounds::new(
                        point(px(left as f32), y + px(FIELD_ROW_INSET_PX as f32)),
                        size(
                            px((right - left) as f32),
                            row_h - px(FIELD_ROW_INSET_TOTAL_PX as f32),
                        ),
                    );
                    if on(t) {
                        window.paint_quad(fill(
                            b,
                            crate::chrome::with_alpha(sel_bg, FIND_TOGGLE_ON_ALPHA),
                        ));
                    }
                    let l = crate::text::shape(
                        window,
                        label,
                        font_size,
                        &f,
                        if on(t) { fg } else { dim },
                    );
                    let _ = l.paint(
                        point(b.origin.x + (b.size.width - l.width) / 2., y),
                        row_h,
                        window,
                        cx,
                    );
                }
            } else if let Some(note) = &self.find_note {
                let c = crate::text::shape(window, note, font_size, &f, dim);
                let _ = c.paint(
                    point(area.origin.x + area.size.width - pad - c.width, y),
                    row_h,
                    window,
                    cx,
                );
            }
            y += row_h;
        }
        let hairline = px(crate::chrome::HAIRLINE_PX as f32);
        window.paint_quad(fill(
            Bounds::new(
                point(area.origin.x, area.origin.y + area.size.height - hairline),
                size(area.size.width, hairline),
            ),
            crate::chrome::with_alpha(dim, crate::chrome::HAIRLINE_ALPHA),
        ));
    }
}

/// One buffer's side of a language-server connection: the shared client, this
/// file's uri, the text version the server was last told, the completion
/// asked for and the last answer. Dropping it tells the server the file closed.
struct LspState {
    client: std::sync::Arc<infiniterm_editor::lsp::Client>,
    uri: String,
    synced: Option<u64>,
    request: Option<LspRequest>,
    items: Option<(u64, usize, Vec<infiniterm_editor::lsp::Item>)>,
}

#[derive(Clone, Copy)]
struct LspRequest {
    id: u64,
    version: u64,
    cursor: usize,
}

impl Drop for LspState {
    fn drop(&mut self) {
        self.client.close(&self.uri);
    }
}

/// What the language server has to say for the caret's state right now.
enum LspAnswer {
    /// Nothing: off, no server for this language, or it has no items for
    /// the typed word. The popup falls back to words.
    None,
    /// Asked and waiting; the popup stays as it was.
    Waiting,
    Offer(Offer),
}

/// The popup for the server's items: the word being typed filters them, the
/// closest first, up to the popup's limit. `None` when nothing is left.
fn lsp_popup(items: &[infiniterm_editor::lsp::Item], text: &str, cursor: usize) -> Option<Offer> {
    use infiniterm_core::complete::{Completion, MAX_ITEMS};
    let typed: Vec<char> = text
        .chars()
        .take(cursor)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    let prefix: String = typed.iter().rev().collect();
    let mut scored: Vec<(f64, &infiniterm_editor::lsp::Item)> = items
        .iter()
        .filter_map(|i| {
            infiniterm_core::fuzzy::fuzzy_match(&prefix, &i.label).map(|m| (m.score, i))
        })
        .collect();
    // Stable, so equal scores keep the server's own order.
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.truncate(MAX_ITEMS);
    if scored.is_empty() {
        return None;
    }
    Some(Offer {
        typed: typed.len(),
        items: scored
            .into_iter()
            .map(|(_, i)| Completion {
                label: i.label.clone(),
                insert: i.insert.clone(),
                detail: i.detail.clone(),
                doc: i.doc.clone(),
            })
            .collect(),
        enter_accepts: false,
    })
}

/// What `EditorBody::format_buffer` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatOutcome {
    /// The language has no formatter (and none was set): nothing to say.
    NoFormatter,
    Unchanged,
    Changed,
    /// The formatter was missing, failed, printed nothing or timed out.
    Failed(String),
}

/// The find panel's right column in world px, `cw` being one column of the
/// panel's label font: the toggle buttons, a column of air, the count.
fn find_right_w(cw: f64) -> f64 {
    let toggles: f64 = FIND_TOGGLES
        .iter()
        .map(|(_, l)| l.chars().count() as f64 + SEARCH_TOGGLE_PAD_COLS)
        .sum();
    (toggles + 1. + SEARCH_COUNT_COLS) * cw
}

/// Where each toggle button sits, as `(toggle, left, right)` in world px,
/// for a panel `x` to `x + w` wide with `pad` of margin: packed against the
/// count, which is against the right margin.
fn find_toggle_rects(x: f64, w: f64, pad: f64, cw: f64) -> Vec<(FindToggle, f64, f64)> {
    let mut right = x + w - pad - SEARCH_COUNT_COLS * cw;
    let mut out = Vec::with_capacity(FIND_TOGGLES.len());
    for (t, label) in FIND_TOGGLES.iter().rev() {
        let width = (label.chars().count() as f64 + SEARCH_TOGGLE_PAD_COLS) * cw;
        out.push((*t, right - width, right));
        right -= width;
    }
    out.reverse();
    out
}

fn parent_of(path: &str) -> String {
    infiniterm_core::paths::parent_dir(path)
}

/// The tree's folders for `source`, made when first asked for and again if the
/// source is no longer the one they were made for. A free function over two
/// fields, so a tree call can borrow `self.tree` beside it.
fn host_dirs<'a>(dirs: &'a mut Option<HostDirs>, source: &Arc<dyn FileSource>) -> &'a mut HostDirs {
    if !dirs.as_ref().is_some_and(|d| d.is_for(source)) {
        *dirs = Some(HostDirs::new(source.clone()));
    }
    dirs.as_mut().expect("made just above")
}

pub(crate) fn list_dir(dir: &str) -> Vec<Entry> {
    match dir_list(dir) {
        Ok(entries) => entries
            .into_iter()
            .map(|e| Entry {
                name: e.name,
                path: e.path.to_string_lossy().into_owned(),
                is_dir: e.is_dir,
            })
            .collect(),
        Err(e) => {
            eprintln!("[infiniterm/warn] explorer: {e}");
            vec![]
        }
    }
}

impl CardBody for EditorBody {
    fn paint(
        &mut self,
        bounds: Bounds<Pixels>,
        scale: f64,
        focused: bool,
        now: f64,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dirty = false;
        self.painted_focused = focused;
        self.painted_phase = self.blink_on(now);
        let world = Size {
            w: f32::from(bounds.size.width) as f64 / scale,
            h: f32::from(bounds.size.height) as f64 / scale,
        };
        let bg = hex(&self.colors.background);
        window.paint_quad(crate::chrome::card_body_quad(cx, bounds, bg));
        let font_size = crate::glyph_size::zoomed(self.metrics.font_px, scale, window);
        let line_h = px((self.line_h() * scale) as f32);
        let cell_w = px((self.metrics.cell_w * scale) as f32);
        let legible = font_size >= crate::chrome::legible_font_px(window.scale_factor());
        let s = |v: f64| px((v * scale) as f32);

        // The tree, beside or above.
        if self.tree.is_some() {
            let area = if self.sidebar_top {
                Bounds::new(bounds.origin, size(bounds.size.width, s(self.sidebar_w)))
            } else {
                Bounds::new(bounds.origin, size(s(self.sidebar_w), bounds.size.height))
            };
            if legible {
                self.paint_tree(area, scale, focused, window, cx);
            }
        }
        let (t_origin, t_size) = self.text_area(world);
        let area = Bounds::new(
            point(
                bounds.origin.x + s(t_origin.x),
                bounds.origin.y + s(t_origin.y),
            ),
            size(s(t_size.w), s(t_size.h)),
        );
        if let Some(path) = self.image.clone() {
            self.world = world;
            self.paint_image(&path, area, scale, window, cx);
            return;
        }
        if self.search.is_some() && legible {
            let panel = Bounds::new(
                point(area.origin.x, area.origin.y - s(self.panel_h())),
                size(area.size.width, s(self.panel_h())),
            );
            self.paint_panel(panel, scale, focused, window, cx);
        }
        // The text, gutter and carets are cut at the text area's edge: with the
        // file tree beside it, a line scrolled right would be drawn over the tree.
        window.with_content_mask(Some(gpui::ContentMask { bounds: area }), |window| {
            let rows_visible = ((t_size.h - PAD_Y * 2.) / self.line_h()).floor().max(1.) as usize;
            self.set_rows_visible(rows_visible);
            self.world = world;
            let gutter_w = s(self.gutter_w());
            let origin = point(area.origin.x + s(PAD_X), area.origin.y + s(PAD_Y));
            let text_x = origin.x + gutter_w - s(self.scroll_x);
            let fg = hex(&self.colors.foreground);
            let gutter_fg = hex(&self.colors.gutter);
            let sel_bg = hex(&self.colors.selection);
            let sel_fg = hex(&self.colors.selection_text);
            let cursor_color = hex(&self.colors.cursor);
            let base = self.metrics.font();
            let cols = self.cols_visible(world);
            let vrows = self.visual_rows(cols, rows_visible);
            let first = vrows.first().map(|r| r.line).unwrap_or(0);
            let last = vrows.last().map(|r| r.line + 1).unwrap_or(first);
            let cursor = self.buffer.cursor();
            let cursor_line = self.buffer.line_of(cursor);
            let selection = self.buffer.selection();
            // Every cursor's own selection (Batch 2, 2026-09-25), the primary's
            // included; `selection` above stays the primary's alone for the
            // active-line wash below, which only makes sense for one caret.
            let all_ranges: Vec<_> = self
                .buffer
                .all_selections()
                .iter()
                .filter_map(|(c, a)| a.map(|a| a.min(*c)..a.max(*c)))
                .collect();
            let bracket = self.buffer.matching_bracket();
            let matches: Vec<(usize, usize)> = self
                .search
                .as_ref()
                .map(|s| s.matches.clone())
                .unwrap_or_default();
            let current_match = self.search.as_ref().and_then(|s| s.current_range());
            // The gutter's separator.
            window.paint_quad(fill(
                Bounds::new(
                    point(
                        origin.x + gutter_w - s(GUTTER_SEPARATOR_OFFSET_PX),
                        area.origin.y,
                    ),
                    size(px(crate::chrome::HAIRLINE_PX as f32), area.size.height),
                ),
                crate::chrome::with_alpha(gutter_fg, crate::chrome::HAIRLINE_ALPHA),
            ));
            // Byte offsets of the lines shown, for the spans, which are bytes.
            let spans: Vec<Span> = self.spans_for().to_vec();
            let (gutter_marks, gutter_deleted): (Vec<GutterMark>, Vec<usize>) = {
                let (m, d) = self.gutter_for();
                (m.to_vec(), d.to_vec())
            };
            // The line numbers and git marks, outside the text's clip below, so
            // scrolled text never runs under them.
            for (row_i, vrow) in vrows.iter().enumerate() {
                let line_no = vrow.line;
                let y = origin.y + line_h * row_i as f32;
                // A diff's gutter is its own (two number columns, a sign,
                // blame); it has no git marks of the ordinary kind.
                if self.diff.is_some() {
                    if vrow.a == 0 {
                        self.paint_diff_gutter(
                            line_no, origin, y, gutter_w, scale, legible, window, cx,
                        );
                    }
                    continue;
                }
                if legible && vrow.a == 0 {
                    let num = (line_no + 1).to_string();
                    let l = crate::text::shape(window, &num, font_size, &base, gutter_fg);
                    let _ = l.paint(
                        point(origin.x + gutter_w - s(GUTTER_EXTRA_PAD_PX) - l.width, y),
                        line_h,
                        window,
                        cx,
                    );
                }
                if vrow.a == 0 {
                    let mark_x =
                        origin.x + gutter_w - s(GUTTER_EXTRA_PAD_PX) + s(GUTTER_MARK_INSET_PX);
                    if let Some(mark) = gutter_marks
                        .get(line_no)
                        .filter(|m| **m != GutterMark::Clean)
                    {
                        let color = hex(match mark {
                            GutterMark::Added => GUTTER_MARK_ADDED,
                            GutterMark::Modified => GUTTER_MARK_MODIFIED,
                            GutterMark::Clean => unreachable!(),
                        });
                        window.paint_quad(fill(
                            Bounds::new(point(mark_x, y), size(s(GUTTER_MARK_W_PX), line_h)),
                            color,
                        ));
                    }
                    let deleted_before_this = gutter_deleted.contains(&(line_no + 1))
                        || (line_no == 0 && gutter_deleted.contains(&0));
                    if deleted_before_this {
                        window.paint_quad(fill(
                            Bounds::new(
                                point(mark_x, y),
                                size(s(GUTTER_MARK_W_PX) * 2., s(GUTTER_MARK_DELETED_H_PX)),
                            ),
                            hex(GUTTER_MARK_DELETED),
                        ));
                    }
                }
            }
            // The polish set (#778), each worked out only when it is on, and
            // only for legible text: at overview zoom there is nothing to read.
            let polish = legible && self.diff.is_none();
            let occurrence =
                (polish && self.highlight_occurrences && self.buffer.cursor_count() == 1)
                    .then(|| self.occurrence_needle())
                    .flatten();
            let line_count = self.buffer.line_count();
            let guide_unit = if polish && self.indent_guides {
                self.guide_unit()
            } else {
                0
            };
            let active_guide = (guide_unit > 0)
                .then(|| {
                    decor::active_guide(cursor_line, guide_unit, line_count, |l| {
                        (l < line_count).then(|| self.buffer.line(l))
                    })
                })
                .flatten();
            let sticky = if polish && self.sticky_scroll && first > 0 {
                self.sticky_lines(first)
            } else {
                vec![]
            };
            let dots = polish && self.whitespace_in_selection;
            // The text, selection and carets are cut at the gutter's right edge:
            // scrolled right, a line starts left of the text area.
            let text_mask = Bounds::new(
                point(origin.x + gutter_w, area.origin.y),
                size(area.size.width - s(PAD_X) - gutter_w, area.size.height),
            );
            window.with_content_mask(Some(gpui::ContentMask { bounds: text_mask }), |window| {
                if legible {
                    for &col in &self.rulers {
                        window.paint_quad(fill(
                            Bounds::new(
                                point(text_x + cell_w * col as f32, area.origin.y),
                                size(px(crate::chrome::HAIRLINE_PX as f32), area.size.height),
                            ),
                            crate::chrome::with_alpha(fg, RULER_ALPHA),
                        ));
                    }
                }
                let mut span_i = 0;
                // Runs for the line being drawn, built once per line and sliced
                // per visual row.
                let mut line_runs: Option<(usize, Vec<TextRun>)> = None;
                for (row_i, vrow) in vrows.iter().enumerate() {
                    let line_no = vrow.line;
                    let y = origin.y + line_h * row_i as f32;
                    let line_text = self.buffer.line(line_no);
                    let line_start = self.buffer.line_start(line_no);
                    let line_len = line_text.chars().count();
                    // This row's char range in the buffer.
                    let row_start = line_start + vrow.a;
                    let row_end = line_start + vrow.b;
                    let row_len = vrow.b - vrow.a;
                    // A diff's wash (or the rules round an "N unchanged lines"
                    // line) goes first, under everything else.
                    if self.diff.is_some() {
                        self.paint_diff_back(
                            line_no,
                            origin.x + gutter_w,
                            y,
                            area.size.width,
                            line_h,
                            window,
                        );
                    }
                    // The active line wash, gutter, selection, matches, then the text.
                    if self.highlight_line
                        && line_no == cursor_line
                        && selection.is_none()
                        && self.buffer.cursor_count() == 1
                    {
                        window.paint_quad(fill(
                            Bounds::new(
                                point(origin.x + gutter_w, y),
                                size(area.size.width, line_h),
                            ),
                            crate::chrome::with_alpha(
                                gpui::rgb(0x808080).into(),
                                ACTIVE_LINE_ALPHA,
                            ),
                        ));
                    }
                    // Indent guides, on a line's first row only: a wrapped
                    // row is the same line carried on.
                    if guide_unit > 0 && vrow.a == 0 {
                        let depth = decor::guide_depth(line_no, |l| {
                            (l < line_count).then(|| self.buffer.line(l))
                        });
                        for col in decor::guide_columns(depth, guide_unit) {
                            let active = active_guide
                                .as_ref()
                                .is_some_and(|(c, lines)| *c == col && lines.contains(&line_no));
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(text_x + cell_w * col as f32, y),
                                    size(px(crate::chrome::HAIRLINE_PX as f32), line_h),
                                ),
                                crate::chrome::with_alpha(
                                    fg,
                                    if active {
                                        GUIDE_ACTIVE_ALPHA
                                    } else {
                                        GUIDE_ALPHA
                                    },
                                ),
                            ));
                        }
                    }
                    // A folded block: a chip after the header's text says lines are
                    // hidden under it.
                    if legible
                        && self.buffer.has_folds()
                        && vrow.a + row_len == line_len
                        && self.buffer.is_fold_header(line_no)
                    {
                        let chip_x = text_x + cell_w * (row_len as f32 + 1.);
                        let chip = Bounds::new(
                            point(chip_x, y + line_h * 0.2),
                            size(cell_w * FOLD_CHIP_CELLS, line_h * 0.6),
                        );
                        window
                            .paint_quad(fill(chip, crate::chrome::with_alpha(fg, FOLD_CHIP_ALPHA)));
                    }
                    // A range of buffer chars as a quad on this row.
                    let range_quad = |a: usize, b: usize, color: Hsla, window: &mut Window| {
                        let a = a.max(row_start).min(row_end) - row_start;
                        let b = b.max(row_start).min(row_end + 1) - row_start;
                        if b > a {
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(text_x + cell_w * a as f32, y),
                                    size(cell_w * (b - a) as f32, line_h),
                                ),
                                color,
                            ));
                        }
                    };
                    for (a, b) in &matches {
                        if *b > row_start && *a <= row_end {
                            let strong = current_match == Some((*a, *b));
                            range_quad(
                                *a,
                                *b,
                                crate::chrome::with_alpha(
                                    sel_bg,
                                    if strong { 1. } else { MATCH_DIM_ALPHA },
                                ),
                                window,
                            );
                        }
                    }
                    if let Some((needle, whole_word)) = &occurrence {
                        let n = needle.chars().count();
                        for i in decor::occurrences(&line_text, needle, *whole_word) {
                            range_quad(
                                line_start + i,
                                line_start + i + n,
                                crate::chrome::with_alpha(fg, OCCURRENCE_ALPHA),
                                window,
                            );
                        }
                    }
                    for sel in &all_ranges {
                        if sel.end > row_start && sel.start <= row_end {
                            range_quad(sel.start, sel.end, sel_bg, window);
                        }
                    }
                    // A selected space is a dot. A tab moves the columns
                    // after it (see the caret's show-through below), so a
                    // line with one gets none rather than misplaced ones.
                    if dots && !all_ranges.is_empty() && !line_text.contains('\t') {
                        let d = (cell_w * WHITESPACE_DOT_RATIO).max(px(1.));
                        for (i, ch) in line_text.chars().enumerate().skip(vrow.a).take(row_len) {
                            let at = line_start + i;
                            if ch == ' ' && all_ranges.iter().any(|r| r.contains(&at)) {
                                window.paint_quad(fill(
                                    Bounds::new(
                                        point(
                                            text_x
                                                + cell_w * (i - vrow.a) as f32
                                                + (cell_w - d) / 2.,
                                            y + (line_h - d) / 2.,
                                        ),
                                        size(d, d),
                                    ),
                                    crate::chrome::with_alpha(sel_fg, WHITESPACE_DOT_ALPHA),
                                ));
                            }
                        }
                    }
                    if let Some((a, b)) = bracket {
                        for i in [a, b] {
                            if i >= row_start && i < row_end {
                                window.paint_quad(
                                    outline(
                                        Bounds::new(
                                            point(text_x + cell_w * (i - row_start) as f32, y),
                                            size(cell_w, line_h),
                                        ),
                                        crate::chrome::with_alpha(fg, BRACKET_ALPHA),
                                        gpui::BorderStyle::Solid,
                                    )
                                    .border_widths(px(crate::chrome::HAIRLINE_PX as f32)),
                                );
                            }
                        }
                    }
                    if line_text[..].trim().is_empty() || row_len == 0 {
                        continue;
                    }
                    if !legible {
                        // Texture in place of glyphs, as the terminal does.
                        let bar_h = (line_h * crate::chrome::TEXTURE_BAR_HEIGHT_RATIO)
                            .max(px(crate::chrome::HAIRLINE_PX as f32));
                        let by = y + (line_h - bar_h) / 2.;
                        let mut start: Option<usize> = None;
                        let chars: Vec<char> =
                            line_text.chars().skip(vrow.a).take(row_len).collect();
                        for (i, ch) in chars.iter().enumerate() {
                            match (ch.is_whitespace(), start) {
                                (false, None) => start = Some(i),
                                (true, Some(s)) => {
                                    window.paint_quad(fill(
                                        Bounds::new(
                                            point(text_x + cell_w * s as f32, by),
                                            size(cell_w * (i - s) as f32, bar_h),
                                        ),
                                        crate::chrome::with_alpha(
                                            fg,
                                            crate::chrome::TEXTURE_BAR_ALPHA,
                                        ),
                                    ));
                                    start = None;
                                }
                                _ => {}
                            }
                        }
                        if let Some(s) = start {
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(text_x + cell_w * s as f32, by),
                                    size(cell_w * (chars.len() - s) as f32, bar_h),
                                ),
                                crate::chrome::with_alpha(fg, crate::chrome::TEXTURE_BAR_ALPHA),
                            ));
                        }
                        continue;
                    }
                    // Runs from the spans that fall inside this line.
                    if line_runs.as_ref().map(|(l, _)| *l) != Some(line_no) {
                        // From the rope. This used to come from a byte scan of the
                        // whole text that stopped at the last line it had collected,
                        // and fell back to 0 for anything past it: a line scrolled
                        // into view beyond that point was highlighted with
                        // whole-buffer span offsets measured from the file's start,
                        // which made runs longer than the line, which made gpui
                        // slice past the end of the string and ABORT the app.
                        let byte_start = self.buffer.line_byte_start(line_no);
                        let byte_end = byte_start + line_text.len();
                        while span_i < spans.len() && spans[span_i].end <= byte_start {
                            span_i += 1;
                        }
                        let mut runs: Vec<TextRun> = vec![];
                        let mut pos = 0; // byte offset within the line
                        let mut j = span_i;
                        let push =
                            |runs: &mut Vec<TextRun>, len: usize, color: Hsla, italic: bool| {
                                if len == 0 {
                                    return;
                                }
                                let mut f = base.clone();
                                if italic {
                                    f.style = FontStyle::Italic;
                                }
                                runs.push(TextRun {
                                    len,
                                    font: f,
                                    color,
                                    background_color: None,
                                    underline: None,
                                    strikethrough: None,
                                });
                            };
                        while j < spans.len() && spans[j].start < byte_end {
                            let sp = &spans[j];
                            let a = sp.start.max(byte_start) - byte_start;
                            let b = sp.end.min(byte_end) - byte_start;
                            if a > pos {
                                push(&mut runs, a - pos, fg, false);
                                pos = a;
                            }
                            if b > pos {
                                let (color, italic) = match self.rule_for(sp.capture) {
                                    Some(r) => (hex(&r.color), r.italic),
                                    None => (fg, false),
                                };
                                push(&mut runs, b - pos, color, italic);
                                pos = b;
                            }
                            j += 1;
                        }
                        if pos < line_text.len() {
                            push(&mut runs, line_text.len() - pos, fg, false);
                        }
                        // A diff's "N unchanged lines" is not code: the gutter's colour.
                        if self.diff_is_placeholder(line_no) {
                            runs = vec![TextRun {
                                len: line_text.len(),
                                font: base.clone(),
                                color: gutter_fg,
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            }];
                        }
                        // gpui indexes the string BY these lengths and panics if they
                        // do not add up, which aborts the process rather than drawing
                        // a line wrong. Nothing that only paints should be able to do
                        // that, so the invariant is enforced here rather than hoped
                        // for: see `fit_runs`.
                        fit_runs(&mut runs, &line_text);
                        // Selected text takes the selection colour, split at the edges.
                        if let Some(sel) = &selection {
                            if sel.end > line_start && sel.start < line_start + line_len {
                                let a = sel.start.max(line_start) - line_start;
                                let b = sel.end.min(line_start + line_len) - line_start;
                                let (ba, bb) =
                                    (char_to_byte(&line_text, a), char_to_byte(&line_text, b));
                                runs = recolor(runs, ba, bb, sel_fg);
                            }
                        }
                        line_runs = Some((line_no, runs));
                    }
                    let runs = &line_runs.as_ref().unwrap().1;
                    let (ba, bb) = (
                        char_to_byte(&line_text, vrow.a),
                        char_to_byte(&line_text, vrow.b),
                    );
                    let shown = &line_text[ba..bb];
                    let mut row_runs = slice_runs(runs, ba, bb);
                    // Italic in a line of one colour (`text::separate_font_runs`).
                    crate::text::separate_font_runs(&mut row_runs);
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    use std::hash::{Hash, Hasher};
                    shown.hash(&mut hasher);
                    f32::from(font_size).to_bits().hash(&mut hasher);
                    for r in &row_runs {
                        (
                            r.len,
                            r.color.h.to_bits(),
                            r.color.s.to_bits(),
                            r.color.l.to_bits(),
                            r.font.style == FontStyle::Italic,
                        )
                            .hash(&mut hasher);
                    }
                    let key = hasher.finish();
                    let cache_key = (line_no, vrow.a);
                    let shaped = match self.shaped.get(&cache_key) {
                        Some((k, line)) if *k == key => line.clone(),
                        _ => {
                            let line = window.text_system().shape_line(
                                SharedString::from(shown.to_string()),
                                font_size,
                                &row_runs,
                                None,
                            );
                            self.shaped.insert(cache_key, (key, line.clone()));
                            line
                        }
                    };
                    let _ = shaped.paint(point(text_x, y), line_h, window, cx);
                    // Misspelled words (#850): a wavy line along the bottom of
                    // the cells, in the row's part of each word.
                    if self.spellcheck {
                        let thickness = s(SPELL_UNDERLINE_PX).max(px(1.));
                        let style = gpui::UnderlineStyle {
                            thickness,
                            color: Some(hex(&self.colors.misspelled)),
                            wavy: true,
                        };
                        for r in self.spell.ranges(line_no, &line_text) {
                            let a = r.start.max(vrow.a);
                            let b = r.end.min(vrow.b);
                            if b > a {
                                window.paint_underline(
                                    point(
                                        text_x + cell_w * (a - vrow.a) as f32,
                                        y + line_h - thickness * 3.,
                                    ),
                                    cell_w * (b - a) as f32,
                                    &style,
                                );
                            }
                        }
                    }
                }
                // The cursor: a block 0.6 em wide in the cursor colour, on when
                // focused and the blink says so; hollow when the card is not
                // focused. One per cursor (Batch 2, 2026-09-25); `painted_caret`,
                // the IME candidate window's anchor, stays the PRIMARY's alone —
                // an input method has one caret to sit beside, not several.
                self.painted_caret = None;
                let mut glided = false;
                if self.focus != Focus::Tree {
                    let primary = self.buffer.cursor();
                    for (pos, _) in self.buffer.all_selections() {
                        let line = self.buffer.line_of(pos);
                        let col = self.buffer.col_of(pos);
                        let Some(row_i) = vrows.iter().position(|r| {
                            r.line == line
                                && col >= r.a
                                && (col < r.b
                                    || (col == r.b
                                        && r.b == self.buffer.line(r.line).chars().count()))
                        }) else {
                            continue;
                        };
                        let vcol = col - vrows[row_i].a;
                        let y = origin.y + line_h * row_i as f32;
                        // The block glides; the IME's cell below stays put.
                        let (mut gx, mut gy) = (text_x + cell_w * vcol as f32, y);
                        if pos == primary && self.smooth_caret && self.buffer.cursor_count() == 1 {
                            glided = true;
                            let world = |p: Pixels| f32::from(p) as f64 / scale;
                            let (ox, oy) = self.caret_glide_offset(
                                pos,
                                world(gx - origin.x),
                                world(gy - origin.y),
                                now,
                            );
                            gx += px((ox * scale) as f32);
                            gy += px((oy * scale) as f32);
                        }
                        let rect = Bounds::new(
                            point(gx, gy),
                            size(
                                px((self.metrics.font_px * CURSOR_BLOCK_WIDTH_RATIO * scale)
                                    as f32)
                                .max(px(crate::chrome::HAIRLINE_PX as f32)),
                                line_h,
                            ),
                        );
                        if pos == primary {
                            // The cell the caret is in, for the input method's
                            // candidate window and the marked text drawn over it
                            // (`caret_bounds`).
                            self.painted_caret = Some(Bounds::new(
                                point(text_x + cell_w * vcol as f32, y),
                                size(cell_w, line_h),
                            ));
                        }
                        if focused && self.focus == Focus::Buffer {
                            if self.painted_phase {
                                window.paint_quad(fill(
                                    rect,
                                    crate::chrome::with_alpha(cursor_color, CURSOR_ALPHA),
                                ));
                                // The caret is a block painted over the text,
                                // so the letter under it is drawn again in the
                                // cursor text colour (#343). A line with a tab
                                // has its columns moved by the expansion, so
                                // it keeps the show-through.
                                let text = self.buffer.line(line);
                                // Mid-glide the block is not over its letter.
                                let gliding = pos == primary && self.caret_glide.is_some();
                                if !text.contains('\t') && !gliding {
                                    if let Some(ch) = text.chars().nth(col) {
                                        if !ch.is_whitespace() {
                                            let one = SharedString::from(ch.to_string());
                                            let run = TextRun {
                                                len: one.len(),
                                                font: base.clone(),
                                                color: hex(&self.colors.cursor_text),
                                                background_color: None,
                                                underline: None,
                                                strikethrough: None,
                                            };
                                            let glyph = window.text_system().shape_line(
                                                one,
                                                font_size,
                                                &[run],
                                                None,
                                            );
                                            let _ = glyph.paint(
                                                point(text_x + cell_w * vcol as f32, y),
                                                line_h,
                                                window,
                                                cx,
                                            );
                                        }
                                    }
                                }
                            }
                        } else {
                            window.paint_quad(
                                outline(
                                    rect,
                                    crate::chrome::with_alpha(cursor_color, CURSOR_ALPHA),
                                    gpui::BorderStyle::Solid,
                                )
                                .border_widths(px(
                                    (scale as f32).max(crate::chrome::HAIRLINE_PX as f32)
                                )),
                            );
                        }
                    }
                }
                // No glide drawn (off screen, the setting off, several
                // cursors): the next one starts fresh, not from a stale place.
                if !glided {
                    self.caret_drawn = None;
                    self.caret_glide = None;
                }
            });
            // Sticky scroll (#778): the open symbols' header lines over the
            // top rows, on the background, with a hairline under them.
            if !sticky.is_empty() {
                let band_h = origin.y - area.origin.y + line_h * sticky.len() as f32;
                window.paint_quad(fill(
                    Bounds::new(area.origin, size(area.size.width, band_h)),
                    bg,
                ));
                for (i, &header) in sticky.iter().enumerate() {
                    let y = origin.y + line_h * i as f32;
                    let num = (header + 1).to_string();
                    let l = crate::text::shape(window, &num, font_size, &base, gutter_fg);
                    let _ = l.paint(
                        point(origin.x + gutter_w - s(GUTTER_EXTRA_PAD_PX) - l.width, y),
                        line_h,
                        window,
                        cx,
                    );
                    let text = self.buffer.line(header);
                    window.with_content_mask(
                        Some(gpui::ContentMask { bounds: text_mask }),
                        |window| {
                            let l = crate::text::shape(window, &text, font_size, &base, fg);
                            let _ = l.paint(point(text_x, y), line_h, window, cx);
                        },
                    );
                }
                let hair = px(crate::chrome::HAIRLINE_PX as f32);
                window.paint_quad(fill(
                    Bounds::new(
                        point(area.origin.x, area.origin.y + band_h - hair),
                        size(area.size.width, hair),
                    ),
                    crate::chrome::with_alpha(gutter_fg, crate::chrome::HAIRLINE_ALPHA),
                ));
            }
            // Keep the shaping cache to the visible lines.
            self.shaped.retain(|(l, _), _| *l >= first && *l < last);
            if legible {
                self.paint_completion(area, scale, window, cx);
            }
        });
        if legible {
            // Lines, not rows: a wrapped line takes several rows, so the thumb
            // is a little long on prose (shortcut; exact needs the whole
            // file's wrap, which is only computed for the visible rows).
            crate::scrollbar::paint(
                window,
                area,
                self.buffer.line_count(),
                self.rows_visible,
                self.scroll_line,
                hex(&self.colors.gutter),
            );
            self.paint_status(bounds, scale, window, cx);
        }
    }

    fn caret_bounds(&self) -> Option<Bounds<Pixels>> {
        self.painted_caret
    }

    fn key(&mut self, k: &Keystroke, now: f64, cx: &mut App) -> BodyAction {
        self.key_action(k, now, cx)
    }

    fn insert_text(&mut self, text: &str) {
        self.insert_composed(text, crate::now_ms());
    }

    fn mouse_down(
        &mut self,
        local: Point,
        button: gpui::MouseButton,
        modifiers: &gpui::Modifiers,
        clicks: usize,
    ) -> BodyAction {
        if button != gpui::MouseButton::Left {
            return BodyAction::None;
        }
        // The tree's divider: a press holds it, the moves resize the tree.
        if self.on_divider(local) {
            self.divider_drag = true;
            self.divider_hover = true;
            self.dirty = true;
            return BodyAction::None;
        }
        let world = self.world;
        // The status bar: its text selects like any text, a double-click
        // takes one field whole (the path, "Ln 3, Col 9"), Cmd+C copies it.
        if let Some(col) = self.status_col_at(local, world) {
            self.status_sel = if clicks >= 2 {
                let line = self.status_line(self.status_cols(world));
                Some(field_around(&line, col))
            } else {
                Some((col, col))
            };
            self.selecting_status = clicks < 2;
            self.dirty = true;
            return BodyAction::None;
        }
        if self.status_sel.take().is_some() {
            self.dirty = true;
        }
        // The tree.
        if let Some(tree) = &self.tree {
            let in_tree = if self.sidebar_top {
                local.y < self.sidebar_w
            } else {
                local.x < self.sidebar_w
            };
            if in_tree {
                let row = ((local.y - PAD_Y) / self.line_h()).floor().max(0.) as usize;
                self.tree_focused = true;
                self.focus = Focus::Tree;
                self.dirty = true;
                // A click on the list's heading only gives it the keys.
                let Some(row) = row.checked_sub(self.tree_head_rows()) else {
                    return BodyAction::None;
                };
                let index = row + tree.scroll;
                let dirs = host_dirs(&mut self.dirs, &self.source);
                let action = self
                    .tree
                    .as_mut()
                    .unwrap()
                    .toggle(index, &mut |d| dirs.list(d));
                // A clicked file opens and the tree keeps the keys, so the
                // arrows walk on from it (#776).
                return match action {
                    TreeAction::Open(path) => self.open_from_tree(path, crate::now_ms(), true),
                    _ => BodyAction::None,
                };
            }
        }
        let (t_origin, t_size) = self.text_area(world);
        if self.search.is_some() && local.y < t_origin.y {
            // The panel: the lower row is replace when it shows.
            let row_h = self.line_h() * SEARCH_ROW_HEIGHT_SCALE;
            let in_replace = self.search.as_ref().is_some_and(|s| s.replacing)
                && local.y - (t_origin.y - self.panel_h()) > row_h;
            if !in_replace {
                let cw = self.metrics.cell_w * SEARCH_LABEL_FONT_SCALE;
                let hit = find_toggle_rects(t_origin.x, t_size.w, PAD_X, cw)
                    .into_iter()
                    .find(|(_, l, r)| local.x >= *l && local.x < *r);
                if let Some((t, _, _)) = hit {
                    self.toggle_find(t);
                    return BodyAction::None;
                }
            }
            self.focus = if in_replace {
                Focus::Replace
            } else {
                Focus::Query
            };
            self.dirty = true;
            return BodyAction::None;
        }
        self.focus = Focus::Buffer;
        self.tree_focused = false;
        self.completion = None;
        let idx = self.index_at(local, world);
        // A click in the line-number gutter folds or opens that line's block.
        if local.x - t_origin.x - PAD_X < self.gutter_w() {
            self.buffer.toggle_fold_line(self.buffer.line_of(idx));
            self.dirty = true;
            return BodyAction::None;
        }
        // A plain click is a reset to one cursor; Cmd+Click manages
        // `extra` itself below and must not be collapsed out from under.
        if !modifiers.platform {
            self.buffer.collapse_to_primary();
        }
        match clicks {
            2 => {
                let r = self.buffer.word_at(idx);
                self.buffer.select_range(r);
            }
            n if n >= 3 => {
                let r = self.buffer.line_range(idx);
                self.buffer.select_range(r);
            }
            _ => {
                if modifiers.platform {
                    // Cmd+Click: a cursor added (or, on an existing one,
                    // removed), not a drag, so the primary's selection is
                    // left alone.
                    self.buffer.add_cursor_at(idx);
                    self.selecting = false;
                } else if modifiers.shift {
                    self.buffer.select_to(idx);
                    self.selecting = true;
                } else {
                    let far = self
                        .buffer
                        .line_of(idx)
                        .abs_diff(self.buffer.line_of(self.buffer.cursor()));
                    if far >= JUMP_CLICK_LINES {
                        self.note_jump();
                    }
                    self.buffer.set_cursor(idx);
                    self.selecting = true;
                }
            }
        }
        self.blink_epoch = crate::now_ms();
        self.dirty = true;
        BodyAction::None
    }

    fn mouse_up(
        &mut self,
        _local: Point,
        _button: gpui::MouseButton,
        _modifiers: &gpui::Modifiers,
    ) {
        self.selecting = false;
        self.selecting_status = false;
        if self.divider_drag {
            self.divider_drag = false;
            self.dirty = true;
        }
    }

    fn mouse_leave(&mut self) {
        if self.divider_hover && !self.divider_drag {
            self.divider_hover = false;
            self.dirty = true;
        }
    }

    fn mouse_move(&mut self, local: Point, _modifiers: &gpui::Modifiers) {
        if self.divider_drag {
            self.events.push(EditorEvent::Sidebar(self.across(local)));
            self.dirty = true;
            return;
        }
        let over = self.on_divider(local);
        if over != self.divider_hover {
            self.divider_hover = over;
            self.dirty = true;
        }
        if self.selecting_status {
            let (o, _) = self.text_area(self.world);
            let col = ((local.x - o.x - PAD_X) / self.status_cell_w)
                .floor()
                .max(0.) as usize;
            if let Some((a, _)) = self.status_sel {
                self.status_sel = Some((a, col));
                self.dirty = true;
            }
            return;
        }
        if self.selecting {
            let world = self.world;
            let idx = self.index_at(local, world);
            self.buffer.select_to(idx);
            self.dirty = true;
        }
    }

    fn wheel(&mut self, local: Point, dx: f64, dy: f64, _modifiers: &gpui::Modifiers) {
        let lines = self.wheel_carry.lines(dy, self.line_h());
        // Over the tree the wheel scrolls the tree, not the text beside it.
        let over_tree = self.across(local) < self.sidebar_w;
        if let Some(tree) = self.tree.as_mut().filter(|_| over_tree) {
            if lines != 0 {
                tree.scroll_by(-lines);
                self.dirty = true;
            }
            return;
        }
        if lines != 0 {
            let max = self.buffer.line_count().saturating_sub(1);
            self.scroll_line = (self.scroll_line as i64 - lines).clamp(0, max as i64) as usize;
            self.dirty = true;
        }
        if dx.abs() > WHEEL_HORIZONTAL_THRESHOLD && !self.wrap {
            self.scroll_x = (self.scroll_x - dx).max(0.);
            self.dirty = true;
        }
    }

    fn wants_frame(&self, now: f64) -> bool {
        self.dirty
            || self.caret_glide.is_some()
            || (self.painted_focused && self.blink && self.blink_on(now) != self.painted_phase)
    }

    fn captures_drag(&self) -> bool {
        self.selecting || self.selecting_status || self.divider_drag
    }

    fn resized(&mut self, world: Size) {
        self.world = world;
        self.dirty = true;
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

fn char_to_byte(text: &str, ch: usize) -> usize {
    text.char_indices()
        .nth(ch)
        .map(|(i, _)| i)
        .unwrap_or(text.len())
}

fn fixed_cell_slots(text: &str) -> Vec<usize> {
    let mut slots = vec![0; text.len()];
    for (slot, (start, ch)) in text.char_indices().enumerate() {
        slots[start..start + ch.len_utf8()].fill(slot);
    }
    slots
}

/// Makes `runs` describe exactly `text`: the lengths must sum to its byte
/// length and none may split a character.
///
/// gpui's `layout_line` slices the string by these lengths, so a mismatch
/// is `slice_error_fail` and an aborted process, not a misdrawn line. A
/// painter has no business being able to kill the app, so this is a clamp
/// and not an assert: the worst case is one line drawn in the wrong colour.
fn fit_runs(runs: &mut Vec<TextRun>, text: &str) {
    let mut pos = 0usize;
    let mut i = 0;
    while i < runs.len() {
        let mut end = (pos + runs[i].len).min(text.len());
        // A run may not end inside a character.
        while end > pos && !text.is_char_boundary(end) {
            end -= 1;
        }
        runs[i].len = end - pos;
        pos = end;
        if runs[i].len == 0 {
            runs.remove(i);
            continue;
        }
        i += 1;
    }
    if pos < text.len() {
        // Short: the tail keeps the last run's styling, or the default.
        if let Some(last) = runs.last_mut() {
            last.len += text.len() - pos;
        }
    }
}

/// The runs covering bytes `a..b` of a line, cut at the edges.
fn slice_runs(runs: &[TextRun], a: usize, b: usize) -> Vec<TextRun> {
    let mut out = vec![];
    let mut pos = 0;
    for r in runs {
        let (s, e) = (pos, pos + r.len);
        pos = e;
        let from = s.max(a);
        let to = e.min(b);
        if to > from {
            out.push(TextRun {
                len: to - from,
                font: r.font.clone(),
                color: r.color,
                background_color: None,
                underline: None,
                strikethrough: None,
            });
        }
    }
    out
}

/// Splits `runs` so the bytes in `a..b` take `color`.
fn recolor(runs: Vec<TextRun>, a: usize, b: usize, color: Hsla) -> Vec<TextRun> {
    let mut out = vec![];
    let mut pos = 0;
    for r in runs {
        let (s, e) = (pos, pos + r.len);
        pos = e;
        let cut = |from: usize, to: usize, c: Hsla, out: &mut Vec<TextRun>| {
            if to > from {
                out.push(TextRun {
                    len: to - from,
                    font: r.font.clone(),
                    color: c,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                });
            }
        };
        let ia = a.max(s).min(e);
        let ib = b.max(s).min(e);
        cut(s, ia, r.color, &mut out);
        cut(ia, ib, color, &mut out);
        cut(ib, e, r.color, &mut out);
    }
    out
}

/// The field of the status bar around `col`: the run of text between two
/// gaps of two or more spaces, so a double-click takes "Ln 3, Col 9" or the
/// whole path, never one word of it.
fn field_around(line: &[char], col: usize) -> (usize, usize) {
    if line.is_empty() {
        return (0, 0);
    }
    let col = col.min(line.len() - 1);
    let gap = |i: usize| {
        line[i] == ' ' && (line.get(i + 1) == Some(&' ') || (i > 0 && line[i - 1] == ' '))
    };
    if gap(col) {
        return (col, col);
    }
    let mut a = col;
    while a > 0 && !gap(a - 1) {
        a -= 1;
    }
    let mut b = col;
    while b < line.len() && !gap(b) {
        b += 1;
    }
    (a, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_double_click_on_the_status_bar_takes_one_field_whole() {
        let line: Vec<char> = "~/Code/a b.rs      Ln 3, Col 9   UTF-8".chars().collect();
        let field = |col| {
            let (a, b) = field_around(&line, col);
            line[a..b].iter().collect::<String>()
        };
        assert_eq!(
            field(2),
            "~/Code/a b.rs",
            "one space inside a field does not split it"
        );
        assert_eq!(field(22), "Ln 3, Col 9");
        assert_eq!(field(36), "UTF-8");
        assert_eq!(field_around(&line, 15), (15, 15), "a gap selects nothing");
    }

    #[test]
    fn fixed_cell_slots_map_every_byte_to_its_character() {
        assert_eq!(fixed_cell_slots("aé中"), [0, 1, 1, 2, 2, 2]);
    }

    fn run(len: usize) -> TextRun {
        TextRun {
            len,
            font: gpui::font("Menlo"),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }

    fn total(runs: &[TextRun]) -> usize {
        runs.iter().map(|r| r.len).sum()
    }

    // gpui slices the line BY these lengths and aborts the PROCESS on a
    // mismatch. The crash that prompted this used a byte offset of 0 for a
    // line far into the file, which made the runs enormous.
    #[test]
    fn runs_are_made_to_fit_the_line_they_describe() {
        let text = "let x = 1;";
        let mut too_long = vec![run(4), run(9999)];
        fit_runs(&mut too_long, text);
        assert_eq!(total(&too_long), text.len());

        let mut too_short = vec![run(3)];
        fit_runs(&mut too_short, text);
        assert_eq!(total(&too_short), text.len());

        let mut exact = vec![run(4), run(6)];
        fit_runs(&mut exact, text);
        assert_eq!(exact.len(), 2, "a correct set is left alone");
        assert_eq!(exact[0].len, 4);
    }

    // A run may not end inside a character: `ş` is two bytes, `→` three.
    // Cutting one is the same panic by another route.
    #[test]
    fn a_run_never_splits_a_character() {
        let text = "şey → ok";
        for cut in 1..text.len() {
            let mut runs = vec![run(cut), run(text.len())];
            fit_runs(&mut runs, text);
            assert_eq!(total(&runs), text.len(), "cut {cut}");
            let mut pos = 0;
            for r in &runs {
                pos += r.len;
                assert!(
                    text.is_char_boundary(pos),
                    "cut {cut} left a run ending inside a character"
                );
            }
        }
    }

    #[test]
    fn an_empty_line_takes_no_runs() {
        let mut runs = vec![run(5)];
        fit_runs(&mut runs, "");
        assert!(runs.is_empty());
    }

    fn body() -> EditorBody {
        let metrics = Metrics {
            family: "Menlo".into(),
            font_px: 13.,
            line_height: 1.4,
            cell_w: 8.,
            weight: gpui::FontWeight::NORMAL,
            bold_weight: gpui::FontWeight::BOLD,
        };
        EditorBody::new("c1", None, "/".into(), &metrics, Size { w: 400., h: 300. })
    }

    // A locked editor unlocks on an Escape that has nothing else to do (#265):
    // while a popup, the find panel, extra cursors or a selection is there,
    // Escape closes or drops that first, as in every editor.
    #[test]
    fn escape_has_work_until_the_popup_the_find_panel_and_the_selection_are_gone() {
        let mut b = body();
        b.buffer = Buffer::new("hello world");
        assert!(!b.escape_has_work(), "a plain caret: Escape leaves");
        b.buffer.select_all();
        assert!(b.escape_has_work(), "a selection is dropped first");
        b.buffer.set_cursor(0);
        assert!(!b.escape_has_work());
        b.buffer.add_cursor_at(6);
        assert!(b.escape_has_work(), "several cursors collapse first");
        b.buffer.collapse_to_primary();
        assert!(!b.escape_has_work());
        b.open_search(false);
        assert!(b.escape_has_work(), "the find panel closes first");
        b.close_search();
        assert!(!b.escape_has_work());
        // the completion popup
        b.completer = settings_provider();
        b.buffer = Buffer::new("{\n  \"ui.fit");
        b.buffer.move_doc_end(false);
        b.update_completion();
        assert!(
            b.completion.is_some() && b.escape_has_work(),
            "the popup closes first"
        );
        assert!(b.complete_key(&key("escape"), 0.));
        assert!(!b.escape_has_work());
    }

    // The tree's divider can be dragged (#258): a press on the line holds it,
    // the moves ask for the width through `EditorEvent::Sidebar`, the release
    // lets go, and hovering it says so (the resize cursor, a thicker line). A
    // press on it is not a click into the text, so it must not lock the card.
    #[test]
    fn the_tree_divider_is_grabbed_dragged_and_released() {
        let mut b = body();
        b.show_tree("/");
        b.sidebar_w = 200.;
        b.sidebar_top = false;
        let mods = gpui::Modifiers::default();
        let at = |x: f64| Point { x, y: 50. };
        assert!(b.on_divider(at(200.)) && b.on_divider(at(203.)) && b.on_divider(at(197.)));
        assert!(!b.on_divider(at(100.)) && !b.on_divider(at(300.)));
        // hover
        b.mouse_move(at(201.), &mods);
        assert_eq!(b.divider_cursor(), Some(gpui::CursorStyle::ResizeLeftRight));
        b.mouse_leave();
        assert_eq!(b.divider_cursor(), None);
        // a press holds it; moves ask for the width, wherever they go
        b.mouse_down(at(200.), gpui::MouseButton::Left, &mods, 1);
        assert!(b.captures_drag());
        b.mouse_move(at(260.), &mods);
        b.mouse_move(at(180.), &mods);
        let events = b.take_events();
        assert_eq!(
            events,
            vec![EditorEvent::Sidebar(260.), EditorEvent::Sidebar(180.)]
        );
        b.mouse_leave();
        assert!(
            b.divider_cursor().is_some(),
            "held, it keeps its cursor off the card"
        );
        b.mouse_up(at(180.), gpui::MouseButton::Left, &mods);
        assert!(!b.captures_drag());
        // a tree above the text drags vertically
        b.sidebar_top = true;
        assert_eq!(b.divider_cursor(), Some(gpui::CursorStyle::ResizeUpDown));
        assert!(b.on_divider(Point { x: 10., y: 199. }));
    }

    // Cmd+Alt+Left from the text goes into a tree on the left, Right comes
    // back; at the edge (Left again from the tree) the key is not taken, so
    // it goes on to the next card. A tree on top answers to Up and Down.
    #[test]
    fn cmd_alt_arrows_move_between_text_and_tree_then_leave() {
        use infiniterm_core::navigate::Direction;
        let mut b = body();
        assert!(
            !b.move_focus_within(Direction::Left),
            "no tree: nothing to enter"
        );
        let dir = std::env::temp_dir();
        b.show_tree(dir.to_str().unwrap());
        b.tree_focused = false;
        b.focus = Focus::Buffer;
        assert!(b.move_focus_within(Direction::Left));
        assert_eq!(b.focus, Focus::Tree);
        assert!(!b.move_focus_within(Direction::Left), "the card's edge");
        assert!(!b.move_focus_within(Direction::Up), "not that way");
        assert!(b.move_focus_within(Direction::Right));
        assert_eq!(b.focus, Focus::Buffer);
        b.sidebar_top = true;
        assert!(!b.move_focus_within(Direction::Left));
        assert!(b.move_focus_within(Direction::Up));
        assert_eq!(b.focus, Focus::Tree);
        assert!(b.move_focus_within(Direction::Down));
        assert_eq!(b.focus, Focus::Buffer);
    }

    // On a wrapped line Down goes to the next visual row of the SAME line,
    // and only from the last row to the line below; Up the reverse. The
    // column aimed at survives the rows between.
    #[test]
    fn up_and_down_move_by_visual_row_when_wrapping() {
        let mut b = body();
        b.wrap = true;
        let cols = b.cols_visible(b.world);
        assert!(cols >= 8, "{cols}");
        let word = "ab ";
        let long: String = word.repeat(cols); // three rows and change
        let text = format!("{long}\nshort\n");
        b.buffer = Buffer::new(&text);
        b.buffer.set_cursor(4);
        b.move_visual(1, false);
        let c = b.buffer.cursor();
        assert_eq!(b.buffer.line_of(c), 0, "still the first line");
        assert!(
            b.buffer.col_of(c) > 4 && b.buffer.col_of(c) <= cols + 4,
            "{}",
            b.buffer.col_of(c)
        );
        b.move_visual(-1, false);
        assert_eq!(b.buffer.cursor(), 4, "back where it was");
        // Down through every row lands on the second line.
        let rows = wrap_line(&b.buffer.line(0), cols).len();
        for _ in 0..rows {
            b.move_visual(1, false);
        }
        assert_eq!(b.buffer.line_of(b.buffer.cursor()), 1);
        // Shift+Down selects along the way.
        b.buffer.set_cursor(0);
        b.move_visual(1, true);
        assert!(b.buffer.selection().is_some());
        // Unwrapped, a line is a row.
        b.wrap = false;
        b.buffer.set_cursor(0);
        b.move_visual(1, false);
        assert_eq!(b.buffer.line_of(b.buffer.cursor()), 1);
    }

    // The span cache is keyed by the buffer's version, and every loaded
    // file starts at version 0: the second file opened in a card got the
    // first one's highlighting, or none. Ekin: "the syntax highlighting is
    // not loaded all the times".
    #[test]
    fn each_loaded_file_gets_its_own_highlighting() {
        let dir = std::env::temp_dir().join(format!("ift-hl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rs = dir.join("a.rs");
        let txt = dir.join("b.txt");
        std::fs::write(&rs, "fn main() { let x = 1; }\n").unwrap();
        std::fs::write(&txt, "just words\n").unwrap();
        let mut b = body();
        b.load(rs.to_str().unwrap(), false, 0.);
        assert!(!b.spans_for().is_empty(), "rust is highlighted");
        b.load(txt.to_str().unwrap(), false, 0.);
        assert!(b.spans_for().is_empty(), "plain text is not");
        b.load(rs.to_str().unwrap(), false, 0.);
        assert!(!b.spans_for().is_empty(), "and back");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // `ift file:20` jumps before the editor has ever been painted, so it
    // does not know its height yet; the first paint centres the line, with
    // the lines above it on screen, and later paints leave the scroll alone.
    #[test]
    fn a_line_jump_before_the_first_paint_is_centred_by_it() {
        let mut b = body();
        let text: String = (0..500).map(|i| format!("line {i}\n")).collect();
        b.buffer = Buffer::new(&text);
        b.go_to_line(20);
        b.set_rows_visible(30);
        assert_eq!(b.scroll_line, 19 - 15, "line 20 mid-view");
        b.scroll_line = 100;
        b.set_rows_visible(30);
        assert_eq!(b.scroll_line, 100, "only once");
    }

    fn key(name: &str) -> Keystroke {
        Keystroke::parse(name).unwrap()
    }

    // The buttons sit side by side against the count, inside the column the
    // field leaves for them, so a click on one is never a click on another
    // or on the field.
    #[test]
    fn the_find_toggles_fit_the_column_the_field_leaves() {
        let (x, w, pad, cw) = (100., 800., 12., 7.);
        let rects = find_toggle_rects(x, w, pad, cw);
        assert_eq!(rects.len(), FIND_TOGGLES.len());
        for pair in rects.windows(2) {
            assert_eq!(pair[0].2, pair[1].1, "packed, no overlap");
            assert_ne!(pair[0].0, pair[1].0);
        }
        let field_right = x + w - pad - find_right_w(cw);
        assert!(rects[0].1 >= field_right, "left of the first button");
        assert!(rects.last().unwrap().2 <= x + w - pad - SEARCH_COUNT_COLS * cw + 0.001);
    }

    #[test]
    fn a_click_on_a_toggle_flips_it_and_a_find_toggle_opens_the_panel() {
        let mut b = body();
        assert!(b.search.is_none());
        b.toggle_find(FindToggle::Regex);
        assert!(b.search.as_ref().unwrap().regex, "opened, then flipped");
        b.toggle_find(FindToggle::Regex);
        assert!(!b.search.as_ref().unwrap().regex);
        // In selection needs a selection, and lets go when pressed again.
        b.buffer = Buffer::new("a\nb\nc");
        b.buffer.select_range(0..3);
        b.toggle_find(FindToggle::InSelection);
        assert_eq!(b.search.as_ref().unwrap().scope, Some((0, 3)));
        b.toggle_find(FindToggle::InSelection);
        assert_eq!(b.search.as_ref().unwrap().scope, None);
    }

    // Opening the panel over lines makes them the place to look, and replace
    // all there is one undo step that leaves the rest alone.
    #[test]
    fn a_multi_line_selection_scopes_the_find_and_replace_all_is_one_undo() {
        let mut b = body();
        b.buffer = Buffer::new("a a\na a\na a");
        b.buffer.select_range(0..7); // the first two lines
        b.open_search(true);
        {
            let s = b.search.as_mut().unwrap();
            assert_eq!(s.scope, Some((0, 7)));
            s.query = "a".into();
            s.replacement = "bb".into();
        }
        b.query = Field::open("a", false);
        b.replacement = Field::open("bb", false);
        b.refresh_search();
        assert_eq!(b.search.as_ref().unwrap().matches.len(), 4);
        let edits = b.search.as_ref().unwrap().edits(&b.buffer.text());
        assert_eq!(b.buffer.replace_ranges(&edits, 0.), 4);
        assert_eq!(b.buffer.text(), "bb bb\nbb bb\na a");
        b.buffer.undo();
        assert_eq!(b.buffer.text(), "a a\na a\na a");
    }

    fn settings_provider() -> Option<Box<dyn Provider>> {
        let dir = infiniterm_core::paths::config_dir();
        provider_for(&dir.join("settings.json").to_string_lossy())
    }

    #[test]
    fn the_settings_popup_narrows_moves_accepts_and_stays_closed_after_escape() {
        let mut b = body();
        b.completer = settings_provider();
        b.buffer = Buffer::new("{\n  \"ui.");
        b.buffer.move_doc_end(false);
        b.update_completion();
        let n = b
            .completion
            .as_ref()
            .expect("opens after ui.")
            .offer
            .items
            .len();
        assert!(n > 3);
        // Down moves the row, wrapping at the end; the list narrows as you type.
        assert!(b.complete_key(&key("down"), 0.));
        assert_eq!(b.completion.as_ref().unwrap().selected, 1);
        assert!(b.complete_key(&key("up"), 0.));
        assert!(b.complete_key(&key("up"), 0.));
        assert_eq!(b.completion.as_ref().unwrap().selected, n - 1);
        // Moved by hand, the row stays on its item while the list narrows.
        b.buffer.type_char('f', 1.);
        b.update_completion();
        assert!(b.completion.as_ref().unwrap().moved);
        b.buffer.type_char('i', 2.);
        b.buffer.type_char('t', 3.);
        b.buffer.type_char('P', 4.);
        b.update_completion();
        assert_eq!(b.completion.as_ref().unwrap().offer.items.len(), 1);
        // Tab inserts the whole key in place of what was typed, quote kept.
        assert!(b.complete_key(&key("tab"), 5.));
        assert_eq!(b.buffer.text(), "{\n  \"ui.fitPadding");
        assert!(b.completion.is_none());
        // It stays closed until the text changes.
        b.update_completion();
        assert!(b.completion.is_none());
    }

    // Ekin could not write in settings.json (#247): every Enter opened a popup
    // and the next Enter took a completion. A popup is for a word being typed;
    // a newline, a space or a comma opens none, and Enter takes a row only
    // after Up or Down chose it.
    #[test]
    fn a_newline_opens_no_popup_and_enter_is_a_newline_unless_a_row_was_chosen() {
        let mut b = body();
        b.completer = settings_provider();
        b.buffer = Buffer::new("{\n  \"ui.fit");
        b.buffer.move_doc_end(false);
        b.update_completion();
        assert!(b.completion.is_some(), "typing a key opens it");
        // Enter, untouched row: not taken, the popup closes, the key falls through
        assert!(!b.complete_key(&key("enter"), 0.));
        assert!(b.completion.is_none());
        // after a newline, a comma or a space there is nothing to complete
        for tail in ["\n  ", ",\n", " "] {
            let mut b = body();
            b.completer = settings_provider();
            b.buffer = Buffer::new(&format!("{{\n  \"ui.fitPadding\": 1{tail}"));
            b.buffer.move_doc_end(false);
            b.update_completion();
            assert!(b.completion.is_none(), "no popup after {tail:?}");
        }
        // a row chosen with Down is taken by Enter
        let mut b = body();
        b.completer = settings_provider();
        b.buffer = Buffer::new("{\n  \"ui.fit");
        b.buffer.move_doc_end(false);
        b.update_completion();
        assert!(b.complete_key(&key("down"), 0.));
        assert!(b.complete_key(&key("enter"), 1.));
        assert!(b.completion.is_none());
        assert!(
            b.buffer.text().contains("\"ui.fit") && b.buffer.text().len() > "{\n  \"ui.fit".len()
        );
    }

    #[test]
    fn the_best_match_is_the_top_row_until_the_user_moves_it() {
        let mut b = body();
        b.completer = settings_provider();
        b.buffer = Buffer::new("{\"fitp");
        b.buffer.move_doc_end(false);
        b.update_completion();
        let top = b.completion.as_ref().unwrap().offer.items[0].label.clone();
        assert_eq!(top, "ui.fitPadding");
        assert_eq!(b.completion.as_ref().unwrap().selected, 0);
        b.buffer.type_char('a', 1.);
        b.update_completion();
        let p = b.completion.as_ref().unwrap();
        assert_eq!((p.selected, p.moved), (0, false));
    }

    #[test]
    fn words_open_from_two_letters_tab_takes_the_top_row_and_enter_only_after_a_move() {
        let mut b = body();
        b.completer = None;
        b.buffer = Buffer::new("alpha_beta alpine\nal");
        b.buffer.move_doc_end(false);
        b.update_completion();
        let p = b.completion.as_ref().expect("opens at two letters");
        assert_eq!(p.offer.items[0].label, "alpine", "nearest first");
        assert!(!p.offer.enter_accepts);
        // Enter you meant as a line break: the popup closes and the key passes on.
        assert!(!b.complete_key(&key("enter"), 0.));
        assert!(b.completion.is_none());
        // Tab takes the top row.
        b.update_completion();
        b.buffer.type_char('p', 1.);
        b.update_completion();
        assert!(b.complete_key(&key("tab"), 2.));
        assert_eq!(b.buffer.text(), "alpha_beta alpine\nalpine");
        // After a move on purpose, Enter accepts.
        b.buffer = Buffer::new("alpha_beta alpine\nal");
        b.buffer.move_doc_end(false);
        b.completion_closed_at = None;
        b.update_completion();
        assert!(b.complete_key(&key("down"), 3.));
        assert!(b.complete_key(&key("enter"), 4.));
        assert_eq!(b.buffer.text(), "alpha_beta alpine\nalpha_beta");
    }

    #[test]
    fn the_word_popup_can_be_turned_off_and_is_not_for_a_read_only_buffer() {
        let mut b = body();
        b.completer = None;
        b.buffer = Buffer::new("alpha_beta\nal");
        b.buffer.move_doc_end(false);
        b.complete_words = false;
        b.update_completion();
        assert!(b.completion.is_none());
        b.complete_words = true;
        b.read_only = true;
        b.update_completion();
        assert!(b.completion.is_none());
    }

    #[test]
    fn words_in_comments_and_strings_of_a_source_file_are_not_collected() {
        let mut b = body();
        b.completer = None;
        b.language = Language::for_path("x.rs");
        b.buffer = Buffer::new("fn main() {\n    // secret_word in a comment\n    let secret = \"secret_text\";\n    sec");
        b.buffer.move_doc_end(false);
        b.update_completion();
        let labels: Vec<String> = b
            .completion
            .as_ref()
            .expect("secret is a name")
            .offer
            .items
            .iter()
            .map(|c| c.label.clone())
            .collect();
        assert_eq!(labels, vec!["secret"]);
    }

    #[test]
    fn the_other_tabs_words_are_offered_with_the_tab_name() {
        let mut b = body();
        b.completer = None;
        b.other_words = vec![("main.rs".into(), Arc::new(vec!["configure".to_string()]))];
        b.buffer = Buffer::new("conf");
        b.buffer.move_doc_end(false);
        b.update_completion();
        let item = &b.completion.as_ref().unwrap().offer.items[0];
        assert_eq!(
            (item.label.as_str(), item.detail.as_str()),
            ("configure", "main.rs")
        );
        // This body's own words, for its siblings: cached until the text changes.
        let w1 = b.word_set();
        assert!(Arc::ptr_eq(&w1, &b.word_set()));
        b.buffer.type_char('x', 0.);
        assert!(!Arc::ptr_eq(&w1, &b.word_set()));
    }

    #[test]
    fn settings_json_never_falls_back_to_words() {
        let mut b = body();
        b.completer = settings_provider();
        b.buffer = Buffer::new("{ \"ui.fitPadding\": 12, \"ui.fitMagnify\": 1\n  fit");
        b.buffer.move_doc_end(false);
        b.update_completion();
        // `fit` outside a key is no place for a word, and no schema offer applies.
        assert!(b.completion.is_none());
    }

    #[test]
    fn escape_closes_the_popup_until_the_next_edit_and_other_keys_pass_through() {
        let mut b = body();
        b.completer = settings_provider();
        b.buffer = Buffer::new("{\"ui.");
        b.buffer.move_doc_end(false);
        b.update_completion();
        assert!(b.completion.is_some());
        // A letter, or a key with a modifier, is not the popup's.
        assert!(!b.complete_key(&key("a"), 0.));
        assert!(!b.complete_key(&key("cmd-down"), 0.));
        assert!(b.complete_key(&key("escape"), 0.));
        assert!(b.completion.is_none());
        b.update_completion();
        assert!(b.completion.is_none(), "closed on purpose");
        b.buffer.type_char('f', 1.);
        b.update_completion();
        assert!(b.completion.is_some(), "an edit opens it again");
        // No popup, no keys taken.
        b.completion = None;
        assert!(!b.complete_key(&key("enter"), 2.));
        // A file with no provider and the word popup off never opens one.
        b.completer = None;
        b.complete_words = false;
        b.update_completion();
        assert!(b.completion.is_none());
    }

    #[test]
    fn a_go_to_line_can_be_jumped_back_from_and_forward_again() {
        let mut b = body();
        let text: String = (0..200).map(|i| format!("line {i}\n")).collect();
        b.buffer = Buffer::new(&text);
        b.rows_visible = 40;
        b.buffer.go_to_line(5);
        let start = b.buffer.cursor();
        b.go_to_line(150);
        let far = b.buffer.cursor();
        assert_ne!(start, far);
        b.jump_history(false);
        assert_eq!(b.buffer.cursor(), start);
        b.jump_history(true);
        assert_eq!(b.buffer.cursor(), far);
        // Nothing further forward: the caret stays.
        b.jump_history(true);
        assert_eq!(b.buffer.cursor(), far);
    }

    // Cmd+End in a long file: the view lands with the last line at the
    // bottom, by a walk of one screen, not a quadratic re-sum (which hung
    // for seconds at fifty thousand lines).
    #[test]
    fn scrolling_the_cursor_into_view_walks_one_screen() {
        let mut b = body();
        let text: String = (0..50_000).map(|i| format!("line {i}\n")).collect();
        b.buffer = Buffer::new(&text);
        b.rows_visible = 40;
        let started = std::time::Instant::now();
        b.buffer.move_doc_end(false);
        b.ensure_cursor_visible();
        assert!(
            started.elapsed().as_millis() < 200,
            "{:?}",
            started.elapsed()
        );
        let last = b.buffer.line_of(b.buffer.cursor());
        assert_eq!(b.scroll_line, last + 1 - 40);
        // Back up a little: the view stays, the line is already on screen.
        b.buffer.move_up(false);
        b.ensure_cursor_visible();
        assert_eq!(b.scroll_line, last + 1 - 40);
        // Far up: the view follows to the line.
        b.buffer.go_to_line(10);
        b.ensure_cursor_visible();
        assert_eq!(b.scroll_line, 9);
    }

    // A picture is shown, never read into the buffer, and a save must not
    // write the empty buffer over it: the file is still the picture after.
    // Format on save (#602): the text is formatted before it is written, the
    // caret keeps its line and column, one undo brings the old text back, and
    // a formatter that is missing leaves the text alone and the file still
    // gets saved, with the reason in the status bar. Off, nothing runs.
    #[cfg(unix)]
    #[test]
    fn saving_formats_first_and_a_broken_formatter_still_saves() {
        let dir = std::env::temp_dir().join(format!("ift-editor-fmt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("f.rs").to_string_lossy().to_string();
        let mut b = body();
        b.language = Some(Language::Rust);
        b.buffer = Buffer::new("abc\ndef");
        b.buffer.set_cursor(5); // line 2, column 1
        b.formatters.insert("rust".into(), "tr a-z A-Z".into());
        b.save(&path, 1.);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "abc\ndef",
            "off: nothing runs"
        );
        b.format_on_save = true;
        b.save(&path, 2.);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "ABC\nDEF");
        assert_eq!(b.buffer.text(), "ABC\nDEF");
        assert_eq!(b.buffer.cursor(), 5, "the caret kept its line and column");
        assert!(b
            .take_events()
            .iter()
            .any(|e| matches!(e, EditorEvent::Notice(n) if n == "saved f.rs, formatted")));
        b.buffer.undo();
        assert_eq!(b.buffer.text(), "abc\ndef", "formatting is one undo");
        b.formatters
            .insert("rust".into(), "definitely-not-installed-xyz".into());
        b.save(&path, 3.);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "abc\ndef");
        assert!(b.take_events().iter().any(
            |e| matches!(e, EditorEvent::Notice(n) if n.starts_with("saved f.rs, not formatted:"))
        ));
        // A language with no formatter says nothing.
        b.language = Some(Language::Toml);
        b.save(&path, 4.);
        assert!(b
            .take_events()
            .iter()
            .any(|e| matches!(e, EditorEvent::Notice(n) if n == "saved f.rs")));
    }

    // Review what changed under the buffer (#602): the clean buffer takes the
    // disk's text, remembers what it had, marks the difference and lets each
    // changed part be stepped to, reverted or accepted.
    #[test]
    fn a_file_changed_on_disk_is_reviewed_and_reverted_part_by_part() {
        let dir = std::env::temp_dir().join(format!("ift-editor-review-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("r.txt").to_string_lossy().to_string();
        std::fs::write(&path, "a\nb\nc\nd\ne\n").unwrap();
        let mut b = body();
        b.load(&path, false, 0.);
        assert!(b.agent_base.is_none());
        b.apply_disk_text(&path, "a\nB\nc\nd\nE\n".into(), 1.);
        assert_eq!(b.change_hunks().len(), 2);
        assert!(b.take_events().iter().any(|e| matches!(e,
            EditorEvent::Notice(n) if n.contains("2 changed parts are marked"))));
        // A second change on disk keeps the first baseline.
        b.apply_disk_text(&path, "a\nB\nc\nd\nE\nf\n".into(), 2.);
        assert_eq!(b.change_hunks().len(), 2, "e became E and f, one part");
        // Step to the next change from the top, then back around.
        b.buffer.set_cursor(0);
        b.change_jump(true);
        assert_eq!(b.buffer.line_of(b.buffer.cursor()), 1);
        b.change_jump(true);
        assert_eq!(b.buffer.line_of(b.buffer.cursor()), 4);
        b.change_jump(false);
        assert_eq!(b.buffer.line_of(b.buffer.cursor()), 1);
        // Revert the one under the caret: the other stays, it is one undo.
        b.change_revert(3.);
        assert_eq!(b.buffer.text(), "a\nb\nc\nd\nE\nf\n");
        assert_eq!(b.change_hunks().len(), 1);
        assert!(b.is_dirty(), "the buffer now differs from the disk");
        b.buffer.undo();
        assert_eq!(b.buffer.text(), "a\nB\nc\nd\nE\nf\n");
        // Off a changed part there is nothing to revert.
        b.buffer.set_cursor(0);
        b.change_revert(4.);
        assert_eq!(b.buffer.text(), "a\nB\nc\nd\nE\nf\n");
        b.change_accept();
        assert!(b.agent_base.is_none());
        assert!(b.change_hunks().is_empty());
        // Revert everything back to the baseline taken at the next change.
        b.apply_disk_text(&path, "x\n".into(), 5.);
        assert!(b.agent_base.is_some());
        b.change_revert_all(6.);
        assert_eq!(b.buffer.text(), "a\nB\nc\nd\nE\nf\n");
        assert!(b.agent_base.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // #875: an agent edits a file and commits it; the review bars went only
    // on "accept". A moved HEAD now accepts, the first HEAD does not.
    #[test]
    fn a_commit_of_the_reviewed_change_ends_the_review() {
        let dir = std::env::temp_dir().join(format!("ift-editor-commit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("r.txt").to_string_lossy().to_string();
        std::fs::write(&path, "a\nb\n").unwrap();
        let mut b = body();
        b.load(&path, false, 0.);
        // The first HEAD arrives during a review: not a move, it stays.
        b.apply_disk_text(&path, "a\nB\n".into(), 1.);
        b.set_git_head(Some("a\nb\n".into()));
        assert!(b.agent_base.is_some(), "the first HEAD is not a commit");
        // The same HEAD again (a poll with nothing new) keeps it too.
        b.set_git_head(Some("a\nb\n".into()));
        assert!(b.agent_base.is_some());
        // The repo gone: no gutter, but nothing was accepted.
        b.set_git_head(None);
        assert!(b.agent_base.is_some());
        b.set_git_head(Some("a\nb\n".into()));
        // The change is committed: HEAD moves, the gutter is HEAD's again.
        b.set_git_head(Some("a\nB\n".into()));
        assert!(b.agent_base.is_none());
        let (marks, deleted) = b.gutter_for();
        assert!(marks.iter().all(|m| *m == GutterMark::Clean) && deleted.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn git_init(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ift-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ok = std::process::Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        std::fs::write(dir.join("new.txt"), "x").unwrap();
        dir
    }

    // The tree's git status (#798): asked on the disk poll, off the UI
    // thread, and picked up by a later idle; off, nothing is asked.
    #[test]
    fn the_tree_asks_git_on_the_poll_only_when_on() {
        let dir = git_init("tree-git");
        let root = dir.to_string_lossy().to_string();
        let mut b = body();
        b.tree_git_store = crate::tree_git::TreeGitStore::default();
        b.show_tree(&root);
        b.idle(DISK_POLL_MS + 1.);
        assert!(crate::tree_git::get(&b.tree_git_store, &root).is_none());
        assert!(b.tree_git_status.is_none(), "off: no git");

        b.tree_git = true;
        b.idle(2. * DISK_POLL_MS + 2.);
        let stop = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while b.tree_git_status.is_none() {
            assert!(std::time::Instant::now() < stop, "git never answered");
            std::thread::sleep(std::time::Duration::from_millis(10));
            b.idle(2. * DISK_POLL_MS + 3.);
        }
        let status = b.tree_git_status.clone().unwrap();
        let new = format!("{}/new.txt", status.root);
        assert!(status.mark_for(&new, false).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A clean buffer rewritten on disk keeps the caret and the top line on
    // the same code when lines arrive above it (#778), and the column too.
    #[test]
    fn a_reload_keeps_the_caret_on_its_code() {
        let dir = std::env::temp_dir().join(format!("ift-editor-follow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("f.txt").to_string_lossy().to_string();
        std::fs::write(&path, "a\nbb\ncc\nd\n").unwrap();
        let mut b = body();
        b.load(&path, false, 0.);
        b.buffer.set_cursor(b.buffer.line_start(2) + 1); // "cc", column 1
        b.scroll_line = 2;
        b.apply_disk_text(&path, "new1\nnew2\na\nbb\ncc\nd\n".into(), 1.);
        let caret = b.buffer.cursor();
        assert_eq!((b.buffer.line_of(caret), b.buffer.col_of(caret)), (4, 1));
        assert_eq!(b.scroll_line, 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Trim and final newline on save (#778): off, the text goes out as it
    // is; on, the buffer is tidied first, as one undo step.
    #[test]
    fn a_save_tidies_the_text_only_when_asked() {
        let dir = std::env::temp_dir().join(format!("ift-editor-tidy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.txt").to_string_lossy().to_string();
        let mut b = body();
        b.buffer = Buffer::new("a  \nb");
        b.save(&path, 1.);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a  \nb");
        b.trim_on_save = true;
        b.final_newline_on_save = true;
        b.save(&path, 2.);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\nb\n");
        assert_eq!(b.buffer.text(), "a\nb\n");
        b.buffer.undo();
        assert_eq!(b.buffer.text(), "a  \nb", "the tidy is one undo");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Expand selection walks out by syntax node and shrink retraces it; a
    // selection changed by hand in between starts over (#778).
    #[test]
    fn expand_and_shrink_retrace_the_same_steps() {
        let mut b = body();
        b.language = Some(Language::Rust);
        let src = "fn main() {\n    let x = foo(a, b);\n}\n";
        b.buffer = Buffer::new(src);
        let caret = src.find("foo").unwrap() + 1;
        b.buffer.set_cursor(caret);
        b.expand_selection();
        assert_eq!(b.buffer.selected_text().as_deref(), Some("foo"));
        b.expand_selection();
        assert_eq!(b.buffer.selected_text().as_deref(), Some("foo(a, b)"));
        b.shrink_selection();
        assert_eq!(b.buffer.selected_text().as_deref(), Some("foo"));
        b.shrink_selection();
        assert_eq!(b.buffer.selection(), None);
        assert_eq!(b.buffer.cursor(), caret, "back to the caret it started at");
        // Moved by hand: nothing to shrink back to.
        b.expand_selection();
        b.buffer.set_cursor(0);
        b.shrink_selection();
        assert_eq!(b.buffer.cursor(), 0);
        // No grammar, no expand.
        b.language = None;
        b.expand_selection();
        assert_eq!(b.buffer.selection(), None);
    }

    // Smooth caret (#778): a short move starts a glide from where the caret
    // was drawn that eases to nothing; a long jump lands at once.
    #[test]
    fn the_caret_glides_short_moves_and_jumps_long_ones() {
        let mut b = body();
        assert_eq!(b.caret_glide_offset(0, 0., 0., 0.), (0., 0.));
        let (ox, oy) = b.caret_glide_offset(1, 10., 0., 0.);
        assert_eq!((ox, oy), (-10., 0.), "starts where it was");
        let (ox, _) = b.caret_glide_offset(1, 10., 0., CARET_GLIDE_MS / 2.);
        assert!(ox < 0. && ox > -10., "on its way");
        assert_eq!(b.caret_glide_offset(1, 10., 0., CARET_GLIDE_MS), (0., 0.));
        assert!(b.caret_glide.is_none(), "done, no more frames asked for");
        let far = b.line_h() * (CARET_GLIDE_MAX_ROWS + 1.);
        assert_eq!(b.caret_glide_offset(2, 10., far, 200.), (0., 0.));
    }

    // Language-server completion (#602), end to end through the body against
    // a scripted server: off by default (nothing starts), and with the setting
    // on the popup waits for the server, then shows its items filtered by the
    // word being typed, with the server's insert text.
    #[cfg(unix)]
    #[test]
    fn a_language_server_feeds_the_popup_only_when_it_is_turned_on() {
        use std::os::unix::fs::PermissionsExt;
        let Some(python) = [
            "/usr/bin/python3",
            "/opt/homebrew/bin/python3",
            "/usr/local/bin/python3",
        ]
        .iter()
        .find(|p| std::path::Path::new(p).is_file()) else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("ift-editor-lsp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("server.py");
        std::fs::write(
            &script,
            r#"#!/usr/bin/env python3
import sys, json
def read():
    n = None
    while True:
        line = sys.stdin.buffer.readline()
        if not line: return None
        line = line.decode().strip()
        if not line: break
        if line.startswith("Content-Length:"): n = int(line.split(":")[1])
    return json.loads(sys.stdin.buffer.read(n))
def send(m):
    b = json.dumps(m).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(b) + b); sys.stdout.buffer.flush()
while True:
    m = read()
    if m is None: break
    if m.get("method") == "initialize":
        send({"jsonrpc": "2.0", "id": m["id"], "result": {"capabilities": {}}})
    elif m.get("method") == "textDocument/completion":
        send({"jsonrpc": "2.0", "id": m["id"], "result": [
            {"label": "foo_bar", "detail": "fn()", "insertText": "foo_bar($0)", "insertTextFormat": 2},
            {"label": "zzz"},
            {"label": "foo_baz"}]})
    elif m.get("method") == "exit": break
"#,
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = dir.join("a.rs").to_string_lossy().to_string();
        let mut b = body();
        b.language = Some(Language::Rust);
        b.path = Some(path);
        b.buffer = Buffer::new("fo");
        b.buffer.move_doc_end(false);
        b.lsp_servers
            .insert("rust".into(), format!("{python} {}", script.display()));
        // Off (the default): no server starts, and a rust file just has words.
        b.update_completion();
        assert!(b.lsp.is_none(), "nothing runs with the setting off");
        // On: the first ask starts the server and waits; the answer arrives
        // in the idle step and fills the popup.
        b.lsp_enabled = true;
        b.update_completion();
        assert!(b.lsp.is_some());
        for _ in 0..200 {
            b.lsp_poll();
            if b.completion.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let popup = b.completion.as_ref().expect("the server's items");
        let labels: Vec<_> = popup.offer.items.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(
            labels,
            vec!["foo_bar", "foo_baz"],
            "filtered by what was typed"
        );
        assert_eq!(popup.offer.typed, 2);
        assert_eq!(
            popup.offer.items[0].insert, "foo_bar()",
            "snippet flattened"
        );
        assert_eq!(popup.offer.items[0].detail, "fn()");
        // A server that is not installed is a note and not tried again.
        let mut b = body();
        b.language = Some(Language::Rust);
        // Another folder, so another project: the first one's server is not
        // handed back (a server is shared per language and project).
        std::fs::create_dir_all(dir.join("other")).unwrap();
        b.path = Some(dir.join("other/b.rs").to_string_lossy().to_string());
        b.buffer = Buffer::new("x");
        b.buffer.move_doc_end(false);
        b.lsp_enabled = true;
        b.lsp_servers
            .insert("rust".into(), "definitely-not-a-server-xyz".into());
        b.update_completion();
        assert!(b.lsp_failed && b.lsp.is_none());
        assert!(b
            .take_events()
            .iter()
            .any(|e| matches!(e, EditorEvent::Notice(n) if n.starts_with("language server:"))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_is_never_read_as_text_nor_written_back() {
        let dir = std::env::temp_dir().join(format!(
            "ift-editor-image-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shot.png");
        let bytes = b"\x89PNG\r\n\x1a\nnot really a picture";
        std::fs::write(&path, bytes).unwrap();
        let path = path.to_string_lossy().to_string();
        let mut b = body();
        b.load(&path, false, 0.);
        assert!(b.image.is_some());
        assert_eq!(b.buffer.text(), "");
        assert!(!b.is_dirty());
        b.save(&path, 1.);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);

        // Walking the tree shows each picture the cursor lands on without
        // leaving the tree; a text file waits for Enter.
        std::fs::write(dir.join("a.png"), bytes).unwrap();
        std::fs::write(dir.join("notes.txt"), "hi").unwrap();
        let mut b = body();
        b.show_tree(&dir.to_string_lossy());
        assert_eq!(b.focus, Focus::Tree);
        let down = Keystroke::parse("down").unwrap();
        b.key_tree(&down, 0.); // a.png -> notes.txt
        assert_eq!(b.path, None);
        b.key_tree(&down, 0.); // notes.txt -> shot.png
        assert_eq!(
            b.path.as_deref(),
            Some(dir.join("shot.png").to_str().unwrap())
        );
        assert_eq!(b.focus, Focus::Tree);
        assert!(b.image.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- an editor on a host's file (#560) ----

    use infiniterm_core::file_source::{Code, EntryKind, FileData, HostPaths, ListEntry, Stat};
    use std::sync::Mutex;

    /// A host with one file, answering slowly like a link. It is not local, so
    /// the body must ask on threads. `read_error` makes reads fail.
    struct FakeHost {
        file: Mutex<Option<(String, u64)>>,
        read_error: Mutex<Option<FileError>>,
        writes: Mutex<Vec<(String, Option<u64>)>>,
        /// Folders by path; a path not here is `not_found`. `list_error`
        /// makes every listing fail.
        dirs: Mutex<HashMap<String, Vec<ListEntry>>>,
        list_error: Mutex<Option<FileError>>,
        /// Whether `watch` works, and the sender that fires the watch last set.
        can_watch: Mutex<bool>,
        fire: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        /// The file's text at HEAD, or `None` for a folder outside a repo.
        head: Mutex<Option<String>>,
        /// What `git_changes` answers (or the error), and HEAD's text by
        /// repo-relative name for `git_show`.
        changes: Mutex<Option<Result<infiniterm_core::git::Changes, FileError>>>,
        shown: Mutex<HashMap<String, String>>,
    }

    impl FakeHost {
        fn with(text: &str, mtime: u64) -> Arc<FakeHost> {
            Arc::new(FakeHost {
                file: Mutex::new(Some((text.into(), mtime))),
                read_error: Mutex::new(None),
                writes: Mutex::new(vec![]),
                dirs: Mutex::new(HashMap::new()),
                list_error: Mutex::new(None),
                can_watch: Mutex::new(false),
                fire: Mutex::new(None),
                head: Mutex::new(None),
                changes: Mutex::new(None),
                shown: Mutex::new(HashMap::new()),
            })
        }
        fn with_dir(&self, path: &str, entries: &[(&str, bool)]) {
            self.dirs.lock().unwrap().insert(
                path.into(),
                entries
                    .iter()
                    .map(|(n, d)| ListEntry {
                        name: n.to_string(),
                        is_dir: *d,
                    })
                    .collect(),
            );
        }
        fn change_under_the_editor(&self, text: &str, mtime: u64) {
            *self.file.lock().unwrap() = Some((text.into(), mtime));
        }
    }

    impl FileSource for FakeHost {
        fn is_local(&self) -> bool {
            false
        }
        fn home(&self) -> Result<HostPaths, FileError> {
            unreachable!()
        }
        fn stat(&self, path: &str) -> Result<Stat, FileError> {
            match &*self.file.lock().unwrap() {
                Some((text, mtime)) => Ok(Stat {
                    kind: EntryKind::File,
                    size: text.len() as u64,
                    mtime_ms: Some(*mtime),
                    symlink: false,
                }),
                None => Err(FileError::new(Code::NotFound, format!("{path}: not found"))),
            }
        }
        fn exists(&self, _: &[String]) -> Result<Vec<Option<EntryKind>>, FileError> {
            unreachable!()
        }
        fn list(&self, path: &str) -> Result<Vec<ListEntry>, FileError> {
            std::thread::sleep(std::time::Duration::from_millis(50));
            if let Some(e) = self.list_error.lock().unwrap().clone() {
                return Err(e);
            }
            self.dirs
                .lock()
                .unwrap()
                .get(path)
                .cloned()
                .ok_or_else(|| FileError::new(Code::NotFound, format!("{path}: not found")))
        }
        fn git_head(&self, path: &str) -> Result<infiniterm_core::file_source::GitHead, FileError> {
            std::thread::sleep(std::time::Duration::from_millis(30));
            match self.head.lock().unwrap().clone() {
                Some(text) => Ok(infiniterm_core::file_source::GitHead {
                    repo: "/srv".into(),
                    rel: path.trim_start_matches("/srv/").into(),
                    text,
                }),
                None => Err(FileError::new(Code::NotFound, "not a git repository")),
            }
        }
        fn git_changes(&self, _: &str) -> Result<infiniterm_core::git::Changes, FileError> {
            std::thread::sleep(std::time::Duration::from_millis(30));
            self.changes
                .lock()
                .unwrap()
                .clone()
                .unwrap_or_else(|| Err(FileError::new(Code::NotFound, "not a git repository")))
        }
        fn git_show(&self, _: &str, path: &str) -> Result<String, FileError> {
            Ok(self
                .shown
                .lock()
                .unwrap()
                .get(path)
                .cloned()
                .unwrap_or_default())
        }
        fn watch(&self, _: &str) -> Result<Watch, FileError> {
            if !*self.can_watch.lock().unwrap() {
                return Err(FileError::new(Code::Unsupported, "no watching"));
            }
            let (tx, rx) = channel();
            *self.fire.lock().unwrap() = Some(tx);
            Ok(Watch::new(rx, Box::new(|| {})))
        }
        fn read(&self, path: &str) -> Result<FileData, FileError> {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if let Some(e) = self.read_error.lock().unwrap().clone() {
                return Err(e);
            }
            match &*self.file.lock().unwrap() {
                Some((text, mtime)) => Ok(FileData {
                    bytes: text.clone().into_bytes(),
                    mtime_ms: Some(*mtime),
                }),
                None => Err(FileError::new(Code::NotFound, format!("{path}: not found"))),
            }
        }
        fn write(
            &self,
            path: &str,
            bytes: &[u8],
            expect: Option<u64>,
        ) -> Result<Option<u64>, FileError> {
            std::thread::sleep(std::time::Duration::from_millis(100));
            self.writes
                .lock()
                .unwrap()
                .push((String::from_utf8_lossy(bytes).into(), expect));
            let mut file = self.file.lock().unwrap();
            if let (Some(want), Some((_, now))) = (expect, file.as_ref()) {
                if *now != want {
                    return Err(FileError::new(
                        Code::ChangedOnHost,
                        format!("{path}: changed on the host"),
                    )
                    .with_mtime(Some(*now)));
                }
            }
            let next = file.as_ref().map_or(1, |(_, m)| m + 1);
            *file = Some((String::from_utf8_lossy(bytes).into(), next));
            Ok(Some(next))
        }
    }

    fn host_body(host: &Arc<FakeHost>, path: &str) -> EditorBody {
        let mut b = body();
        b.source = host.clone();
        b.load(path, false, 0.);
        b
    }

    fn settle(b: &mut EditorBody, now: f64) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while (b.host_load.is_some()
            || b.host_save.is_some()
            || b.host_disk.is_some()
            || b.host_picture.is_some())
            && std::time::Instant::now() < deadline
        {
            b.take_host_answers(now);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        b.take_host_answers(now);
        assert!(
            b.host_load.is_none()
                && b.host_save.is_none()
                && b.host_disk.is_none()
                && b.host_picture.is_none(),
            "an answer never came"
        );
    }

    fn notices(b: &mut EditorBody) -> Vec<String> {
        b.take_events()
            .into_iter()
            .filter_map(|e| match e {
                EditorEvent::Notice(n) => Some(n),
                _ => None,
            })
            .collect()
    }

    // The card never waits for the host: it says it is loading, takes no
    // typing, and has the text when the answer is in.
    #[test]
    fn a_host_file_loads_on_a_thread_and_takes_no_typing_until_it_is_in() {
        let host = FakeHost::with("fn main() {}\n", 5);
        let started = std::time::Instant::now();
        let mut b = host_body(&host, "/srv/a.rs");
        assert!(
            started.elapsed() < std::time::Duration::from_millis(80),
            "load waited on the host"
        );
        assert!(b.host_locked, "no typing while loading");
        assert_eq!(b.buffer.text(), "Loading from the host...");
        settle(&mut b, 1.);
        assert_eq!(b.buffer.text(), "fn main() {}\n");
        assert!(!b.host_locked && !b.is_dirty());
        assert_eq!(b.disk_stamp, Some(5));
        // A save while loading is refused, with nothing sent.
        let slow = FakeHost::with("x", 1);
        let mut loading = host_body(&slow, "/srv/b.txt");
        loading.save("/srv/b.txt", 0.);
        assert!(slow.writes.lock().unwrap().is_empty());
        assert!(notices(&mut loading)
            .iter()
            .any(|n| n.contains("not loaded")));
    }

    // A file that is not on the host is a new one, as a local path is; a
    // host that cannot be read leaves the card locked with the reason, so a
    // save can never overwrite a file nobody could read.
    #[test]
    fn a_missing_host_file_is_a_new_one_and_an_unreadable_one_stays_locked() {
        let host = FakeHost::with("", 1);
        *host.file.lock().unwrap() = None;
        let mut new = host_body(&host, "/srv/new.txt");
        settle(&mut new, 1.);
        assert!(!new.host_locked && new.buffer.text().is_empty());
        assert!(notices(&mut new)
            .iter()
            .any(|n| n.contains("new file on the host")));

        let down = FakeHost::with("real contents", 3);
        *down.read_error.lock().unwrap() = Some(FileError::new(Code::Lost, "mini: lost"));
        let mut b = host_body(&down, "/srv/real.txt");
        settle(&mut b, 1.);
        assert!(b.host_locked, "locked: a save would replace the real file");
        assert!(b
            .buffer
            .text()
            .contains("Could not read this file from the host"));
        b.save("/srv/real.txt", 2.);
        assert!(
            down.writes.lock().unwrap().is_empty(),
            "nothing was written"
        );
    }

    // The save expects the file as it was read; a refusal keeps the changes,
    // says so, and a second save overwrites on purpose.
    #[test]
    fn a_save_is_refused_when_the_host_file_changed_and_a_second_save_overwrites_it() {
        let host = FakeHost::with("one\n", 10);
        let mut b = host_body(&host, "/srv/a.txt");
        settle(&mut b, 1.);
        b.buffer.set_text("mine\n", 2.);
        // The first save goes through, expecting mtime 10.
        b.save("/srv/a.txt", 2.);
        settle(&mut b, 3.);
        assert_eq!(host.writes.lock().unwrap().last().unwrap().1, Some(10));
        assert!(
            !b.is_dirty() && b.disk_stamp == Some(11),
            "{:?}",
            b.disk_stamp
        );
        assert!(notices(&mut b).iter().any(|n| n.starts_with("saved")));
        // Somebody changes the file on the host; the next save is refused.
        host.change_under_the_editor("theirs\n", 99);
        b.buffer.set_text("mine again\n", 4.);
        b.save("/srv/a.txt", 4.);
        settle(&mut b, 5.);
        assert_eq!(
            host.file.lock().unwrap().clone().unwrap().0,
            "theirs\n",
            "nothing was overwritten"
        );
        assert!(b.is_dirty(), "the changes are kept");
        assert!(notices(&mut b)
            .iter()
            .any(|n| n.contains("changed on the host") && n.contains("Save again")));
        assert_eq!(b.disk_stamp, Some(99), "it now expects the host's file");
        // Saving again overwrites on purpose.
        b.save("/srv/a.txt", 6.);
        settle(&mut b, 7.);
        assert_eq!(host.file.lock().unwrap().clone().unwrap().0, "mine again\n");
        assert!(!b.is_dirty());
    }

    // The poll asks the host and treats what comes back like a local change:
    // a clean buffer takes it, a dirty one is told and keeps its changes.
    #[test]
    fn the_host_poll_updates_a_clean_buffer_and_only_tells_a_dirty_one() {
        let host = FakeHost::with("v1\n", 1);
        let mut b = host_body(&host, "/srv/a.txt");
        settle(&mut b, 1.);
        host.change_under_the_editor("v2\n", 2);
        b.last_host_poll = -1e9;
        b.idle(DISK_POLL_MS * 5.);
        settle(&mut b, DISK_POLL_MS * 5.);
        assert_eq!(b.buffer.text(), "v2\n", "a clean buffer follows the host");
        b.buffer.set_text("typing\n", 1.);
        host.change_under_the_editor("v3\n", 3);
        b.last_host_poll = -1e9;
        b.idle(DISK_POLL_MS * 10.);
        settle(&mut b, DISK_POLL_MS * 10.);
        assert_eq!(b.buffer.text(), "typing\n", "a dirty buffer keeps its text");
        assert!(notices(&mut b)
            .iter()
            .any(|n| n.contains("changed on disk")));
    }

    /// Idles the body until `done`, as frames do (the asks run on threads).
    fn idle_until(b: &mut EditorBody, mut now: f64, mut done: impl FnMut(&mut EditorBody) -> bool) {
        let stop = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !done(b) {
            assert!(std::time::Instant::now() < stop, "timed out");
            b.idle(now);
            now += 1.;
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn row_names(b: &EditorBody) -> Vec<String> {
        b.tree
            .as_ref()
            .map(|t| t.rows().into_iter().map(|r| r.entry.name).collect())
            .unwrap_or_default()
    }

    // `ift -n .` on a host: the card has no file, only a folder. The tree
    // says it is loading, never an empty list, then shows the host's names.
    #[test]
    fn a_host_tree_says_loading_then_lists_the_hosts_folder_and_opens_subfolders() {
        let host = FakeHost::with("", 1);
        host.with_dir("/srv", &[("app", true), ("README.md", false)]);
        host.with_dir("/srv/app", &[("main.py", false)]);
        let mut b = body();
        b.source = host.clone();
        b.show_tree("/srv");
        assert_eq!(b.tree_status().as_deref(), Some("Loading from the host..."));
        assert!(row_names(&b).is_empty());

        idle_until(&mut b, 1., |b| b.tree_status().is_none());
        assert_eq!(row_names(&b), vec!["app", "README.md"]);
        assert_eq!(b.tree_head_rows(), 0, "no status row once listed");

        // Opening a folder lists it on the host too, and the rows follow.
        b.tree.as_mut().unwrap().cursor = 0;
        b.tree_open_entry();
        idle_until(&mut b, 100., |b| row_names(b).len() == 3);
        assert_eq!(row_names(&b), vec!["app", "main.py", "README.md"]);
        assert_eq!(
            b.tree.as_ref().unwrap().rows()[1].entry.path,
            "/srv/app/main.py"
        );
    }

    // An error from the host shows in the card as text, with the reason, and
    // a notice; a fixed host recovers on the next look.
    #[test]
    fn a_host_error_shows_as_text_in_the_tree_and_recovers() {
        let host = FakeHost::with("", 1);
        host.with_dir("/srv", &[("a.txt", false)]);
        *host.list_error.lock().unwrap() =
            Some(FileError::new(Code::Denied, "/srv: permission denied"));
        let mut b = body();
        b.source = host.clone();
        b.show_tree("/srv");
        idle_until(&mut b, 1., |b| {
            b.tree_status()
                .is_some_and(|s| s.contains("permission denied"))
        });
        assert!(b
            .tree_status()
            .unwrap()
            .starts_with("Could not list this folder on the host"));
        assert_eq!(
            b.tree_head_rows(),
            1,
            "the text takes a row, clicks stay aligned"
        );
        assert!(notices(&mut b)
            .iter()
            .any(|n| n.contains("permission denied")));

        *host.list_error.lock().unwrap() = None;
        idle_until(&mut b, 10_000., |b| b.tree_status().is_none());
        assert_eq!(row_names(&b), vec!["a.txt"]);
    }

    // A host without watching (an older ift) is polled; one with it is told:
    // a change under a watched file is found long before the poll is due.
    #[test]
    fn a_watch_on_the_open_host_file_finds_a_change_without_waiting_for_the_poll() {
        let host = FakeHost::with("v1\n", 1);
        *host.can_watch.lock().unwrap() = true;
        let mut b = host_body(&host, "/srv/a.txt");
        settle(&mut b, 1.);
        b.last_host_poll = -1e9;
        let t = DISK_POLL_MS * 5.;
        idle_until(&mut b, t, |b| b.file_watch.is_some());
        settle(&mut b, t);

        host.change_under_the_editor("v2\n", 2);
        // Not yet: nothing fired, and the poll is not due.
        b.idle(t + 1.);
        assert!(b.host_disk.is_none());
        assert_eq!(b.buffer.text(), "v1\n");
        host.fire
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .send(())
            .unwrap();
        b.idle(t + 2.);
        settle(&mut b, t + 2.);
        assert_eq!(b.buffer.text(), "v2\n", "the watch's event was enough");

        // The link drops: the watch closes, the file is looked at, and a new
        // watch is set at the next poll.
        *host.fire.lock().unwrap() = None;
        host.change_under_the_editor("v3\n", 3);
        b.idle(t + 3.);
        settle(&mut b, t + 3.);
        assert_eq!(b.buffer.text(), "v3\n");
        assert!(b.file_watch.is_none());
    }

    // The open file removed on the host: said once, the text stays, a save
    // writes it again, and a file made there later is read like any change.
    #[test]
    fn a_host_file_deleted_under_the_card_is_said_once_and_a_save_makes_it_again() {
        let host = FakeHost::with("keep me\n", 1);
        let mut b = host_body(&host, "/srv/a.txt");
        settle(&mut b, 1.);
        notices(&mut b);
        *host.file.lock().unwrap() = None;
        for n in 1..=3 {
            b.last_host_poll = -1e9;
            b.idle(DISK_POLL_MS * (4 + n) as f64);
            settle(&mut b, DISK_POLL_MS * (4 + n) as f64);
        }
        let said = notices(&mut b);
        assert_eq!(
            said.iter()
                .filter(|n| n.contains("deleted on the host"))
                .count(),
            1,
            "{said:?}"
        );
        assert_eq!(b.buffer.text(), "keep me\n");

        b.save("/srv/a.txt", 5.);
        settle(&mut b, 5.);
        std::thread::sleep(std::time::Duration::from_millis(150));
        b.take_host_answers(6.);
        assert_eq!(host.file.lock().unwrap().clone().unwrap().0, "keep me\n");
    }

    // A picture on the host is fetched to the cache and drawn from there: the
    // card says it is loading, then has an image path on this Mac; a changed
    // picture is a new path; one the host does not have is text.
    #[test]
    fn a_host_picture_is_fetched_into_the_cache_and_follows_a_change() {
        let cache = std::env::temp_dir().join(format!("eb-pics-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        let host = FakeHost::with("first picture bytes", 1);
        let mut b = body();
        b.source = host.clone();
        b.picture_dir = cache.clone();
        b.load("/srv/pic.png", false, 0.);
        assert_eq!(b.buffer.text(), "Loading from the host...");
        assert!(b.image.is_none() && b.host_locked);
        settle(&mut b, 1.);
        let first = b.image.clone().expect("the cached copy is shown");
        assert!(first.starts_with(&*cache.to_string_lossy()), "{first}");
        assert_eq!(std::fs::read(&first).unwrap(), b"first picture bytes");
        assert!(!b.host_locked && b.buffer.text().is_empty());
        assert_eq!(b.disk_stamp, Some(1));

        host.change_under_the_editor("second, longer picture bytes", 2);
        b.last_host_poll = -1e9;
        b.idle(DISK_POLL_MS * 5.);
        settle(&mut b, DISK_POLL_MS * 5.);
        let second = b.image.clone().unwrap();
        assert_ne!(
            second, first,
            "a new path, so the old picture is not served"
        );
        assert_eq!(
            std::fs::read(&second).unwrap(),
            b"second, longer picture bytes"
        );

        // Not on the host: the card says so and shows no picture.
        *host.file.lock().unwrap() = None;
        let mut gone = body();
        gone.source = host.clone();
        gone.picture_dir = cache.clone();
        gone.load("/srv/none.png", false, 0.);
        settle(&mut gone, 1.);
        assert!(gone.image.is_none());
        assert!(gone
            .buffer
            .text()
            .contains("Could not read this picture from the host"));
        let _ = std::fs::remove_dir_all(&cache);
    }

    fn diff_body(host: &Arc<FakeHost>) -> EditorBody {
        let metrics = Metrics {
            family: "Menlo".into(),
            font_px: 13.,
            line_height: 1.4,
            cell_w: 8.,
            weight: gpui::FontWeight::NORMAL,
            bold_weight: gpui::FontWeight::BOLD,
        };
        let mut b = EditorBody::new_diff("c1", "/srv", &metrics, Size { w: 400., h: 300. });
        b.source = host.clone();
        b
    }

    fn changes_of(file: &str) -> infiniterm_core::git::Changes {
        infiniterm_core::git::Changes {
            repo: "/srv".into(),
            files: vec![infiniterm_core::git::ChangedFile {
                path: file.into(),
                added: 1,
                removed: 0,
                status: "modified",
            }],
        }
    }

    // A diff card in a joined window: the changed files and both sides of a
    // file come from the host's git and disk, on threads; the card says it is
    // loading, and a host error is its text.
    #[test]
    fn a_host_diff_lists_the_hosts_changes_and_shows_a_files_two_sides() {
        let host = FakeHost::with("a\nb\nc\n", 1);
        *host.changes.lock().unwrap() = Some(Ok(changes_of("a.txt")));
        host.shown
            .lock()
            .unwrap()
            .insert("a.txt".into(), "a\nc\n".into());
        let mut b = diff_body(&host);
        b.diff_start(None, true);
        assert_eq!(b.buffer.text(), "Loading from the host...");

        idle_until(&mut b, 1., |b| b.tree.is_some());
        assert_eq!(row_names(&b), vec!["a.txt"]);
        assert_eq!(
            b.buffer.text(),
            "",
            "the list arrived: no 'Loading' left in the text"
        );

        // Enter on the row: the merged text, the added line marked.
        let path = b.tree.as_ref().unwrap().rows()[0].entry.path.clone();
        assert_eq!(path, "/srv/a.txt");
        b.diff_open(&path);
        idle_until(&mut b, 100., |b| b.diff_state_for_test().0.is_some());
        assert_eq!(b.buffer.text(), "a\nb\nc");
        let kinds = b.diff_state_for_test().1;
        assert!(
            kinds.contains(&infiniterm_editor::diff::LineKind::Added),
            "{kinds:?}"
        );
    }

    #[test]
    fn a_host_diff_opened_on_a_file_shows_it_and_a_git_error_is_the_cards_text() {
        let host = FakeHost::with("x\ny\n", 1);
        *host.changes.lock().unwrap() = Some(Ok(changes_of("a.txt")));
        host.shown
            .lock()
            .unwrap()
            .insert("a.txt".into(), "x\n".into());
        let mut b = diff_body(&host);
        b.diff_start(Some("/srv/a.txt"), false);
        idle_until(&mut b, 1., |b| b.diff_state_for_test().0.is_some());
        assert_eq!(b.buffer.text(), "x\ny");
        assert!(b.tree.is_none(), "the list stays hidden as the card says");

        let none = FakeHost::with("", 1);
        *none.changes.lock().unwrap() =
            Some(Err(FileError::new(Code::Denied, "/srv: permission denied")));
        let mut b = diff_body(&none);
        b.diff_start(None, true);
        idle_until(&mut b, 1., |b| {
            b.buffer.text().starts_with("Could not read the host's git")
        });
        assert!(b.buffer.text().contains("permission denied"));
        assert!(notices(&mut b)
            .iter()
            .any(|n| n.contains("not a git repository")));
    }

    // The gutter on a host's file: HEAD comes from the host's git on a
    // thread, marks follow it, a commit there moves them at the slower git
    // poll, and a file outside a repository has no marks.
    #[test]
    fn a_host_files_gutter_is_made_from_the_hosts_head_and_follows_a_commit() {
        let host = FakeHost::with("a\nb\nc\n", 1);
        *host.head.lock().unwrap() = Some("a\nc\n".into());
        let mut b = host_body(&host, "/srv/a.txt");
        settle(&mut b, 1.);
        idle_until(&mut b, 1., |b| b.git_head.is_some());
        let (marks, _) = b.gutter_for();
        assert_eq!(
            marks.iter().filter(|m| **m == GutterMark::Added).count(),
            1,
            "line b is new against HEAD"
        );

        // The host commits: HEAD now has b. Not asked again before the slow
        // poll is due, then the marks clear.
        *host.head.lock().unwrap() = Some("a\nb\nc\n".into());
        b.idle(HOST_GIT_POLL_MS - 1.);
        assert_eq!(b.git_head.as_deref(), Some("a\nc\n"));
        idle_until(&mut b, HOST_GIT_POLL_MS * 3., |b| {
            b.git_head.as_deref() == Some("a\nb\nc\n")
        });
        assert!(b.gutter_for().0.iter().all(|m| *m == GutterMark::Clean));

        // Outside a repository: no HEAD, no marks, nothing said.
        *host.head.lock().unwrap() = None;
        idle_until(&mut b, HOST_GIT_POLL_MS * 6., |b| b.git_head.is_none());
        assert!(b.gutter_for().0.iter().all(|m| *m == GutterMark::Clean));
    }

    /// A local source whose git takes 200 ms a call and counts the calls
    /// (#717); everything else is the real disk.
    struct SlowGit {
        repo: String,
        head: Mutex<String>,
        heads: std::sync::atomic::AtomicUsize,
        shows: std::sync::atomic::AtomicUsize,
    }

    const SLOW_GIT_MS: u64 = 200;

    impl SlowGit {
        fn runs(&self) -> (usize, usize) {
            use std::sync::atomic::Ordering::SeqCst;
            (self.heads.load(SeqCst), self.shows.load(SeqCst))
        }
    }

    impl FileSource for SlowGit {
        fn is_local(&self) -> bool {
            true
        }
        fn home(&self) -> Result<HostPaths, FileError> {
            LocalSource.home()
        }
        fn stat(&self, path: &str) -> Result<Stat, FileError> {
            LocalSource.stat(path)
        }
        fn exists(&self, paths: &[String]) -> Result<Vec<Option<EntryKind>>, FileError> {
            LocalSource.exists(paths)
        }
        fn list(&self, path: &str) -> Result<Vec<ListEntry>, FileError> {
            LocalSource.list(path)
        }
        fn read(&self, path: &str) -> Result<FileData, FileError> {
            LocalSource.read(path)
        }
        fn write(
            &self,
            path: &str,
            bytes: &[u8],
            at: Option<u64>,
        ) -> Result<Option<u64>, FileError> {
            LocalSource.write(path, bytes, at)
        }
        fn git_head(&self, path: &str) -> Result<infiniterm_core::file_source::GitHead, FileError> {
            std::thread::sleep(std::time::Duration::from_millis(SLOW_GIT_MS));
            self.heads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let rel =
                infiniterm_core::file_source::rel_in_repo(std::path::Path::new(path), &self.repo)
                    .expect("inside the repo");
            Ok(infiniterm_core::file_source::GitHead {
                repo: self.repo.clone(),
                rel,
                text: self.head.lock().unwrap().clone(),
            })
        }
        fn git_show(&self, _: &str, _: &str) -> Result<String, FileError> {
            std::thread::sleep(std::time::Duration::from_millis(SLOW_GIT_MS));
            self.shows.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(self.head.lock().unwrap().clone())
        }
    }

    /// A folder that looks like a checkout on main (no `git` is run: the
    /// stand-in answers), with `a.txt` and `b.txt`.
    fn slow_repo(name: &str) -> (std::path::PathBuf, Arc<SlowGit>) {
        let dir = std::env::temp_dir().join(format!("ift-717-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git/refs/heads")).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(dir.join(".git/index"), "").unwrap();
        std::fs::write(dir.join(".git/refs/heads/main"), "abc\n").unwrap();
        std::fs::write(dir.join(".git/refs/heads/other"), "def\n").unwrap();
        std::fs::write(dir.join("a.txt"), "a\nb\nc\n").unwrap();
        std::fs::write(dir.join("b.txt"), "a\nb\nc\n").unwrap();
        let git = Arc::new(SlowGit {
            repo: dir.to_string_lossy().into_owned(),
            head: Mutex::new("a\nc\n".into()),
            heads: Default::default(),
            shows: Default::default(),
        });
        (dir, git)
    }

    fn slow_body(git: &Arc<SlowGit>, repos: &GitRepos, path: &std::path::Path) -> EditorBody {
        let mut b = body();
        b.source = git.clone();
        b.git_repos = repos.clone();
        b.load(&path.to_string_lossy(), false, 0.);
        b
    }

    /// Until the HEAD question in flight is answered.
    fn git_settle(b: &mut EditorBody) {
        let stop = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while b.git_ask.is_some() {
            assert!(std::time::Instant::now() < stop, "git never answered");
            b.take_host_answers(0.);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// The `k`th git poll, and its answer if it asked.
    fn git_poll(b: &mut EditorBody, k: f64) {
        b.idle(k * DISK_POLL_MS + 1.);
        git_settle(b);
    }

    /// A modification time `secs` past a fixed one, so bumps never collide.
    fn bump(path: &std::path::Path, secs: u64) {
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + secs);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(t)
            .unwrap();
    }

    // #717: git ran inline on every poll for every tab; four tabs stopped the
    // UI for 300 ms every two seconds. The load and the poll return at once
    // and the HEAD arrives later.
    #[test]
    fn the_load_and_the_poll_never_wait_for_git() {
        let (dir, git) = slow_repo("wait");
        let repos = GitRepos::default();
        let started = std::time::Instant::now();
        let mut b = slow_body(&git, &repos, &dir.join("a.txt"));
        let spent = started.elapsed();
        assert!(spent.as_millis() < 100, "the load waited {spent:?}");
        assert!(
            b.git_head.is_none() && b.git_ask.is_some(),
            "asked, not yet in"
        );
        git_settle(&mut b);
        assert_eq!(b.git_head.as_deref(), Some("a\nc\n"));
        let started = std::time::Instant::now();
        b.idle(DISK_POLL_MS + 1.);
        let spent = started.elapsed();
        assert!(b.git_ask.is_some(), "the first poll asks (no stamp yet)");
        assert!(spent.as_millis() < 100, "the poll waited {spent:?}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_unchanged_repo_runs_no_git_and_a_commit_a_checkout_and_an_edit_run_it_once() {
        let (dir, git) = slow_repo("stamp");
        let repos = GitRepos::default();
        let mut b = slow_body(&git, &repos, &dir.join("a.txt"));
        git_settle(&mut b);
        assert_eq!(git.runs(), (1, 0), "the load: where the file is, and HEAD");
        // The first poll takes the stamp the load could not (the repo was
        // not known yet): one `git show`, then nothing while nothing moves.
        git_poll(&mut b, 1.);
        assert_eq!(git.runs(), (1, 1));
        for k in 2..5 {
            git_poll(&mut b, k as f64);
        }
        assert_eq!(git.runs(), (1, 1), "an unchanged repo: no git at all");
        let mut k = 5.;
        let mut once = |b: &mut EditorBody, what: &str| {
            let before = git.runs().1;
            git_poll(b, k);
            git_poll(b, k + 1.);
            k += 2.;
            assert_eq!(git.runs(), (1, before + 1), "{what}: one run");
        };
        bump(&dir.join(".git/refs/heads/main"), 1);
        once(&mut b, "a commit");
        std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/other\n").unwrap();
        bump(&dir.join(".git/HEAD"), 2);
        once(&mut b, "a checkout");
        bump(&dir.join("a.txt"), 3);
        once(&mut b, "an edit of the file");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn two_tabs_in_one_repo_learn_the_repo_once() {
        let (dir, git) = slow_repo("share");
        let repos = GitRepos::default();
        let mut a = slow_body(&git, &repos, &dir.join("a.txt"));
        git_settle(&mut a);
        let mut b = slow_body(&git, &repos, &dir.join("b.txt"));
        git_settle(&mut b);
        assert_eq!(
            git.runs(),
            (1, 1),
            "the second tab knew the repo: `git show` only, no `rev-parse`"
        );
        assert_eq!(b.git_head.as_deref(), Some("a\nc\n"));
        // A tab of another app (its own map) does not see it.
        let mut c = slow_body(&git, &GitRepos::default(), &dir.join("b.txt"));
        git_settle(&mut c);
        assert_eq!(git.runs(), (2, 1));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_gutter_from_a_thread_answer_is_the_same_as_from_head_directly() {
        let (dir, git) = slow_repo("marks");
        let mut b = slow_body(&git, &GitRepos::default(), &dir.join("a.txt"));
        assert!(
            b.gutter_for().0.iter().all(|m| *m == GutterMark::Clean),
            "before"
        );
        git_settle(&mut b);
        let want = gutter_marks("a\nc\n", "a\nb\nc\n");
        let (marks, deleted) = b.gutter_for();
        assert_eq!((marks.to_vec(), deleted.to_vec()), want);
        assert_eq!(marks.iter().filter(|m| **m == GutterMark::Added).count(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_host_that_cannot_watch_is_polled_and_not_asked_to_watch_again() {
        let host = FakeHost::with("v1\n", 1);
        let mut b = host_body(&host, "/srv/a.txt");
        settle(&mut b, 1.);
        b.last_host_poll = -1e9;
        idle_until(&mut b, DISK_POLL_MS * 5., |b| b.file_watch_unsupported);
        assert!(b.file_watch.is_none());
        host.change_under_the_editor("v2\n", 2);
        b.last_host_poll = -1e9;
        b.idle(DISK_POLL_MS * 9.);
        settle(&mut b, DISK_POLL_MS * 9.);
        assert_eq!(b.buffer.text(), "v2\n");
    }
}
