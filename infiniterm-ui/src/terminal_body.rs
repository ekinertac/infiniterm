//! The terminal inside a card: one grid bound to one PTY, painted as shaped
//! lines at the zoomed font size. Port of `TerminalCard.svelte` on the
//! spike's painter (`spikes/canvas/src/terminal.rs`).
//!
//! Owns the emulator and the encoders and nothing else: the frame, the
//! handles and the focus ring are the card frame's, zoom is the canvas's.
//! Bytes arrive through `feed` from the scheduler (one budget per frame,
//! the term-zoom spike's shape); keys the app did not claim are encoded
//! here (`infiniterm-term::keys`); the mouse goes to the program when it
//! asked for it and scrolls the scrollback otherwise. URLs and confirmed
//! paths in the output underline under a Cmd+hover and open with Cmd+click, the same
//! path as `ift <path>`. A plain click only focuses the card.
//!
//! Size follows the card's rect in world units at scale 1: the grid is
//! however many cells fit, and the PTY is told, so programs reflow. Zooming
//! changes nothing about the grid, only the pixel size it is drawn at.
//!
//! A drag selects text (two clicks a word, three a line) and Cmd+C copies
//! it; the selection lives in the grid, on the text, so it survives a
//! scroll. The cursor blinks only in the focused card and only when the
//! settings say so; an unfocused card shows a hollow cursor under a scrim
//! the colour of its ground, which is the reference's dimming. A shell that
//! could not start leaves the card showing why, and a click on that retries.
use crate::body::{BodyAction, CardBody};
use gpui::{
    fill, font, outline, point, px, size, App, Bounds, ClipboardItem, FontStyle, FontWeight, Hsla,
    Keystroke, Pixels, SharedString, TextRun, Window,
};
use infiniterm_core::backend::PaneId;
use infiniterm_core::git_repo::Repo;
use infiniterm_core::grid::{Point, Size};
use infiniterm_core::ift::{open_plan, PathKind};
use infiniterm_core::links::{find_links_in, merge_hyperlinks, Found, LinkKind};
use infiniterm_core::links_fs::path_kinds;
use infiniterm_term::grid::{CursorKind, Frame, Grid, SelectKind, TermEvent, SPACER};
use infiniterm_term::keys::{encode, encode_with, focus_report, paste, Key};
use infiniterm_term::mouse::{self, Mods, MouseButton};
use infiniterm_term::palette::Palette;

/// Inset from the card's edge to the first cell, in world units.
const PAD: f64 = 6.;

thread_local! {
    /// Milliseconds spent this second in frame building, link scanning,
    /// shaping and glyph painting, summed over every body; `paint.rs`
    /// reports and resets it under `INFINITERM_KEYLOG`.
    static TIMING: std::cell::Cell<[f64; 4]> = const { std::cell::Cell::new([0.; 4]) };
}

pub fn timing_take() -> [f64; 4] {
    TIMING.with(|t| t.replace([0.; 4]))
}

/// Wall-clock milliseconds, for the `[sel]` log lines: the same clock in the
/// event handler and the paint, so their difference is the lag.
fn wall_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0., |d| d.as_secs_f64() * 1000.)
}

fn timing_add(slot: usize, since: std::time::Instant) {
    TIMING.with(|t| {
        let mut v = t.get();
        v[slot] += since.elapsed().as_secs_f64() * 1000.;
        t.set(v);
    });
}

/// Half a blink, xterm.js's interval. The cursor is solid for this long
/// after any key, so it never blinks away while you type.
const BLINK_MS: f64 = 600.;

/// The spawn-error text's font size.
const ERROR_FONT_PX: f64 = 12.;
/// The spawn-error block's inset from the card's edge.
const ERROR_PAD_PX: f64 = 16.;
/// The spawn-error lines are spaced looser than the terminal's own rows.
const ERROR_LINE_HEIGHT_RATIO: f64 = 1.5;
/// Half a line between the spawn-error's three blocks (the message, the
/// error, and the retry hint).
const ERROR_BLOCK_GAP_RATIO: f64 = 0.5;
/// The beam and underline cursors' stroke: thicker than a hairline so they
/// still read as a cursor rather than a line in the grid.
const TERM_CURSOR_STROKE_PX: f32 = 2.;
/// A link's underline sits just clear of the glyphs' descenders.
const LINK_UNDERLINE_OFFSET_PX: f32 = 1.5;
/// Dim text (SGR faint) is drawn at this alpha rather than a different
/// weight, since the grid has no font-weight axis for dimness.
const TERM_DIM_ALPHA: f32 = 0.6;
/// The line where a grid smaller than its card ends (#805): faint enough to
/// read as an edge, not a border, against any terminal theme.
const GRID_EDGE_ALPHA: f32 = 0.25;
/// A single wheel tick never sends more than this many scrolled lines to a
/// mouse-aware program or the alternate screen: a fast trackpad fling must
/// not flood it.
const WHEEL_MAX_LINES_PER_EVENT: u32 = 10;

pub struct TerminalBody {
    pub pane: Option<PaneId>,
    pub grid: Grid,
    pub palette: Palette,
    pub font_family: String,
    pub weight: FontWeight,
    pub bold_weight: FontWeight,
    pub font_px: f64,
    pub line_height: f64,
    /// The cell width at `font_px`, measured once from the font.
    pub cell_w: f64,
    pub cwd: String,
    /// The card's directory, for resolving paths in the output.
    pub error: Option<String>,
    /// `ift attach` holds this card's session (`Card.displaced`): a banner
    /// says so and keys are swallowed, since they would reach nothing. The
    /// next check of the daemon's meta is due at `readopt_due`, in ms;
    /// `wants_frame` asks for a frame then, and `terminals.rs` does the
    /// check in its reconcile. Once a second: a file read per displaced
    /// card, and a second's lag after Ctrl+\ is not felt.
    pub displaced: bool,
    /// A viewer's card whose connection to the host's session ended (#442):
    /// what it says, and when it joins again. `displaced` is set with it, so
    /// the screen stays and keys are refused.
    pub lost: Option<LostLink>,
    /// A viewer's card the host has not started a shell for yet shows a note
    /// (#423); set once it is shown, cleared when the session arrives.
    pub waiting_note: bool,
    pub readopt_due: f64,
    /// Bytes to write to the pty: the ui drains them after each event.
    pub outgoing: Vec<Vec<u8>>,
    /// The person at this window clicked in the card since the last drain
    /// (#805): with a key or a paste (`outgoing`), it takes the pty's size
    /// back from a phone that holds it. A click sends nothing when the
    /// program asked for no mouse reports, hence a flag of its own.
    pub clicked: bool,
    /// What the EMULATOR answered a program with: a colour query, device
    /// attributes, a cursor report. Kept apart from `outgoing`, which is
    /// what the person typed, because under tmux these must not be sent at
    /// all: tmux is the terminal from the program's point of view and
    /// answers them itself, and a second answer arrives as keystrokes.
    pub replies: Vec<Vec<u8>>,
    /// Output arrived since the last paint.
    pub dirty: bool,
    /// The wheel's fraction of a line, carried between events.
    wheel_carry: crate::chrome::WheelCarry,
    pub title: Option<String>,
    /// OSC 52: text a program put on the clipboard, taken by the ui.
    pub clipboard_out: Option<String>,
    /// What the shell's line editor has selected (Shift+Arrow at a zsh
    /// prompt, shell/infiniterm.zsh), for Cmd+C and Cmd+X when the grid
    /// has no selection of its own.
    line_selection: Option<String>,
    /// `terminal.cursorBlink`, `ui.inactiveDim`; the ui keeps them current.
    pub blink: bool,
    pub inactive_dim: f64,
    /// `terminal.padding`: the inset between the card's edge and its
    /// text. `PAD` until the reconcile hands over the setting.
    pub pad: f64,
    /// `terminal.copyOnSelect`: a finished mouse selection goes to the
    /// clipboard (through `clipboard_out`, flushed with the output).
    pub copy_on_select: bool,
    /// `terminal.scrollMultiplier`.
    pub scroll_multiplier: f64,
    /// Too many cells on screen for glyphs to be affordable this frame;
    /// set by `paint_world` from the frame's budget.
    crowded: bool,
    /// The last paint drew bars, not glyphs (`draws_bars`).
    bars: bool,
    /// A selection drag has left the card by the top (negative) or bottom
    /// (positive) edge: the grid scrolls this many lines a frame, growing
    /// with the distance, and the selection follows to the edge row. Set
    /// by `mouse_move`, applied in `paint`, cleared on the release.
    autoscroll: f64,
    /// The last pointer position of a selection drag, for the autoscroll's
    /// column.
    drag_local: Point,
    /// When the blink clock last restarted (a key), and the phase and focus
    /// of the last paint, so `wants_frame` can say when the next flip is due.
    blink_epoch: f64,
    painted_phase: bool,
    painted_focused: bool,
    /// Where the last paint put the card, for `caret_bounds`.
    painted_bounds: Option<Bounds<Pixels>>,
    /// A drag selecting text.
    selecting: bool,
    /// The rows as last built; `Grid::update_frame` touches only the
    /// damaged ones.
    frame: Frame,
    /// The last frame's links, per row, with whether the filesystem said yes.
    links: Vec<Vec<(Found, Option<PathKind>)>>,
    /// The GitHub repository of the card's directory, read when the directory
    /// changes: what a bare `#349` in the output links to (#335).
    repo: Option<(String, Option<Repo>)>,
    link_texts: Vec<String>,
    /// The OSC 8 spans each row was scanned with, to tell a row whose text
    /// is the same but whose links are not.
    link_spans: Vec<Vec<(usize, usize, String)>>,
    hover: Option<(usize, usize)>,
    /// A button held for a drag the program is following.
    dragging: Option<MouseButton>,
    /// The cell last reported as a hover to a program in mouse mode 1003, so
    /// a report goes out once per cell, as xterm sends it, not once per pixel.
    hover_reported: Option<(usize, usize)>,
    /// Whether the card had the keyboard (and the window was active) at the
    /// last paint: a change is reported to a program in focus mode 1004.
    /// `None` until the first paint, which reports nothing.
    focus_reported: Option<bool>,
    scale: f64,
    cols: usize,
    rows: usize,
    /// A viewer's terminal (#423, `ift join`) is drawn at the HOST's columns
    /// and rows, since the shell wraps to those; set each frame from the
    /// pane, `None` everywhere else, where the card's size decides.
    pub fixed_cells: Option<(usize, usize)>,
    /// A viewer's terminal (#555): its paths are the HOST's, so they are not
    /// checked against this Mac's disk (that found nothing and dropped the
    /// click); every path-like text is a link and a click asks the host.
    pub remote_paths: bool,
    /// `terminal.linkPrefixes` (#871): the app links an OSC 8 hyperlink may
    /// be. A change rescans the rows as they are next rebuilt.
    link_prefixes: Vec<String>,
    /// Each row shaped ONCE, keyed by what it was shaped from, so a row
    /// that did not change is not shaped again. htop repaints every second;
    /// the other 39 rows of the other 24 cards do not.
    shaped: Vec<(u64, ShapedRow)>,
}

/// A row shaped as one line, with what the painter needs to put every
/// glyph at ITS CELL rather than where the shaper left it: the shaper's
/// advances are the font's (a Nerd Font icon or an emoji has its fallback
/// font's width, a ligature has one glyph for two cells), and following
/// them drifted a long row tens of pixels off the grid. The row used to be
/// shaped in 24-cell ASCII chunks with every other glyph shaped alone for
/// that reason, which made a Claude card row fifteen-plus `shape_line`
/// calls and a zoom over a dense canvas 30 ms a frame. One call, then each
/// glyph goes to `cell_w * col` plus its offset from the first glyph of
/// its own character, so a combining mark stays on its base and a
/// ligature keeps its shape.
#[derive(Default)]
struct ShapedRow {
    line: Option<gpui::ShapedLine>,
    /// One per byte of the shaped text: which character slot it belongs to.
    slot_of_byte: Vec<u32>,
    slots: Vec<CharSlot>,
    /// Cell spans wearing a line, in columns: (start, len, colour, kind).
    decorations: Vec<(usize, usize, Hsla, Decoration)>,
    /// Icon cells that are painted apart from the line (`SEPARATE_ICONS`):
    /// (column, character, colour). Empty where the line draws them itself.
    icons: Vec<(usize, char, Hsla)>,
}

#[derive(Clone, Copy)]
struct CharSlot {
    col: usize,
    color: Hsla,
    /// Whitespace paints nothing; skipping it is most of a sparse row.
    blank: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Decoration {
    Underline,
    Strikethrough,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Metrics {
    pub family: String,
    pub font_px: f64,
    pub line_height: f64,
    pub cell_w: f64,
    /// `terminal.fontWeight` and `fontWeightBold`, resolved.
    pub weight: FontWeight,
    pub bold_weight: FontWeight,
}

impl Metrics {
    /// The font at the configured weight.
    pub fn font(&self) -> gpui::Font {
        let mut f = term_font(&self.family);
        f.weight = self.weight;
        f
    }
}

/// The family the app bundles for Nerd Font icons (`assets/fonts/`,
/// registered in `main.rs`): the prompt's powerline arrows, git and folder
/// glyphs live in Unicode's private use area, which only a Nerd Font has,
/// and CoreText does not borrow an installed font for that range on its own.
/// So a card in Menlo drew empty boxes where every other terminal drew
/// icons, even on a Mac full of Nerd Fonts (the MacBook Air, 2026-09-24).
/// WezTerm ships the same font as its fallback for the same reason.
#[cfg_attr(windows, allow(dead_code))]
pub const ICON_FONT: &str = crate::icon_font::ICON_FONT_POSTSCRIPT;

/// The terminal's font with the icon font behind it, so a glyph the
/// configured family lacks is looked for there before anywhere else.
pub fn term_font(family: &str) -> gpui::Font {
    #[cfg_attr(windows, allow(unused_mut))]
    let mut f = font(family.to_string());
    // Not on Windows: its fallback list is matched by family name in the
    // system collection, where the bundled font is not, so naming it only
    // logged an error. Icons are painted apart there (`SEPARATE_ICONS`).
    #[cfg(not(windows))]
    {
        f.fallbacks = Some(gpui::FontFallbacks::from_fonts(vec![ICON_FONT.to_string()]));
    }
    f
}

/// Whether a row's icon characters are painted apart from its text line
/// (`icon_glyph`). True where gpui cannot fall back to a font the app
/// bundled and cannot mix it into the line either (Windows); elsewhere the
/// fallback list does it.
///
/// Why not a run of the icon font inside the line, which was the first try:
/// gpui builds ONE DirectWrite layout per line and takes the font
/// collection (system or custom) from its FIRST run. The bundled font lives
/// in the custom collection and Cascadia Mono in the system one, so a line
/// mixing them looks the second family up in the wrong collection and gets
/// the default face: the prompt's digits and letters came out in Segoe UI
/// (measured 2026-10-22: glyph advances 3.8, 7.5, 3.0 where a mono face
/// gives one width). The icon, shaped alone, starts in the right collection.
#[cfg(windows)]
const SEPARATE_ICONS: bool = true;
#[cfg(not(windows))]
const SEPARATE_ICONS: bool = false;

/// The bundled font's family, for `icon_glyph`.
#[cfg(windows)]
const ICON_FAMILY: &str = crate::icon_font::ICON_FONT_FAMILY;
#[cfg(not(windows))]
const ICON_FAMILY: &str = "Symbols Nerd Font Mono";

impl TerminalBody {
    pub fn new(
        metrics: &Metrics,
        palette: Palette,
        world: Size,
        scrollback: usize,
        cwd: String,
    ) -> TerminalBody {
        let (cols, rows) = Self::cells_for(
            world,
            metrics.cell_w,
            metrics.font_px * metrics.line_height,
            PAD,
        );
        TerminalBody {
            pane: None,
            grid: Grid::new(cols, rows, scrollback),
            palette,
            font_family: metrics.family.clone(),
            weight: metrics.weight,
            bold_weight: metrics.bold_weight,
            font_px: metrics.font_px,
            line_height: metrics.line_height,
            cell_w: metrics.cell_w,
            cwd,
            error: None,
            crowded: false,
            bars: false,
            autoscroll: 0.,
            drag_local: Point { x: 0., y: 0. },
            displaced: false,
            lost: None,
            waiting_note: false,
            readopt_due: 0.,
            outgoing: vec![],
            clicked: false,
            replies: vec![],
            dirty: true,
            wheel_carry: crate::chrome::WheelCarry::default(),
            pad: PAD,
            copy_on_select: false,
            scroll_multiplier: 1.,
            title: None,
            clipboard_out: None,
            line_selection: None,
            blink: true,
            inactive_dim: crate::chrome::INACTIVE_DIM_DEFAULT,
            blink_epoch: 0.,
            painted_phase: true,
            painted_bounds: None,
            painted_focused: false,
            selecting: false,
            frame: Frame::default(),
            links: vec![],
            repo: None,
            link_texts: vec![],
            link_spans: vec![],
            hover: None,
            dragging: None,
            hover_reported: None,
            focus_reported: None,
            scale: 1.,
            cols,
            fixed_cells: None,
            remote_paths: false,
            link_prefixes: vec![],
            rows,
            shaped: vec![],
        }
    }

    fn cells_for(world: Size, cell_w: f64, line_h: f64, pad: f64) -> (usize, usize) {
        let cols = ((world.w - pad * 2.) / cell_w).floor().max(2.) as usize;
        let rows = ((world.h - pad * 2.) / line_h).floor().max(1.) as usize;
        (cols, rows)
    }

    pub fn cols(&self) -> u16 {
        self.cols as u16
    }

    pub fn rows(&self) -> u16 {
        self.rows as u16
    }

    /// One budget's worth of output.
    /// See `Grid::assume_kitty_keys`: an adopted pane's program announced
    /// itself before we were attached.
    pub fn assume_kitty_keys(&mut self) {
        self.grid.assume_kitty_keys();
    }

    pub fn kitty_keys(&self) -> bool {
        self.grid.kitty_keys()
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.grid.advance(bytes);
        self.dirty = true;
        self.drain_events();
    }

    /// History from a daemon's ring, on adopt. The bytes go to the grid
    /// like live output; the EVENTS do not. A query in the history (the
    /// kitty keyboard question, a colour request, a cursor report) was
    /// answered live, back when the program asked it, by whoever was
    /// attached then. Answering it again now sends the reply into the
    /// program's input as if it had just asked, which is the same mistake
    /// tmux made by answering beside us (bug 9). An OSC 52 in the history
    /// would put months-old text on the clipboard. The title is kept: the
    /// last one set is still the program's name for itself.
    pub fn feed_replay(&mut self, bytes: &[u8]) {
        self.grid.advance(bytes);
        self.dirty = true;
        for event in self.grid.take_events() {
            if let TermEvent::Title(t) = event {
                self.title = Some(t);
            }
        }
    }

    /// A session that died with the machine: its ring from disk, a line
    /// saying so, and every mode the dead program left on turned off
    /// (alternate screen, mouse, bracketed paste, hidden cursor, kitty
    /// flags), or the fresh shell would type into Claude's leftover screen.
    pub fn feed_lost_session(&mut self, ring: &[u8], when: &str, resume: Option<&str>) {
        self.feed_replay(ring);
        self.feed_replay(lost_session_tail(when, resume).as_bytes());
        self.grid.forget_kitty_keys();
    }

    fn drain_events(&mut self) {
        for event in self.grid.take_events() {
            match event {
                TermEvent::Write(s) => self.replies.push(s.into_bytes()),
                TermEvent::Title(t) => self.title = Some(t),
                // The reference does nothing on a bell either.
                TermEvent::Bell => {}
                TermEvent::Clipboard(text) => self.clipboard_out = Some(text),
                TermEvent::LineSelection(text) => {
                    self.line_selection = Some(text).filter(|t| !t.is_empty())
                }
            }
        }
    }

    pub fn set_palette(&mut self, palette: Palette) {
        self.palette = palette;
        self.grid.set_palette_changed();
        self.dirty = true;
    }

    /// What the card shows with its colours, for `ift read --ansi`
    /// (`Frame::ansi`). The rows are brought up to date the way a paint does
    /// it, links included: `update_frame` takes the grid's damage, so a paint
    /// after this one would otherwise skip the rows built here and leave
    /// their links stale. A hidden window does not paint, and is read too.
    pub fn ansi_text(&mut self, last: Option<usize>) -> String {
        let mut frame = std::mem::take(&mut self.frame);
        let rebuilt = self.grid.update_frame(&self.palette, &mut frame);
        self.refresh_links(&frame, &rebuilt);
        let text = frame.ansi(last);
        self.frame = frame;
        text
    }

    /// Metrics changed (a settings edit): the grid is re-counted, which the
    /// reference's `refit` rule insists on, and the caller resizes the PTY.
    pub fn set_metrics(&mut self, metrics: &Metrics, world: Size) -> bool {
        self.font_family = metrics.family.clone();
        self.weight = metrics.weight;
        self.bold_weight = metrics.bold_weight;
        self.font_px = metrics.font_px;
        self.line_height = metrics.line_height;
        self.cell_w = metrics.cell_w;
        self.refit(world)
    }

    /// The card's rect changed: re-count the grid. True when the PTY needs
    /// telling.
    pub fn refit_to(&mut self, world: Size) -> bool {
        self.refit(world)
    }

    /// A viewer's grid at the host's size (#423). The replay is the host's
    /// bytes, written for the host's columns; parsed at the card's own size
    /// first, a full-screen program's cursor moves land in the wrong rows and
    /// the screen stays garbled until something redraws it.
    pub fn fit_host_cells(&mut self, cols: usize, rows: usize) {
        self.fixed_cells = Some((cols, rows));
        if cols != self.cols || rows != self.rows {
            self.cols = cols;
            self.rows = rows;
            self.grid.resize(cols, rows);
        }
    }

    /// A fresh screen for a replay that starts from the ring's beginning.
    pub fn reset_for_replay(&mut self) {
        self.grid.reset();
        self.links.clear();
        self.shaped.clear();
        self.dirty = true;
    }

    fn refit(&mut self, world: Size) -> bool {
        let (cols, rows) = self.fixed_cells.unwrap_or_else(|| {
            Self::cells_for(
                world,
                self.cell_w,
                self.font_px * self.line_height,
                self.pad,
            )
        });
        if cols == self.cols && rows == self.rows {
            return false;
        }
        self.cols = cols;
        self.rows = rows;
        self.grid.resize(cols, rows)
    }

    fn write(&mut self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            self.outgoing.push(bytes);
        }
    }

    /// Text put into the shell as if pasted: bracketed when the program
    /// asked for it, so a path with a newline in its name cannot run as a
    /// command in a shell that reads pastes as typing.
    pub fn paste_text(&mut self, text: &str) {
        let bracketed = self.grid.bracketed_paste();
        self.write(paste(text, bracketed));
    }

    /// Whether a key typed into one of several selected terminals is for all
    /// of them (`Model::typing_along`), asked of the focused card and of each
    /// other. Copy and cut are the focused card's own: every card answering
    /// would leave the clipboard with the last one's text. A card in visual
    /// mode reads keys as motions and sends none.
    pub fn shares_key(&self, k: &Keystroke) -> bool {
        !self.grid.visual()
            && !self.displaced
            && !(k.modifiers.platform && matches!(k.key.as_str(), "c" | "x"))
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Whether the cursor is on at `now`: always, unless it blinks.
    fn blink_on(&self, now: f64) -> bool {
        !self.blink || (((now - self.blink_epoch) / BLINK_MS) as u64).is_multiple_of(2)
    }

    /// The pointer is in the right half of its cell: a drag ending there
    /// takes the character.
    fn right_half(&self, local: Point) -> bool {
        ((local.x - self.pad) / self.cell_w).fract() > 0.5
    }

    fn cell_at(&self, local: Point) -> (usize, usize) {
        let col = ((local.x - self.pad) / self.cell_w).floor().max(0.) as usize;
        let row = ((local.y - self.pad) / (self.font_px * self.line_height))
            .floor()
            .max(0.) as usize;
        (
            col.min(self.cols.saturating_sub(1)),
            row.min(self.rows.saturating_sub(1)),
        )
    }

    fn mods(m: &gpui::Modifiers) -> Mods {
        Mods {
            shift: m.shift,
            alt: m.alt,
            ctrl: m.control,
        }
    }

    /// The first and last column of the link under a cell. Link texts hold
    /// one character per cell, so a char count is a column.
    fn link_span(&self, col: usize, row: usize) -> Option<(usize, usize)> {
        let (f, _) = self.link_at(col, row)?;
        let text = self.link_texts.get(row)?;
        let from = text[..f.start].chars().count();
        let to = text[..f.end].chars().count();
        (to > from).then_some((from, to - 1))
    }

    /// Cmd is held with the pointer over a link: what turns the cursor to a hand.
    pub fn link_hovered(&self) -> bool {
        self.hover
            .is_some_and(|(c, r)| self.link_at(c, r).is_some())
    }

    /// The link under a cell, if the row has one there.
    fn link_at(&self, col: usize, row: usize) -> Option<&(Found, Option<PathKind>)> {
        let text = self.link_texts.get(row)?;
        // Byte offset of the cell's character.
        let byte = text.char_indices().nth(col).map(|(i, _)| i)?;
        self.links
            .get(row)?
            .iter()
            .find(|(f, _)| f.start <= byte && byte < f.end)
    }

    /// Re-scans the rows that were rebuilt for links and asks the
    /// filesystem about the paths, so a version number is never underlined.
    /// Only rebuilt rows are looked at: trimming every row of every card
    /// each frame was 10 ms by itself. A row without a slash or a dot
    /// cannot hold a link and is not scanned.
    fn refresh_links(&mut self, frame: &Frame, rebuilt: &[usize]) {
        self.link_texts.resize(frame.rows.len(), String::new());
        self.link_spans.resize(frame.rows.len(), vec![]);
        self.links.resize(frame.rows.len(), vec![]);
        // The directory's repository, looked up again only when it changes.
        if self.repo.as_ref().map(|(c, _)| c.as_str()) != Some(self.cwd.as_str()) {
            self.repo = Some((
                self.cwd.clone(),
                infiniterm_core::git_repo::github_repo(&self.cwd),
            ));
        }
        let repo = self.repo.as_ref().and_then(|(_, r)| r.clone());
        for &r in rebuilt {
            let row = &frame.rows[r];
            let line = row.text.trim_end();
            if line == self.link_texts[r] && row.hyperlinks == self.link_spans[r] {
                continue;
            }
            self.link_texts[r].clear();
            self.link_texts[r].push_str(line);
            self.link_spans[r] = row.hyperlinks.clone();
            self.links[r] = if line.contains(['/', '.', '#']) || !row.hyperlinks.is_empty() {
                Self::scan_links(
                    line,
                    &self.cwd,
                    repo.as_ref(),
                    &row.hyperlinks,
                    self.remote_paths,
                    &self.link_prefixes,
                )
            } else {
                vec![]
            };
        }
    }

    /// Takes `terminal.linkPrefixes`. Rows are rescanned only when their text
    /// changes, so a new list also forgets what was scanned: each row is read
    /// with it the next time it is rebuilt.
    pub fn set_link_prefixes(&mut self, prefixes: &[String]) {
        if self.link_prefixes != prefixes {
            self.link_prefixes = prefixes.to_vec();
            self.link_texts.clear();
        }
    }

    fn scan_links(
        line: &str,
        cwd: &str,
        repo: Option<&Repo>,
        spans: &[(usize, usize, String)],
        remote_paths: bool,
        link_prefixes: &[String],
    ) -> Vec<(Found, Option<PathKind>)> {
        {
            {
                let found = merge_hyperlinks(find_links_in(line, repo), line, spans, link_prefixes);
                // The paths are on another machine: nothing here can say
                // whether they exist, so each is a link and the host decides
                // when it is clicked (#555).
                if remote_paths {
                    return found
                        .into_iter()
                        .map(|f| {
                            let kind = (f.kind == LinkKind::Path).then_some(PathKind::File);
                            (f, kind)
                        })
                        .collect();
                }
                let paths: Vec<&str> = found
                    .iter()
                    .filter(|f| f.kind == LinkKind::Path)
                    .map(|f| f.target.as_str())
                    .collect();
                let kinds = if paths.is_empty() {
                    vec![]
                } else {
                    path_kinds(cwd, &paths)
                };
                let mut ki = kinds.into_iter();
                found
                    .into_iter()
                    .filter_map(|f| match f.kind {
                        LinkKind::Url => Some((f, None)),
                        LinkKind::Path => match ki.next().flatten() {
                            Some(infiniterm_core::links_fs::PathKind::Dir) => {
                                Some((f, Some(PathKind::Directory)))
                            }
                            Some(infiniterm_core::links_fs::PathKind::File) => {
                                Some((f, Some(PathKind::File)))
                            }
                            None => None,
                        },
                    })
                    .collect()
            }
        }
    }

    fn resolve_against(&self, path: &str, home: &str) -> String {
        let home = home.trim_end_matches('/');
        if path.starts_with('/') {
            path.to_string()
        } else if path == "~" {
            home.to_string()
        } else if let Some(rest) = path.strip_prefix("~/") {
            format!("{home}/{rest}")
        } else {
            format!("{}/{path}", self.cwd.trim_end_matches('/'))
        }
    }
}

impl TerminalBody {
    /// The reference's `.scrim`: the card's ground over the text at the
    /// dim amount, so an unfocused card reads as further away.
    /// The right and bottom edges of a grid `grid_w` by `grid_h` drawn from
    /// `origin`, each only when the card has room past it: a hairline in the
    /// text colour, faint, so it reads as where the grid ends and not as a
    /// border.
    fn paint_grid_edge(
        &self,
        bounds: Bounds<Pixels>,
        origin: gpui::Point<Pixels>,
        grid_w: Pixels,
        grid_h: Pixels,
        window: &mut Window,
    ) {
        let color = crate::chrome::with_alpha(rgb(self.palette.foreground), GRID_EDGE_ALPHA);
        let line = px(crate::chrome::HAIRLINE_PX as f32);
        let right = origin.x + grid_w;
        let bottom = origin.y + grid_h;
        let inside = |end: Pixels, limit: Pixels| end + line < limit;
        let room_right = inside(right, bounds.origin.x + bounds.size.width);
        let room_below = inside(bottom, bounds.origin.y + bounds.size.height);
        if room_right {
            window.paint_quad(fill(
                Bounds::new(point(right, origin.y), size(line, grid_h)),
                color,
            ));
        }
        if room_below {
            window.paint_quad(fill(
                Bounds::new(point(origin.x, bottom), size(grid_w, line)),
                color,
            ));
        }
    }

    fn paint_scrim(&self, bounds: Bounds<Pixels>, focused: bool, window: &mut Window, cx: &App) {
        if focused || self.inactive_dim <= 0. {
            return;
        }
        window.paint_quad(crate::chrome::card_wash(
            cx,
            bounds,
            crate::chrome::with_alpha(rgb(self.palette.background), self.inactive_dim as f32),
        ));
    }

    /// "could not start a shell in <cwd>", the error, and that a click
    /// retries: the reference's `.spawn-error` block and its button.
    fn paint_error(
        &self,
        error: &str,
        bounds: Bounds<Pixels>,
        scale: f64,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.paint_quad(fill(bounds, gpui::rgb(0x1a0f0f)));
        let size_px = px((ERROR_FONT_PX * scale) as f32);
        if size_px < crate::chrome::legible_font_px(window.scale_factor()) {
            return;
        }
        let pad = px((ERROR_PAD_PX * scale) as f32);
        let line_h = size_px * ERROR_LINE_HEIGHT_RATIO as f32;
        let f = term_font(&self.font_family);
        let mut y = bounds.origin.y + pad;
        let lines = [
            (format!("could not start a shell in {}", self.cwd), 0xfca5a5),
            (error.to_string(), 0xf87171),
            ("click to retry".to_string(), 0xfca5a5),
        ];
        for (text, color) in lines {
            for part in text.split('\n') {
                let line = crate::text::shape(window, part, size_px, &f, gpui::rgb(color).into());
                let _ = line.paint(point(bounds.origin.x + pad, y), line_h, window, cx);
                y += line_h;
            }
            y += line_h * ERROR_BLOCK_GAP_RATIO as f32;
        }
    }
}

/// The most lines a selection drag scrolls per frame when held far past
/// the edge: quick enough to reach old history, slow enough to stop on
/// the line you want.
const AUTOSCROLL_MAX_LINES: f64 = 4.;

/// How often a displaced card asks whether `ift attach` has let go.
pub const READOPT_POLL_MS: f64 = 1000.;

/// The wait before a viewer card's first try to join its session again, and
/// the longest wait between tries: quick for a dropped ssh, gentle on a host
/// that is down (every try is an ssh login).
const REJOIN_FIRST_MS: f64 = 2000.;
const REJOIN_LONGEST_MS: f64 = 30_000.;

/// The wait after `tries` failed tries: doubling, up to the longest.
pub fn rejoin_wait_ms(tries: u32) -> f64 {
    (REJOIN_FIRST_MS * 2f64.powi(tries.min(10) as i32)).min(REJOIN_LONGEST_MS)
}

/// The cause line of a lost card's banner is this much of the first line's
/// size, in a duller red than its text.
const DETAIL_FONT_RATIO: f32 = 0.8;
const DETAIL_COLOR: u32 = 0xfca5a5;

/// The banner leaves this share of the card's width (at most this many world
/// px) free at the right, where the card's label chip sits.
const CHIP_RESERVE_RATIO: f32 = 0.4;
const CHIP_RESERVE_MAX_PX: f32 = 320.;

/// The first line of a lost card's banner: short and the same every time, so
/// it never wraps.
const LOST_NOTE: &str = "Lost the connection to the host; joining again";

/// A failure's text for the banner's second line: no socket path and no
/// "(os error N)", which say nothing to a reader; "ift: " goes too. What is
/// left is the sentence ("no running infiniterm to join on this host:
/// Connection refused"). If trimming leaves nothing, the original is kept.
pub fn short_cause(why: &str) -> String {
    let mut out = String::new();
    let mut rest = why.trim();
    rest = rest.strip_prefix("ift: ").unwrap_or(rest);
    // Walk the text, dropping any "(...)" that is a path or an os error.
    while let Some(open) = rest.find('(') {
        let (head, tail) = rest.split_at(open);
        let Some(close) = tail.find(')') else { break };
        let inner = &tail[1..close];
        out.push_str(head);
        if !(inner.contains('/') || inner.starts_with("os error")) {
            out.push_str(&tail[..=close]);
        }
        rest = &tail[close + 1..];
    }
    out.push_str(rest);
    let out = out
        .replace(" :", ":")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let out = out.trim_matches(|c: char| c == ':' || c.is_whitespace());
    if out.is_empty() {
        why.trim().to_string()
    } else {
        out.to_string()
    }
}

/// A viewer card that lost its session connection (#442).
#[derive(Debug, Clone, PartialEq)]
pub struct LostLink {
    /// When the next try may start, in ms.
    pub next_at: f64,
    pub tries: u32,
    /// A try is running on its thread.
    pub in_flight: bool,
    /// What the card says: the last failure, or that it is joining again.
    pub note: String,
    /// The technical cause of the last failure, trimmed (`short_cause`), drawn
    /// smaller under the note. None when the note says it all.
    pub detail: Option<String>,
    /// The host answered and trying again will not change it (the session is
    /// gone there, a login refused). No more tries until the canvas
    /// reconnects.
    pub fatal: bool,
}

impl LostLink {
    pub fn new(now: f64) -> LostLink {
        LostLink {
            next_at: now + REJOIN_FIRST_MS,
            tries: 0,
            in_flight: false,
            note: LOST_NOTE.into(),
            detail: None,
            fatal: false,
        }
    }

    /// A card joining its session for the first time: the try is due now.
    pub fn first(now: f64) -> LostLink {
        LostLink {
            next_at: now,
            note: "joining the host's session".into(),
            ..LostLink::new(now)
        }
    }

    /// A viewer card asked for a redraw (`terminal.redraw`, #447): it let go
    /// of its connection on purpose and joins again at once, so the note
    /// says what is happening rather than that something was lost.
    pub fn redraw(now: f64) -> LostLink {
        LostLink {
            next_at: now,
            note: "redrawing from the host".into(),
            ..LostLink::new(now)
        }
    }

    /// A try failed: say why and wait longer for the next one.
    pub fn failed(&mut self, now: f64, why: &str, fatal: bool) {
        self.in_flight = false;
        self.fatal = fatal;
        self.tries += 1;
        self.next_at = now + rejoin_wait_ms(self.tries);
        // A final answer is the host's own sentence and is the note; any
        // other failure keeps the one fixed line and the cause under it.
        if fatal {
            self.note = why.to_string();
            self.detail = None;
        } else {
            self.note = LOST_NOTE.to_string();
            self.detail = Some(short_cause(why)).filter(|d| !d.is_empty());
        }
    }

    /// The canvas is back, so the host is reachable: try now, whatever was
    /// decided before.
    pub fn poke(&mut self, now: f64) {
        self.fatal = false;
        self.tries = 0;
        if !self.in_flight {
            self.next_at = now;
        }
    }

    /// Whether to start a try at `now`.
    pub fn due(&self, now: f64) -> bool {
        !self.in_flight && !self.fatal && now >= self.next_at
    }
}

impl TerminalBody {
    /// A key in visual mode: move, select, copy (staying in the mode) or
    /// leave on Escape.
    fn visual_key(&mut self, k: &Keystroke, cx: &mut App) {
        use infiniterm_term::visual_keys::{visual_key, VisualKey};
        let m = &k.modifiers;
        let key = Key {
            name: &k.key,
            text: k.key_char.as_deref(),
            ctrl: m.control,
            alt: m.alt,
            shift: m.shift,
            cmd: m.platform,
        };
        match visual_key(&key) {
            VisualKey::Move(to, extend) => self.grid.visual_move(to, extend),
            VisualKey::Select(kind) => self.grid.visual_select(kind),
            VisualKey::Copy => {
                if let Some(text) = self.grid.selection_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
            VisualKey::Leave => self.grid.visual_leave(),
            VisualKey::Swallow => return,
        }
        self.dirty = true;
    }

    /// The tag in the card's bottom-right corner while visual mode is on,
    /// in the cursor's colour, so a card that ignores typing says why.
    fn paint_visual_tag(
        &self,
        bounds: Bounds<Pixels>,
        scale: f64,
        window: &mut Window,
        cx: &mut App,
    ) {
        let size_px = px((ERROR_FONT_PX * scale) as f32);
        if size_px < crate::chrome::legible_font_px(window.scale_factor()) {
            return;
        }
        let pad = px((ERROR_PAD_PX * scale) as f32);
        let line_h = size_px * ERROR_LINE_HEIGHT_RATIO as f32;
        let f = term_font(&self.font_family);
        let line = crate::text::shape(window, "VISUAL", size_px, &f, rgb(self.palette.background));
        let w = line.width + pad * 2.;
        let h = line_h + pad;
        let origin = point(
            bounds.origin.x + bounds.size.width - w - pad,
            bounds.origin.y + bounds.size.height - h - pad,
        );
        window.paint_quad(fill(
            Bounds::new(origin, size(w, h)),
            rgb(self.palette.cursor),
        ));
        let _ = line.paint(
            point(origin.x + pad, origin.y + pad / 2.),
            line_h,
            window,
            cx,
        );
    }

    /// One line across the top, over the frozen screen: what happened and
    /// that nothing needs doing.
    fn paint_displaced(
        &self,
        bounds: Bounds<Pixels>,
        scale: f64,
        window: &mut Window,
        cx: &mut App,
    ) {
        let said = match &self.lost {
            Some(l) => l.note.as_str(),
            None => "attached from outside (ift attach); the card takes the shell back when that terminal detaches",
        };
        let detail = self.lost.as_ref().and_then(|l| l.detail.as_deref());
        let mut size_px = px((ERROR_FONT_PX * scale) as f32);
        // A lost connection is news: readable on screen at any zoom, as
        // large as the card's width allows (a banner at the card's zoomed
        // 12 px was a faint sliver on a canvas of 38 cards, #442).
        let (back, fore) = if self.lost.is_some() {
            let fits = bounds.size.width / (said.chars().count() as f32 * 0.62);
            size_px = size_px.max(fits.min(px(14.)));
            (0x7f1d1d, 0xfee2e2)
        } else {
            (0x1a0f0f, 0xfca5a5)
        };
        if size_px < crate::chrome::legible_font_px(window.scale_factor()) {
            return;
        }
        let pad = (size_px * 0.5).max(px((ERROR_PAD_PX * scale) as f32));
        let line_h = size_px * ERROR_LINE_HEIGHT_RATIO as f32;
        // The cause is smaller and under the note.
        let detail_px = size_px * DETAIL_FONT_RATIO;
        let detail_h = detail_px * ERROR_LINE_HEIGHT_RATIO as f32;
        let height = line_h + pad * 2. + if detail.is_some() { detail_h } else { px(0.) };
        window.paint_quad(fill(
            Bounds::new(bounds.origin, size(bounds.size.width, height)),
            gpui::rgb(back),
        ));
        // Clear of the card's label chip at the top right, and one line each:
        // a cut with an ellipsis, never a wrap onto a second row.
        let chip =
            (bounds.size.width * CHIP_RESERVE_RATIO).min(px(CHIP_RESERVE_MAX_PX * scale as f32));
        let room = f32::from((bounds.size.width - pad * 2. - chip).max(px(0.)));
        let f = term_font(&self.font_family);
        let paint_line = |text: &str,
                          px_size: Pixels,
                          h: Pixels,
                          y: Pixels,
                          color: u32,
                          window: &mut Window,
                          cx: &mut App| {
            let text = crate::text::elide(text, room, |t| {
                f32::from(crate::text::shape(window, t, px_size, &f, gpui::rgb(color).into()).width)
            });
            let line = crate::text::shape(window, &text, px_size, &f, gpui::rgb(color).into());
            let _ = line.paint(point(bounds.origin.x + pad, y), h, window, cx);
        };
        paint_line(
            said,
            size_px,
            line_h,
            bounds.origin.y + pad,
            fore,
            window,
            cx,
        );
        if let Some(detail) = detail {
            paint_line(
                detail,
                detail_px,
                detail_h,
                bounds.origin.y + pad + line_h,
                DETAIL_COLOR,
                window,
                cx,
            );
        }
    }
}

/// What Ctrl+V does in a joined card: the image goes to the host only when
/// this Mac's clipboard has an image and NO text. Text means the key is meant
/// as a key (a program that pastes text itself), and nothing on the clipboard
/// means there is nothing to send.
pub fn ctrl_v_sends_image(clipboard_has_text: bool, clipboard_has_image: bool) -> bool {
    clipboard_has_image && !clipboard_has_text
}

/// The first image on the clipboard: the extension its format has and its
/// bytes (#556).
fn clipboard_image(item: &ClipboardItem) -> Option<(String, Vec<u8>)> {
    item.entries().iter().find_map(|e| match e {
        gpui::ClipboardEntry::Image(image) => Some((
            image_extension(image.format).to_string(),
            image.bytes.clone(),
        )),
        _ => None,
    })
}

fn image_extension(format: gpui::ImageFormat) -> &'static str {
    match format {
        gpui::ImageFormat::Png => "png",
        gpui::ImageFormat::Jpeg => "jpg",
        gpui::ImageFormat::Webp => "webp",
        gpui::ImageFormat::Gif => "gif",
        gpui::ImageFormat::Svg => "svg",
        gpui::ImageFormat::Bmp => "bmp",
        gpui::ImageFormat::Tiff => "tiff",
    }
}

fn rgb(c: [u8; 3]) -> Hsla {
    gpui::rgb(((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32).into()
}

impl CardBody for TerminalBody {
    fn paint(
        &mut self,
        bounds: Bounds<Pixels>,
        scale: f64,
        focused: bool,
        now: f64,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.scale = scale;
        self.painted_bounds = Some(bounds);
        self.dirty = false;
        self.painted_focused = focused;
        // A program in focus mode 1004 (Claude Code's fullscreen) is told when
        // the card gains or loses the keyboard, or the window is left (#389).
        let live = focused && window.is_window_active();
        if let Some(was) = self.focus_reported {
            if was != live && self.grid.focus_events() {
                self.write(focus_report(live));
            }
        }
        self.focus_reported = Some(live);
        self.painted_phase = self.blink_on(now);
        // INFINITERM_KEYLOG: the selection this frame draws (`[sel] move`).
        if self.selecting && std::env::var_os("INFINITERM_KEYLOG").is_some() {
            let (c, r) = self.cell_at(self.drag_local);
            eprintln!("[sel] paint {:.1} {c},{r}", wall_ms());
        }
        if let Some(error) = self.error.clone() {
            self.paint_error(&error, bounds, scale, window, cx);
            return;
        }
        // (A displaced card's banner is painted last, below: drawn here it
        // went under the body's own background and never showed.)
        // A selection drag held past the edge: one step of scroll a frame,
        // and the selection's end follows to the edge row, so what scrolls
        // into view is selected as it arrives.
        if self.selecting && self.autoscroll != 0. {
            // Positive `scroll` is up into history; the drag above the top
            // edge is negative.
            self.grid.scroll(-(self.autoscroll as i32));
            let (col, _) = self.cell_at(self.drag_local);
            let row = if self.autoscroll < 0. {
                0
            } else {
                self.rows.saturating_sub(1)
            };
            self.grid
                .update_selection(col, row, self.right_half(self.drag_local));
            self.dirty = true;
        }
        let t = std::time::Instant::now();
        let mut frame = std::mem::take(&mut self.frame);
        let rebuilt = self.grid.update_frame(&self.palette, &mut frame);
        timing_add(0, t);
        let t = std::time::Instant::now();
        self.refresh_links(&frame, &rebuilt);
        timing_add(1, t);
        window.paint_quad(crate::chrome::card_body_quad(
            cx,
            bounds,
            rgb(self.palette.background),
        ));
        let font_size = crate::glyph_size::cell_placed(self.font_px, scale, window);
        let line_h = px((self.font_px * self.line_height * scale) as f32);
        let cell_w = px((self.cell_w * scale) as f32);
        let pad = px((self.pad * scale) as f32);
        let origin = point(bounds.origin.x + pad, bounds.origin.y + pad);
        // A grid at another size than the card (a phone holds the pty's
        // size, #805, or a viewer draws the host's grid): a thin line where
        // it ends, on the plain background, and no banner (Ekin).
        if let Some((cols, rows)) = self.fixed_cells {
            self.paint_grid_edge(
                bounds,
                origin,
                cell_w * cols as f32,
                line_h * rows as f32,
                window,
            );
        }
        let mut base = term_font(&self.font_family);
        base.weight = self.weight;
        let bold_weight = self.bold_weight;
        // Too small to read, or too many cells on screen this frame
        // (`crowded`, the glyph budget): skip the glyphs, keep the ground.
        // The corner label names the card instead.
        // The exact size, not the snapped one: snapping must not move the
        // line where text turns into bars.
        let legible = px((self.font_px * scale) as f32)
            >= crate::chrome::legible_font_px(window.scale_factor())
            && !self.crowded;
        self.bars = !legible;
        // Where a solid block sits: the letter under it is drawn in the
        // palette's cursor text colour (#343).
        let mut block_cursor: Option<(usize, usize)> = None;
        // The cursor under the text: solid when focused and on, hollow when
        // the card is not focused, nothing while scrolled into history.
        // The visual cursor is drawn anywhere in the history, and solid.
        if frame.visual
            || frame.cursor_kind != CursorKind::Hidden
                && frame.display_offset == 0
                && (!focused || self.painted_phase)
        {
            let (col, row) = frame.cursor;
            let x = origin.x + cell_w * col as f32;
            let y = origin.y + line_h * row as f32;
            let rect = match frame.cursor_kind {
                CursorKind::Beam => Bounds::new(
                    point(x, y),
                    size(
                        px(TERM_CURSOR_STROKE_PX * scale as f32)
                            .max(px(crate::chrome::HAIRLINE_PX as f32)),
                        line_h,
                    ),
                ),
                CursorKind::Underline => Bounds::new(
                    point(x, y + line_h - px(TERM_CURSOR_STROKE_PX)),
                    size(cell_w, px(TERM_CURSOR_STROKE_PX)),
                ),
                _ => Bounds::new(point(x, y), size(cell_w, line_h)),
            };
            let color = rgb(self.palette.cursor);
            if focused && !matches!(frame.cursor_kind, CursorKind::Beam | CursorKind::Underline) {
                block_cursor = Some((col, row));
            }
            if focused || frame.cursor_kind != CursorKind::Block {
                window.paint_quad(fill(rect, color));
            } else {
                window.paint_quad(
                    outline(rect, color, gpui::BorderStyle::Solid)
                        .border_widths(px((scale as f32).max(crate::chrome::HAIRLINE_PX as f32))),
                );
            }
        }
        if !legible {
            // Too small for glyphs, not for texture: each run of text is a
            // faint bar the width of its characters, so a full card reads
            // as full from across the canvas and an empty one as empty.
            let ink = crate::chrome::with_alpha(
                rgb(self.palette.foreground),
                crate::chrome::TEXTURE_BAR_ALPHA,
            );
            let bar_h = (line_h * crate::chrome::TEXTURE_BAR_HEIGHT_RATIO)
                .max(px(crate::chrome::HAIRLINE_PX as f32));
            let shown = window.content_mask().bounds;
            for (r, row) in frame.rows.iter().enumerate() {
                if row_paints_nothing(row) || !row_on_screen(origin.y, line_h, r, shown) {
                    continue;
                }
                let y = origin.y + line_h * r as f32 + (line_h - bar_h) / 2.;
                let mut col = 0usize;
                for run in &row.runs {
                    let mut start: Option<usize> = None;
                    for (i, ch) in run.text.chars().enumerate() {
                        let blank = ch == ' ' || ch == SPACER;
                        match (blank, start) {
                            (false, None) => start = Some(col + i),
                            (true, Some(s)) => {
                                window.paint_quad(fill(
                                    Bounds::new(
                                        point(origin.x + cell_w * s as f32, y),
                                        size(cell_w * (col + i - s) as f32, bar_h),
                                    ),
                                    run.bg.map(rgb).unwrap_or(ink),
                                ));
                                start = None;
                            }
                            _ => {}
                        }
                    }
                    let n = run.text.chars().count();
                    if let Some(s) = start {
                        window.paint_quad(fill(
                            Bounds::new(
                                point(origin.x + cell_w * s as f32, y),
                                size(cell_w * (col + n - s) as f32, bar_h),
                            ),
                            run.bg.map(rgb).unwrap_or(ink),
                        ));
                    }
                    col += n;
                }
            }
            self.frame = frame;
            if self.displaced {
                self.paint_displaced(bounds, scale, window, cx);
            }
            self.paint_scrim(bounds, focused, window, cx);
            return;
        }
        let hover = self.hover;
        let shown = window.content_mask().bounds;
        // One layer for every row: gpui orders each primitive against all the
        // ones before it through a bounds tree, which was 90% of the time of
        // a glyph (profiled 2026-10-09, 13 busy cards); inside a layer they
        // share one order and skip the tree. Within an order gpui draws
        // quads, then underlines, then glyphs, which is the order the rows
        // are painted in anyway.
        window.paint_layer(bounds, |window| {
            for (r, row) in frame.rows.iter().enumerate() {
                if row_paints_nothing(row) || !row_on_screen(origin.y, line_h, r, shown) {
                    continue;
                }
                let y = origin.y + line_h * r as f32;
                let under_cursor;
                let row = match block_cursor {
                    Some((col, cursor_row)) if cursor_row == r => {
                        under_cursor = with_cursor_cell(
                            row,
                            col,
                            self.palette.cursor,
                            self.palette.cursor_text,
                        );
                        &under_cursor
                    }
                    _ => row,
                };
                // Backgrounds first, per run, so a full-width highlight is a quad
                // and not a shaped-line property.
                let mut x = origin.x;
                for run in &row.runs {
                    let w = cell_w * run.text.chars().count() as f32;
                    if let Some(bg) = run.bg {
                        window.paint_quad(fill(Bounds::new(point(x, y), size(w, line_h)), rgb(bg)));
                    }
                    x += w;
                }
                // The underline is the Cmd+hover affordance and nothing else.
                // Underlining every confirmed link marked up most of the output
                // of anything that prints paths, which is most things.
                if let Some(links) = self.links.get(r) {
                    for (f, _) in links {
                        let start = row.text[..f.start.min(row.text.len())].chars().count();
                        let len = row.text[f.start.min(row.text.len())..f.end.min(row.text.len())]
                            .chars()
                            .count();
                        let hovered = under_hover(hover, r, start, len);
                        let Some(look) = link_look(f.marked, hovered) else {
                            continue;
                        };
                        let ux = origin.x + cell_w * start as f32;
                        let ink: gpui::Hsla = rgb(self.palette.selection);
                        if look.tint > 0. {
                            window.paint_quad(fill(
                                Bounds::new(point(ux, y), size(cell_w * len as f32, line_h)),
                                crate::chrome::with_alpha(ink, look.tint),
                            ));
                        }
                        let thick = px(crate::chrome::HAIRLINE_PX as f32 * look.thickness);
                        window.paint_quad(fill(
                            Bounds::new(
                                point(ux, y + line_h - px(LINK_UNDERLINE_OFFSET_PX) - thick / 2.),
                                size(cell_w * len as f32, thick),
                            ),
                            crate::chrome::with_alpha(ink, look.alpha),
                        ));
                    }
                }
                // Shape per chunk, cached against the row's content and size.
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                use std::hash::{Hash, Hasher};
                row.text.hash(&mut hasher);
                // A U+FE0F arriving on a cell whose character did not change
                // must still reshape the row.
                row.zerowidth.hash(&mut hasher);
                f32::from(font_size).to_bits().hash(&mut hasher);
                for run in &row.runs {
                    (
                        run.fg,
                        run.bg,
                        run.bold,
                        run.italic,
                        run.underline,
                        run.strikeout,
                        run.dim,
                        run.text.len(),
                    )
                        .hash(&mut hasher);
                }
                let key = hasher.finish();
                if self.shaped.len() <= r {
                    self.shaped.resize_with(r + 1, || (0, ShapedRow::default()));
                }
                if self.shaped[r].0 != key {
                    let t = std::time::Instant::now();
                    let shaped = shape_row(row, &base, bold_weight, font_size, window);
                    self.shaped[r] = (key, shaped);
                    timing_add(2, t);
                }
                let t = std::time::Instant::now();
                paint_row(
                    &self.shaped[r].1,
                    point(origin.x, y),
                    cell_w,
                    line_h,
                    window,
                );
                timing_add(3, t);
            }
        });
        let visual = frame.visual;
        self.frame = frame;
        if visual {
            self.paint_visual_tag(bounds, scale, window, cx);
        }
        if self.displaced {
            self.paint_displaced(bounds, scale, window, cx);
        }
        self.paint_scrim(bounds, focused, window, cx);
    }

    fn resized(&mut self, _world: Size) {
        // `terminals.rs` refits each frame and resizes the PTY with it; a
        // refit here would leave the PTY at the old size.
    }

    fn key(&mut self, k: &Keystroke, now: f64, cx: &mut App) -> BodyAction {
        // Nothing is listening at the other end of a displaced pane.
        if self.displaced {
            return BodyAction::None;
        }
        let m = &k.modifiers;
        // Visual mode takes every key and sends none (visual_keys.rs).
        if self.grid.visual() {
            self.visual_key(k, cx);
            return BodyAction::None;
        }
        // The app owns Cmd; the Cmd keys a terminal answers are copy, paste
        // and the line-movement arrows the encoder knows.
        if m.platform && k.key == "c" {
            // A mouse selection first, else what the command line selected.
            if let Some(text) = self
                .grid
                .selection_text()
                .or_else(|| self.line_selection.clone())
            {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            return BodyAction::None;
        }
        // Cut: copy the command line's selection and delete it (Backspace
        // deletes a selection in our zsh integration).
        if m.platform && k.key == "x" {
            if let Some(text) = self.line_selection.take() {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.write(vec![0x7f]);
            }
            return BodyAction::None;
        }
        if m.platform && k.key == "v" {
            let clip = cx.read_from_clipboard();
            if let Some(text) = clip.as_ref().and_then(|c| c.text()) {
                let bracketed = self.grid.bracketed_paste();
                self.write(paste(&text, bracketed));
            } else if self.remote_paths {
                // An image and no text, in a joined terminal: the program is
                // on the host and cannot see this Mac's clipboard, so the
                // image goes there and its path is typed (#556).
                if let Some((ext, bytes)) = clip.as_ref().and_then(clipboard_image) {
                    return BodyAction::PasteImage { ext, bytes };
                }
            }
            return BodyAction::None;
        }
        // Ctrl+V is the paste chord of an agent in the card (Claude Code reads
        // an image from the clipboard of the machine it runs on). In a joined
        // card that is the HOST's clipboard, which holds nothing of what was
        // copied on this Mac: with an image and no text here, the image goes
        // to the host and its path is typed instead of the key (#556); with
        // text, or no image, the key goes on as ever.
        if self.remote_paths && m.control && !m.platform && !m.alt && k.key == "v" {
            let clip = cx.read_from_clipboard();
            let text = clip.as_ref().and_then(|c| c.text()).is_some();
            let image = clip.as_ref().and_then(clipboard_image);
            if ctrl_v_sends_image(text, image.is_some()) {
                if let Some((ext, bytes)) = image {
                    return BodyAction::PasteImage { ext, bytes };
                }
            }
        }
        let key = Key {
            name: &k.key,
            text: k.key_char.as_deref(),
            ctrl: m.control,
            alt: m.alt,
            shift: m.shift,
            cmd: m.platform,
        };
        let Some(bytes) = encode_with(&key, self.grid.app_cursor(), self.grid.kitty_keys()) else {
            // Nothing to send: a dead key on its own, a bare modifier. Said
            // so, and macOS's input context gets the key, which is how a
            // composition starts.
            return BodyAction::Ignored;
        };
        self.grid.scroll_to_bottom();
        // Typing is where the selection stops mattering and where a
        // blinking cursor must be visible.
        self.grid.clear_selection();
        self.blink_epoch = now;
        self.dirty = true;
        self.write(bytes);
        BodyAction::None
    }

    /// The emoji panel, a finished composition, an input method's commit:
    /// text with no key behind it, sent as if typed.
    fn insert_text(&mut self, text: &str) {
        if text.is_empty() || self.grid.visual() {
            return;
        }
        self.grid.scroll_to_bottom();
        self.grid.clear_selection();
        self.dirty = true;
        self.write(text.as_bytes().to_vec());
    }

    /// The cursor cell on screen, from the last paint, so the input
    /// method's candidate window sits under what is being typed.
    fn text_cells(&self) -> usize {
        self.cols() as usize * self.rows() as usize
    }

    fn set_crowded(&mut self, crowded: bool) {
        if self.crowded != crowded {
            self.crowded = crowded;
            self.mark_dirty();
        }
    }

    fn draws_bars(&self) -> bool {
        self.bars || self.crowded
    }

    fn caret_bounds(&self) -> Option<Bounds<Pixels>> {
        let painted = self.painted_bounds?;
        let scale = self.scale;
        let (col, row) = self.frame.cursor;
        let line_h = px((self.font_px * self.line_height * scale) as f32);
        let cell_w = px((self.cell_w * scale) as f32);
        let pad = px((self.pad * scale) as f32);
        Some(Bounds::new(
            point(
                painted.origin.x + pad + cell_w * col as f32,
                painted.origin.y + pad + line_h * row as f32,
            ),
            size(cell_w, line_h),
        ))
    }

    fn mouse_down(
        &mut self,
        local: Point,
        button: gpui::MouseButton,
        modifiers: &gpui::Modifiers,
        clicks: usize,
    ) -> BodyAction {
        if self.error.is_some() {
            return BodyAction::Retry;
        }
        self.clicked = true;
        let (col, row) = self.cell_at(local);
        let b = match button {
            gpui::MouseButton::Left => MouseButton::Left,
            gpui::MouseButton::Middle => MouseButton::Middle,
            gpui::MouseButton::Right => MouseButton::Right,
            _ => return BodyAction::None,
        };
        // Cmd+click opens a link; Shift sends it out. The reflex from every
        // editor, where Shift on an open means "elsewhere".
        if modifiers.platform && b == MouseButton::Left {
            if let Some((f, kind)) = self.link_at(col, row).cloned() {
                let home = infiniterm_core::paths::home_dir()
                    .to_string_lossy()
                    .into_owned();
                // A path in a joined terminal is the host's: the host opens
                // it (#555). The system's handler here would look on this
                // Mac's disk, so Shift does nothing for a path, and nor does
                // Alt (its folder is on the host, out of Finder's reach).
                if self.remote_paths && f.kind == LinkKind::Path {
                    return if modifiers.shift || modifiers.alt {
                        BodyAction::None
                    } else {
                        BodyAction::OpenOnHost {
                            path: f.target,
                            line: f.line,
                        }
                    };
                }
                // A URL: a card or the system browser, decided where
                // `terminal.reverseLinkClick` is (#662).
                if f.kind == LinkKind::Url {
                    return BodyAction::OpenLink {
                        url: f.target,
                        cwd: self.cwd.clone(),
                        shift: modifiers.shift,
                    };
                }
                // Cmd+Alt: the path shown in its folder, not opened. A URL
                // above ignores Alt.
                if modifiers.alt {
                    return BodyAction::Reveal(self.resolve_against(&f.target, &home));
                }
                if modifiers.shift {
                    return BodyAction::OpenExternal {
                        url: None,
                        path: Some((self.cwd.clone(), f.target)),
                    };
                }
                return match (f.kind, kind) {
                    (LinkKind::Path, Some(kind)) => BodyAction::Open(open_plan(
                        &self.resolve_against(&f.target, &home),
                        kind,
                        f.line.map(|l| l as f64),
                    )),
                    _ => BodyAction::None,
                };
            }
            return BodyAction::None;
        }
        if self.grid.wants_mouse() && !modifiers.shift {
            let sgr = self.grid.sgr_mouse();
            self.write(mouse::press(b, col, row, Self::mods(modifiers), sgr));
            self.dragging = Some(b);
            return BodyAction::None;
        }
        // A plain press: the start of a text selection. Shift over a mouse
        // program gets here too, the override every terminal gives it.
        // Shift+click with a selection already there EXTENDS it to the
        // click, the way every Mac text view does, and the drag that may
        // follow keeps extending.
        if b == MouseButton::Left {
            if modifiers.shift && self.grid.has_selection() {
                self.grid.update_selection(col, row, self.right_half(local));
            } else {
                let kind = match clicks {
                    1 => SelectKind::Cells,
                    2 => SelectKind::Words,
                    _ => SelectKind::Lines,
                };
                // A double-click on a link takes the whole address: the
                // word rule stops at the colon of `https://`.
                match self.link_span(col, row).filter(|_| clicks == 2) {
                    Some((from, to)) => {
                        self.grid.start_selection(from, row, SelectKind::Cells);
                        self.grid.update_selection(to, row, true);
                    }
                    None => self.grid.start_selection(col, row, kind),
                }
            }
            self.selecting = true;
            self.drag_local = local;
            self.dirty = true;
        }
        BodyAction::None
    }

    fn mouse_up(&mut self, local: Point, button: gpui::MouseButton, modifiers: &gpui::Modifiers) {
        if self.selecting {
            self.selecting = false;
            self.autoscroll = 0.;
            // A click that did not move selects nothing, and a lone click
            // must leave no one-cell selection behind for Cmd+C to copy.
            if !self.grid.has_selection() {
                self.grid.clear_selection();
                self.dirty = true;
            } else if self.copy_on_select {
                self.clipboard_out = self.grid.selection_text();
            }
            return;
        }
        let Some(b) = self.dragging.take() else {
            return;
        };
        let _ = button;
        let (col, row) = self.cell_at(local);
        let sgr = self.grid.sgr_mouse();
        self.write(mouse::release(b, col, row, Self::mods(modifiers), sgr));
    }

    fn mouse_move(&mut self, local: Point, modifiers: &gpui::Modifiers) {
        let (col, row) = self.cell_at(local);
        // Nothing else changes when the pointer moves, so the underline
        // appearing or going away is the only reason for the next frame.
        let was = self.hover;
        self.hover = modifiers.platform.then_some((col, row));
        if self.hover != was {
            self.dirty = true;
        }
        if self.selecting {
            // INFINITERM_KEYLOG: when each drag move arrives, for measuring how
            // far the drawn selection trails the pointer (`[sel] paint`).
            if std::env::var_os("INFINITERM_KEYLOG").is_some() {
                eprintln!("[sel] move {:.1} {col},{row}", wall_ms());
            }
            self.grid.update_selection(col, row, self.right_half(local));
            self.drag_local = local;
            // Past the top or bottom edge the grid scrolls under the drag,
            // faster the further out, so history can be selected without
            // letting go. Applied per frame in `paint`.
            let line_h = self.font_px * self.line_height;
            let height = self.rows as f64 * line_h;
            self.autoscroll = if local.y < self.pad {
                -(((self.pad - local.y) / line_h)
                    .ceil()
                    .min(AUTOSCROLL_MAX_LINES))
            } else if local.y > self.pad + height {
                ((local.y - self.pad - height) / line_h)
                    .ceil()
                    .min(AUTOSCROLL_MAX_LINES)
            } else {
                0.
            };
            self.dirty = true;
            return;
        }
        if let Some(b) = self.dragging {
            if self.grid.mouse_drag() {
                let sgr = self.grid.sgr_mouse();
                self.write(mouse::motion(b, col, row, Self::mods(modifiers), sgr));
            }
        } else if self.grid.mouse_hover() && !modifiers.platform {
            // Cmd is this app's link hover, not the program's.
            if self.hover_reported != Some((col, row)) {
                self.hover_reported = Some((col, row));
                let sgr = self.grid.sgr_mouse();
                self.write(mouse::hover(col, row, Self::mods(modifiers), sgr));
            }
        }
    }

    /// A bare scroll: the program's, when it asked for the mouse; arrow keys
    /// on the alternate screen (`less`); the scrollback otherwise. `dy` is in
    /// card pixels, positive up.
    fn wheel(&mut self, local: Point, _dx: f64, dy: f64, modifiers: &gpui::Modifiers) {
        let lines = self
            .wheel_carry
            .lines(dy * self.scroll_multiplier, self.font_px * self.line_height)
            as i32;
        if std::env::var_os("INFINITERM_KEYLOG").is_some() {
            eprintln!(
                "[wheel]   terminal: {lines} lines, mouse-mode {} alt-scroll {} offset {}",
                self.grid.wants_mouse(),
                self.grid.alternate_scroll(),
                self.frame.display_offset
            );
        }
        if lines == 0 {
            return;
        }
        if self.grid.wants_mouse() {
            let (col, row) = self.cell_at(local);
            let sgr = self.grid.sgr_mouse();
            let b = if lines > 0 {
                MouseButton::WheelUp
            } else {
                MouseButton::WheelDown
            };
            for _ in 0..lines.unsigned_abs().min(WHEEL_MAX_LINES_PER_EVENT) {
                self.write(mouse::press(b, col, row, Self::mods(modifiers), sgr));
            }
        } else if self.grid.alternate_scroll() {
            let key = if lines > 0 { "up" } else { "down" };
            let bytes = encode(
                &Key {
                    name: key,
                    ..Default::default()
                },
                self.grid.app_cursor(),
            )
            .unwrap_or_default();
            for _ in 0..lines.unsigned_abs().min(WHEEL_MAX_LINES_PER_EVENT) {
                self.write(bytes.clone());
            }
        } else {
            self.grid.scroll(lines);
            self.dirty = true;
        }
    }

    fn wants_frame(&self, now: f64) -> bool {
        self.dirty
            || (self.selecting && self.autoscroll != 0.)
            || (self.displaced && now >= self.readopt_due)
            || (self.painted_focused
                && self.blink
                && self.error.is_none()
                && self.blink_on(now) != self.painted_phase)
    }

    fn captures_drag(&self) -> bool {
        self.selecting || self.dragging.is_some()
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// The row as one shaped line, with the cell of every character. See
/// `ShapedRow` for why the shaper's positions are not the ones painted.
/// Whether row `r` of a grid drawn from `top` falls inside `shown` (the
/// part of the card the window shows, its content mask). Rows outside are
/// skipped: the mask clipped them anyway, but their glyphs were still paid
/// for, so a card mostly out of the window cost as much as one in it.
fn row_on_screen(top: Pixels, line_h: Pixels, r: usize, shown: Bounds<Pixels>) -> bool {
    let y = top + line_h * r as f32;
    y + line_h > shown.top() && y < shown.bottom()
}

fn shape_row(
    row: &infiniterm_term::grid::Row,
    base: &gpui::Font,
    bold_weight: FontWeight,
    font_size: Pixels,
    window: &Window,
) -> ShapedRow {
    let mut text = String::with_capacity(row.text.len());
    let mut runs: Vec<TextRun> = vec![];
    let mut slot_of_byte: Vec<u32> = Vec::with_capacity(row.text.len());
    let mut slots: Vec<CharSlot> = Vec::with_capacity(row.text.len());
    let mut decorations: Vec<(usize, usize, Hsla, Decoration)> = vec![];
    let mut col = 0usize;
    // The row's zero-width characters, in column order, taken as the
    // columns are walked.
    let mut zerowidth = row.zerowidth.iter().peekable();
    // Where `SEPARATE_ICONS` is on, the cells holding icons: (column,
    // character, colour). Their text is a space in the shaped line and the
    // glyph is painted from `icon_glyph` instead.
    let mut icons: Vec<(usize, char, Hsla)> = vec![];
    for run in &row.runs {
        let color = if run.dim {
            crate::chrome::with_alpha(rgb(run.fg), TERM_DIM_ALPHA)
        } else {
            rgb(run.fg)
        };
        let mut f = base.clone();
        if run.bold {
            f.weight = bold_weight;
        }
        if run.italic {
            f.style = FontStyle::Italic;
        }
        let run_start_col = col;
        let mut run_len = 0usize;
        for ch in run.text.chars() {
            // A wide character's second cell: a column, not a character.
            if ch == infiniterm_term::grid::SPACER {
                col += 1;
                continue;
            }
            // An icon is shaped apart from the line (see `SEPARATE_ICONS`):
            // a space holds its place in the text, so every byte offset and
            // slot below stays one per cell.
            let icon = SEPARATE_ICONS && infiniterm_core::icon_chars::is_icon(ch);
            let mut len = if icon { 1 } else { ch.len_utf8() };
            if icon {
                text.push(' ');
                icons.push((col, ch, color));
            } else {
                text.push(ch);
            }
            // The cell's zero-width characters join its character in the
            // shaped text and belong to its slot: with U+FE0F the shaper
            // picks the colour emoji, and a joiner fuses this character
            // with the next one it meets. The wide cell's spacer never
            // enters the shaped text, so 🏃 + joiner + ♀ arrive together.
            while let Some((_, zw)) = zerowidth.next_if(|(c, _)| *c == col) {
                text.push_str(zw);
                len += zw.len();
            }
            slot_of_byte.extend(std::iter::repeat_n(slots.len() as u32, len));
            slots.push(CharSlot {
                col,
                color,
                // An icon's cell paints through `icons`, not the line.
                blank: ch.is_whitespace() || icon,
            });
            run_len += len;
            col += 1;
        }
        if run_len == 0 {
            continue;
        }
        // A run's text shares one font and colour; gpui splits fallback
        // fonts inside it on its own.
        runs.push(TextRun {
            len: run_len,
            font: f,
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        });
        let cells = col - run_start_col;
        if run.underline {
            decorations.push((run_start_col, cells, color, Decoration::Underline));
        }
        if run.strikeout {
            decorations.push((run_start_col, cells, color, Decoration::Strikethrough));
        }
    }
    // A row of nothing but blanks has no line to shape; one with icons does,
    // because their baseline is the line's.
    if slots.iter().all(|s| s.blank) && icons.is_empty() {
        return ShapedRow {
            line: None,
            slot_of_byte,
            slots,
            decorations,
            icons,
        };
    }
    crate::text::separate_font_runs(&mut runs);
    let line = window
        .text_system()
        .shape_line(SharedString::from(text), font_size, &runs, None);
    ShapedRow {
        line: Some(line),
        slot_of_byte,
        slots,
        decorations,
        icons,
    }
}

/// An icon's font and glyph, or `None` when the icon font has none.
type IconGlyph = Option<(gpui::FontId, gpui::GlyphId)>;

thread_local! {
    /// The glyph for each icon character at a font size (the size's bits).
    /// An icon is the same glyph in any colour, so one entry serves every
    /// cell that shows it.
    static ICON_GLYPHS: std::cell::RefCell<std::collections::HashMap<(char, u32), IconGlyph>> =
        Default::default();
}

/// The icon font's glyph for `ch`, found by shaping that one character in a
/// line of its own: a line whose first run is the icon font starts in the
/// right font collection, which a line shared with the terminal's text does
/// not (see `SEPARATE_ICONS`). Cached, so it costs one shaping per distinct
/// icon, not one per cell per frame.
fn icon_glyph(window: &Window, ch: char, font_size: Pixels) -> IconGlyph {
    let key = (ch, f32::from(font_size).to_bits());
    if let Some(found) = ICON_GLYPHS.with(|c| c.borrow().get(&key).copied()) {
        return found;
    }
    let text = ch.to_string();
    let run = TextRun {
        len: text.len(),
        font: font(ICON_FAMILY.to_string()),
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(SharedString::from(text), font_size, &[run], None);
    let found = line
        .runs
        .first()
        .and_then(|r| r.glyphs.first().map(|g| (r.font_id, g.id)));
    ICON_GLYPHS.with(|c| c.borrow_mut().insert(key, found));
    found
}

/// The row's glyphs, each at its cell. gpui's own `ShapedLine::paint`
/// does the same walk with the shaper's x; this one swaps in the cell's.
fn paint_row(
    shaped: &ShapedRow,
    origin: gpui::Point<Pixels>,
    cell_w: Pixels,
    line_h: Pixels,
    window: &mut Window,
) {
    let hairline = px(crate::chrome::HAIRLINE_PX as f32);
    let Some(line) = &shaped.line else {
        return;
    };
    // gpui's baseline rule, so glyphs sit where `ShapedLine::paint` put
    // them before this and the cursor block still covers them.
    let padding_top = (line_h - line.ascent - line.descent) / 2.;
    let baseline = origin.y + padding_top + line.ascent;
    // The shaper's x of the first glyph of each character: a later glyph
    // of the same character (a combining mark) keeps its offset from it.
    let mut first_x: Vec<Option<Pixels>> = vec![None; shaped.slots.len()];
    let font_size = line.font_size;
    for run in &line.runs {
        for glyph in &run.glyphs {
            let Some(&slot_i) = shaped.slot_of_byte.get(glyph.index) else {
                continue;
            };
            let slot = shaped.slots[slot_i as usize];
            if slot.blank {
                continue;
            }
            let anchor = *first_x[slot_i as usize].get_or_insert(glyph.position.x);
            let x = origin.x + cell_w * slot.col as f32 + (glyph.position.x - anchor);
            let at = point(x, baseline + glyph.position.y);
            let _ = if glyph.is_emoji {
                window.paint_emoji(at, run.font_id, glyph.id, font_size)
            } else {
                window.paint_glyph(at, run.font_id, glyph.id, font_size, slot.color)
            };
        }
    }
    // The icons, each at its cell on the line's baseline. A glyph from the
    // icon font is wider than a cell; the cell after an icon is a space in a
    // prompt, so it overhangs into nothing.
    for &(col, ch, color) in &shaped.icons {
        if let Some((font_id, glyph_id)) = icon_glyph(window, ch, font_size) {
            let at = point(origin.x + cell_w * col as f32, baseline);
            let _ = window.paint_glyph(at, font_id, glyph_id, font_size, color);
        }
    }
    for &(start, len, color, kind) in &shaped.decorations {
        // gpui's own offsets for the two lines, so they land where they did.
        let y = match kind {
            Decoration::Underline => baseline + line.descent * 0.618,
            Decoration::Strikethrough => {
                (line.ascent * 0.5 + (baseline - origin.y)) * 0.5 + origin.y
            }
        };
        window.paint_quad(fill(
            Bounds::new(
                point(origin.x + cell_w * start as f32, y),
                size(cell_w * len as f32, hairline),
            ),
            color,
        ));
    }
}

/// Whether a link occupying `len` cells from `start` on row `r` is the one
/// under the pointer. `hover` is `None` unless Cmd is held, which is what
/// makes the underline a Cmd+hover affordance rather than permanent markup.
///
/// A stationary pointer whose Cmd is released keeps its underline until the
/// next move: nothing reports a bare modifier release to a body.
fn under_hover(hover: Option<(usize, usize)>, r: usize, start: usize, len: usize) -> bool {
    hover.is_some_and(|(hc, hr)| hr == r && hc >= start && hc < start + len)
}

/// How a link is drawn now (#335): `thickness` in hairlines, `alpha` of the
/// underline, `tint` the faint fill behind the text (0 for none).
#[derive(Clone, Copy, Debug, PartialEq)]
struct LinkLook {
    thickness: f32,
    alpha: f32,
    tint: f32,
}

/// The look of a link, or `None` for no mark. A link the program marked itself
/// (OSC 8) wears a thin dim underline at rest, because its text need not look
/// like one; one found by pattern shows nothing until Cmd+hover, which makes
/// every link, marked or not, a full-strength double underline over a faint
/// tint, so the feedback is the same and a marked link visibly changes.
fn link_look(marked: bool, hovered: bool) -> Option<LinkLook> {
    match (marked, hovered) {
        (_, true) => Some(LinkLook {
            thickness: 2.,
            alpha: 1.,
            tint: 0.15,
        }),
        (true, false) => Some(LinkLook {
            thickness: 1.,
            alpha: 0.5,
            tint: 0.,
        }),
        (false, false) => None,
    }
}

/// Whether a row can be skipped by the painter. Blank text is not enough:
/// a space with a background is a painted cell. Pi draws its cursor as an
/// inverse-video space, and on an empty input line that space is the whole
/// row, so skipping "rows with no text" skipped the cursor and it could
/// not be seen until something was typed beside it. The same skip would
/// have hidden any TUI's full-width highlight on an empty row.
/// A copy of `row` whose cell at `col` is the cursor's: the cursor colour
/// behind and the cursor text colour on the letter. The block is painted
/// under the text, and a theme whose cursor is its foreground left the
/// letter the colour of the block (#343); a cell with its own background
/// also painted over the block. The row's text is untouched.
fn with_cursor_cell(
    row: &infiniterm_term::grid::Row,
    col: usize,
    cursor: [u8; 3],
    text: [u8; 3],
) -> infiniterm_term::grid::Row {
    let mut runs = Vec::with_capacity(row.runs.len() + 2);
    let mut at = 0usize;
    for run in &row.runs {
        let n = run.text.chars().count();
        if col < at || col >= at + n {
            runs.push(run.clone());
            at += n;
            continue;
        }
        let chars: Vec<char> = run.text.chars().collect();
        let i = col - at;
        for (part, own) in [
            (&chars[..i], false),
            (&chars[i..=i], true),
            (&chars[i + 1..], false),
        ] {
            if part.is_empty() {
                continue;
            }
            let mut piece = run.clone();
            piece.text = part.iter().collect();
            if own {
                piece.fg = text;
                piece.bg = Some(cursor);
                piece.dim = false;
            }
            runs.push(piece);
        }
        at += n;
    }
    infiniterm_term::grid::Row {
        runs,
        ..row.clone()
    }
}

fn row_paints_nothing(row: &infiniterm_term::grid::Row) -> bool {
    row.text.trim().is_empty() && row.runs.iter().all(|r| r.bg.is_none())
}

/// What is appended after a dead session's ring. The order matters: the
/// alternate screen is left first so the notice lands on the primary
/// screen, and the reset of attributes comes last so the shell starts clean.
/// `resume` is the command that gets the card's agent session back, when
/// known (`agent_state::resume_command`): printed on its own line, plain
/// (no dim) so it selects and pastes as typed.
pub fn lost_session_tail(when: &str, resume: Option<&str>) -> String {
    let mut out = format!(
        "\x1b[?1049l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[<u\x1b[?25h\x1b[0m\r\n\x1b[2m[session lost {when}; this is a new shell]\x1b[0m\r\n"
    );
    if let Some(cmd) = resume {
        out.push_str(&format!(
            "\x1b[2mto pick the agent up where it was:\x1b[0m {cmd}\r\n"
        ));
    }
    out
}

/// What a card opened from a saved workspace that kept its agent (#852)
/// shows before the new shell's prompt: where it came from and the command
/// that resumes the agent, plain so it selects and pastes as typed. No
/// ring and no dead program's modes to undo, unlike `lost_session_tail`.
pub fn saved_session_tail(resume: &str) -> String {
    format!(
        "\x1b[2m[opened from a saved workspace; this is a new shell]\x1b[0m\r\n\x1b[2mto pick the agent up where it was:\x1b[0m {resume}\r\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // The resume command is on its own, undimmed, so it copies as typed.
    #[test]
    fn a_card_from_a_saved_workspace_says_so_and_offers_the_resume() {
        let tail = saved_session_tail("claude --resume a1");
        assert!(tail.contains("saved workspace"));
        assert!(tail.ends_with("\x1b[0m claude --resume a1\r\n"));
    }

    /// A joined terminal's paths are the host's (#555): this Mac's disk says
    /// nothing about them, and checking it dropped every click.
    #[test]
    fn in_a_joined_terminal_a_path_is_a_link_without_a_look_at_this_disk() {
        let line = "edited /no/such/dir/on/this/mac/disk.rs:42 just now";
        let here = TerminalBody::scan_links(line, "/", None, &[], false, &[]);
        assert!(
            here.iter().all(|(f, _)| f.kind != LinkKind::Path),
            "a path that is not on this disk is no link in a local terminal"
        );
        let joined = TerminalBody::scan_links(line, "/", None, &[], true, &[]);
        let paths: Vec<_> = joined
            .iter()
            .filter(|(f, _)| f.kind == LinkKind::Path)
            .collect();
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0].0.target, "/no/such/dir/on/this/mac/disk.rs");
        assert_eq!(paths[0].0.line, Some(42));
        assert!(paths[0].1.is_some(), "clickable");
        // An address is still an address.
        let url =
            TerminalBody::scan_links("see https://infiniterm.app/x", "/", None, &[], true, &[]);
        assert!(url
            .iter()
            .any(|(f, k)| f.kind == LinkKind::Url && k.is_none()));
    }

    /// A pasted image in a joined terminal is found on the clipboard with the
    /// extension its format has (#556); text alone is not an image.
    #[test]
    fn a_clipboard_image_is_found_with_its_extension_and_text_is_not_one() {
        let png = gpui::Image::from_bytes(gpui::ImageFormat::Png, vec![1, 2, 3]);
        let found = clipboard_image(&ClipboardItem::new_image(&png)).expect("an image");
        assert_eq!(found, ("png".to_string(), vec![1, 2, 3]));
        let jpg = gpui::Image::from_bytes(gpui::ImageFormat::Jpeg, vec![9]);
        assert_eq!(
            clipboard_image(&ClipboardItem::new_image(&jpg)).unwrap().0,
            "jpg"
        );
        assert!(clipboard_image(&ClipboardItem::new_string("hello".into())).is_none());
    }

    /// Ctrl+V in a joined card (#556): an image here goes to the host; text, or
    /// nothing, leaves the key to the program.
    #[test]
    fn ctrl_v_sends_an_image_only_when_there_is_one_and_no_text() {
        assert!(ctrl_v_sends_image(false, true));
        assert!(
            !ctrl_v_sends_image(true, true),
            "text wins: the key goes on"
        );
        assert!(!ctrl_v_sends_image(true, false));
        assert!(!ctrl_v_sends_image(false, false));
    }

    #[test]
    fn a_lost_card_waits_longer_after_each_failure_up_to_a_cap() {
        assert_eq!(rejoin_wait_ms(0), 2000.);
        assert_eq!(rejoin_wait_ms(1), 4000.);
        assert_eq!(rejoin_wait_ms(3), 16000.);
        assert_eq!(rejoin_wait_ms(4), 30_000.);
        assert_eq!(rejoin_wait_ms(500), 30_000.);
    }

    #[test]
    fn a_lost_card_tries_when_due_says_why_it_failed_and_stops_on_a_final_answer() {
        let mut l = LostLink::new(1000.);
        assert!(!l.due(1500.), "not before the first wait");
        assert!(l.due(3000.));
        l.in_flight = true;
        assert!(!l.due(9000.), "one try at a time");
        l.failed(5000., "Connection refused", false);
        assert_eq!(l.note, "Lost the connection to the host; joining again");
        assert_eq!(l.detail.as_deref(), Some("Connection refused"));
        assert!(!l.due(5000.) && l.due(5000. + rejoin_wait_ms(1)));
        // The host said the session is gone: no more tries on its own...
        l.failed(6000., "no session s1 on this host", true);
        assert_eq!(l.note, "no session s1 on this host");
        assert_eq!(l.detail, None, "a final answer is the note itself");
        assert!(!l.due(1e9));
        // ...until the canvas connection comes back: then at once.
        l.poke(7000.);
        assert!(l.due(7000.) && l.tries == 0 && !l.fatal);
    }

    // The cause under the banner has no socket path and no os error number.
    #[test]
    fn the_banner_cause_drops_paths_and_os_error_numbers() {
        assert_eq!(
            short_cause(
                "ift: no running infiniterm to join on this host (/Users/x/.local/share/infiniterm/j.sock): Connection refused (os error 61)"
            ),
            "no running infiniterm to join on this host: Connection refused"
        );
        assert_eq!(short_cause("Connection refused"), "Connection refused");
        // Parentheses that are not a path or an os error stay.
        assert_eq!(
            short_cause("host key changed (see ssh)"),
            "host key changed (see ssh)"
        );
        // Nothing left after trimming: the original text is kept.
        assert_eq!(short_cause("(os error 61)"), "(os error 61)");
        // A failure with no text has no second line.
        let mut l = LostLink::new(0.);
        l.failed(1., "", false);
        assert_eq!(l.detail, None);
    }

    #[test]
    fn a_card_joining_for_the_first_time_tries_at_once() {
        let l = LostLink::first(500.);
        assert!(l.due(500.));
        assert!(l.note.contains("joining"));
    }

    // On Windows the icons are painted apart from the line instead.
    #[cfg(windows)]
    #[test]
    fn on_windows_icons_are_painted_apart_and_the_font_has_no_fallback_list() {
        assert!(SEPARATE_ICONS);
        assert!(term_font("Cascadia Mono").fallbacks.is_none());
        // The family gpui must find is the one in the bundled font's name table.
        assert_eq!(ICON_FAMILY, "Symbols Nerd Font Mono");
    }

    /// Every terminal font carries the bundled icon font behind it, whatever
    /// family the settings name, or a Mac without a Nerd Font draws boxes.
    #[cfg(not(windows))]
    #[test]
    fn every_terminal_font_falls_back_to_the_icon_font() {
        for family in ["Menlo", "IosevkaTerm Nerd Font Mono"] {
            let f = term_font(family);
            assert_eq!(f.family.as_ref(), family);
            let fallbacks = f.fallbacks.expect("a fallback list");
            assert_eq!(fallbacks.fallback_list(), [ICON_FONT.to_string()]);
        }
    }

    /// A card half out of the window paints only the rows the window shows:
    /// its off-screen rows were clipped anyway but still cost their glyphs.
    #[test]
    fn only_rows_the_window_shows_are_painted() {
        let shown = Bounds::new(point(px(0.), px(100.)), size(px(500.), px(50.)));
        let h = px(20.);
        // Rows from y = 0: 0..20, 20..40 ... row 4 is 80..100, row 5 100..120.
        assert!(
            !row_on_screen(px(0.), h, 4, shown),
            "ends where the view starts"
        );
        assert!(row_on_screen(px(0.), h, 5, shown));
        assert!(
            row_on_screen(px(0.), h, 7, shown),
            "140..160 overlaps the 150 edge"
        );
        assert!(
            !row_on_screen(px(0.), h, 8, shown),
            "starts where the view ends"
        );
        // A row cut by the edge still paints.
        assert!(row_on_screen(px(-10.), h, 5, shown));
    }

    /// The letter under a block cursor takes the cursor text colour on the
    /// cursor colour, and the rest of the row and its text are left alone.
    #[test]
    fn the_cursor_cell_is_split_out_of_its_run() {
        use infiniterm_term::grid::{Row, Run};
        let run = |text: &str, fg: [u8; 3]| Run {
            text: text.into(),
            fg,
            bg: None,
            bold: false,
            italic: false,
            underline: false,
            strikeout: false,
            dim: false,
        };
        let row = Row {
            runs: vec![run("ab", [1, 1, 1]), run("cde", [2, 2, 2])],
            text: "abcde".into(),
            ..Row::default()
        };
        let out = with_cursor_cell(&row, 3, [9, 9, 9], [7, 7, 7]);
        let texts: Vec<_> = out.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["ab", "c", "d", "e"]);
        assert_eq!(out.text, "abcde");
        assert_eq!(
            (out.runs[2].fg, out.runs[2].bg),
            ([7, 7, 7], Some([9, 9, 9]))
        );
        assert_eq!(out.runs[1].fg, [2, 2, 2]);
        assert_eq!(out.runs[3].bg, None);
        // The first and last cells of the row, and a column past the end.
        assert_eq!(with_cursor_cell(&row, 0, [9; 3], [7; 3]).runs[0].text, "a");
        assert_eq!(with_cursor_cell(&row, 4, [9; 3], [7; 3]).runs.len(), 3);
        assert_eq!(with_cursor_cell(&row, 9, [9; 3], [7; 3]).runs, row.runs);
    }

    fn body() -> TerminalBody {
        let metrics = Metrics {
            family: "Menlo".into(),
            font_px: 14.,
            line_height: 1.2,
            cell_w: 8.4,
            weight: FontWeight::NORMAL,
            bold_weight: FontWeight::BOLD,
        };
        TerminalBody::new(
            &metrics,
            Palette::default_palette(),
            Size { w: 800., h: 600. },
            1000,
            "/tmp".into(),
        )
    }

    // Pi's cursor on an empty input line: one inverse-video space. Its
    // text trims to nothing and it must be painted anyway.
    #[test]
    fn a_blank_row_with_a_background_is_still_painted() {
        use infiniterm_term::grid::{Row, Run};
        let run = |bg: Option<[u8; 3]>| Run {
            text: " ".into(),
            fg: [0, 0, 0],
            bg,
            bold: false,
            italic: false,
            underline: false,
            strikeout: false,
            dim: false,
        };
        let cursor = Row {
            runs: vec![run(Some([200, 200, 200]))],
            text: " ".into(),
            zerowidth: vec![],
            hyperlinks: vec![],
        };
        assert!(
            !row_paints_nothing(&cursor),
            "an inverse space is a painted cell"
        );
        let empty = Row {
            runs: vec![run(None)],
            text: "      ".into(),
            zerowidth: vec![],
            hyperlinks: vec![],
        };
        assert!(
            row_paints_nothing(&empty),
            "a truly blank row is still skipped"
        );
        let text = Row {
            runs: vec![run(None)],
            text: " x ".into(),
            zerowidth: vec![],
            hyperlinks: vec![],
        };
        assert!(!row_paints_nothing(&text));
    }

    // The same contract for a terminal: an empty character is not taken,
    // so macOS composes; the emoji panel's text arrives with no key at all
    // and is written as if typed.
    #[test]
    fn a_terminal_ignores_a_composition_prefix_and_writes_inserted_text() {
        use gpui::{Keystroke, Modifiers};
        let mut b = body();
        b.pane = Some(1);
        let dead = Keystroke {
            modifiers: Modifiers {
                alt: true,
                ..Default::default()
            },
            key: "e".into(),
            key_char: Some("".into()),
        };
        // `key` needs an App for the clipboard arms; the encoder path it
        // reaches for this key does not, so the check goes through the
        // encoder the body calls, with the body's own gate state.
        let k = infiniterm_term::keys::Key {
            name: &dead.key,
            text: dead.key_char.as_deref(),
            alt: true,
            ..Default::default()
        };
        assert_eq!(
            infiniterm_term::keys::encode_with(&k, false, b.kitty_keys()),
            None,
            "nothing to send for a bare dead key, which is what makes it Ignored"
        );
        b.insert_text("🎉");
        assert_eq!(
            b.outgoing.concat(),
            "🎉".as_bytes(),
            "inserted text is written as typed"
        );
    }

    // A cursor position report, a clipboard write and a title, as a ring
    // would hold them from a program's past. Live, the report is answered
    // and the clipboard is set; replayed, only the title survives.
    const HISTORY: &[u8] = b"\x1b]0;old title\x07\x1b[6n\x1b]52;c;aGVsbG8=\x07text";

    #[test]
    fn live_output_answers_queries_and_sets_the_clipboard() {
        let mut b = body();
        b.feed(HISTORY);
        assert!(!b.replies.is_empty(), "the cursor report is answered");
        assert_eq!(b.clipboard_out.as_deref(), Some("hello"));
        assert_eq!(b.title.as_deref(), Some("old title"));
    }

    // The same bytes as history: nothing is answered, nothing reaches the
    // clipboard, the screen and the title are what they were.
    #[test]
    fn a_replay_draws_the_past_without_reliving_it() {
        let mut b = body();
        b.feed_replay(HISTORY);
        assert!(
            b.replies.is_empty(),
            "a question from the past is not answered again"
        );
        assert!(
            b.clipboard_out.is_none(),
            "history does not touch the clipboard"
        );
        assert_eq!(b.title.as_deref(), Some("old title"));
        assert!(b.dirty, "and it still needs painting");
    }

    // The underline is drawn only under the pointer, and only while Cmd is
    // held: `hover` is None otherwise.
    #[test]
    fn a_link_underlines_only_under_a_cmd_hover() {
        assert!(!under_hover(None, 3, 5, 4));
        assert!(under_hover(Some((5, 3)), 3, 5, 4));
        assert!(under_hover(Some((8, 3)), 3, 5, 4));
        // The cell past the end, the row above, the cell before.
        assert!(!under_hover(Some((9, 3)), 3, 5, 4));
        assert!(!under_hover(Some((5, 2)), 3, 5, 4));
        assert!(!under_hover(Some((4, 3)), 3, 5, 4));
    }

    // A link the program marked (OSC 8) wears a dim thin underline at rest; one
    // found by pattern nothing. Under Cmd+hover both get the strong look, so a
    // marked link visibly changes.
    #[test]
    fn a_marked_link_changes_when_hovered_and_a_pattern_link_appears() {
        assert_eq!(link_look(false, false), None);
        let rest = link_look(true, false).unwrap();
        let hover = link_look(true, true).unwrap();
        assert!(rest.alpha < hover.alpha && rest.thickness < hover.thickness);
        assert_eq!(rest.tint, 0.);
        assert!(hover.tint > 0.);
        assert_eq!(link_look(false, true), Some(hover));
    }

    // OSC 8 end to end through the body: bytes in, the row's span in, a link
    // at those columns that opens the program's address (#335). A `file:` one
    // is not offered.
    #[test]
    fn an_osc8_hyperlink_in_the_output_is_a_link_at_its_columns() {
        let mut b = body();
        b.feed(
            b"go \x1b]8;;https://example.com/osc8\x1b\\CLICK ME\x1b]8;;\x1b\\ ok \x1b]8;;file:///etc/passwd\x1b\\NOPE\x1b]8;;\x1b\\\r\n",
        );
        let frame = b
            .grid
            .frame(&infiniterm_term::palette::Palette::default_palette());
        b.refresh_links(&frame, &[0]);
        let (found, _) = b.link_at(5, 0).expect("a link under CLICK ME").clone();
        assert_eq!(found.target, "https://example.com/osc8");
        assert_eq!(found.text, "CLICK ME");
        assert!(found.marked, "an OSC 8 link is underlined at rest");
        assert!(b.link_at(0, 0).is_none(), "plain text before it");
        assert!(b.link_at(16, 0).is_none(), "a file: address is not offered");
    }

    // Cmd+Alt+click on a path shows it in its folder instead of opening it
    // (Ekin, 2026-12-24); plain Cmd+click still opens, and a URL ignores Alt.
    #[test]
    fn cmd_alt_click_on_a_path_reveals_it_and_cmd_click_still_opens() {
        let name = format!("ift-reveal-{}.txt", std::process::id());
        let file = std::path::Path::new("/tmp").join(&name);
        std::fs::write(&file, "x").unwrap();
        let mut b = body();
        b.feed(format!("see {name} or https://example.com/x\r\n").as_bytes());
        let frame = b
            .grid
            .frame(&infiniterm_term::palette::Palette::default_palette());
        b.refresh_links(&frame, &[0]);
        let at = |col: f64| Point {
            x: PAD + col * 8.4 + 1.,
            y: PAD + 1.,
        };
        let url_col = (4 + name.len() + 4) as f64;
        let cmd = gpui::Modifiers {
            platform: true,
            ..Default::default()
        };
        let cmd_alt = gpui::Modifiers { alt: true, ..cmd };
        let left = gpui::MouseButton::Left;
        assert_eq!(
            b.mouse_down(at(5.), left, &cmd_alt, 1),
            BodyAction::Reveal(format!("/tmp/{name}"))
        );
        assert!(matches!(
            b.mouse_down(at(5.), left, &cmd, 1),
            BodyAction::Open(_)
        ));
        assert!(matches!(
            b.mouse_down(at(url_col + 2.), left, &cmd_alt, 1),
            BodyAction::OpenLink { .. }
        ));
        std::fs::remove_file(&file).unwrap();
    }

    // The word rule stops at the colon of `https://`, so a double-click on
    // an address selected only `//host/path`.
    #[test]
    fn a_double_click_on_a_link_selects_the_whole_address() {
        let mut b = body();
        let line = "see https://github.com/a/b now";
        b.feed(format!("{line}\r\n").as_bytes());
        b.link_texts = vec![line.to_string()];
        b.links = vec![find_links_in(line, None)
            .into_iter()
            .map(|f| (f, None))
            .collect()];
        let at = |col: f64| Point {
            x: PAD + col * 8.4 + 1.,
            y: PAD + 1.,
        };
        let plain = gpui::Modifiers::default();
        b.mouse_down(at(12.), gpui::MouseButton::Left, &plain, 2);
        b.mouse_up(at(12.), gpui::MouseButton::Left, &plain);
        assert_eq!(
            b.grid.selection_text().as_deref(),
            Some("https://github.com/a/b")
        );
    }

    // `terminal.copyOnSelect`: a finished drag hands its text to the
    // clipboard; off (the default), nothing is copied until Cmd+C.
    #[test]
    fn copy_on_select_copies_a_finished_selection() {
        let at = |col: f64, row: f64| Point {
            x: PAD + col * 8.4 + 1.,
            y: PAD + row * 14. * 1.2 + 1.,
        };
        let onto = |col: f64, row: f64| Point {
            x: PAD + col * 8.4 + 7.,
            y: PAD + row * 14. * 1.2 + 1.,
        };
        let plain = gpui::Modifiers::default();
        for on in [false, true] {
            let mut b = body();
            b.copy_on_select = on;
            b.feed(b"one two\r\n");
            b.mouse_down(at(0., 0.), gpui::MouseButton::Left, &plain, 1);
            b.mouse_move(onto(2., 0.), &plain);
            b.mouse_up(onto(2., 0.), gpui::MouseButton::Left, &plain);
            assert_eq!(b.clipboard_out.as_deref(), on.then_some("one"));
        }
    }

    // Shift+click grows the selection to the click instead of starting a
    // new one, and a drag held past the edge asks to scroll, faster the
    // further out, until the pointer comes back in or lets go.
    #[test]
    fn shift_click_extends_and_a_drag_past_the_edge_scrolls() {
        let mut b = body();
        b.feed(b"one two three four five\r\nsix seven eight nine ten\r\n");
        let at = |col: f64, row: f64| Point {
            x: PAD + col * 8.4 + 1.,
            y: PAD + row * 14. * 1.2 + 1.,
        };
        // The right half of a cell, so a drag ending on a character takes it.
        let onto = |col: f64, row: f64| Point {
            x: PAD + col * 8.4 + 7.,
            y: PAD + row * 14. * 1.2 + 1.,
        };
        let plain = gpui::Modifiers::default();
        let shift = gpui::Modifiers {
            shift: true,
            ..Default::default()
        };
        b.mouse_down(at(0., 0.), gpui::MouseButton::Left, &plain, 1);
        b.mouse_move(onto(2., 0.), &plain);
        b.mouse_up(onto(2., 0.), gpui::MouseButton::Left, &plain);
        assert_eq!(b.grid.selection_text().as_deref(), Some("one"));
        b.mouse_down(onto(6., 0.), gpui::MouseButton::Left, &shift, 1);
        b.mouse_up(onto(6., 0.), gpui::MouseButton::Left, &shift);
        assert_eq!(b.grid.selection_text().as_deref(), Some("one two"));
        // Without Shift a click starts over (and a click alone selects nothing).
        b.mouse_down(at(4., 1.), gpui::MouseButton::Left, &plain, 1);
        b.mouse_up(at(4., 1.), gpui::MouseButton::Left, &plain);
        assert_eq!(b.grid.selection_text(), None);
        // A drag above the card: negative, capped; below: positive; inside: none.
        b.mouse_down(at(0., 1.), gpui::MouseButton::Left, &plain, 1);
        b.mouse_move(Point { x: 10., y: -200. }, &plain);
        assert_eq!(b.autoscroll, -AUTOSCROLL_MAX_LINES);
        assert!(b.wants_frame(0.));
        b.mouse_move(
            Point {
                x: 10.,
                y: 600. + 20.,
            },
            &plain,
        );
        assert!(
            b.autoscroll > 0. && b.autoscroll <= AUTOSCROLL_MAX_LINES,
            "{}",
            b.autoscroll
        );
        b.mouse_move(at(3., 1.), &plain);
        assert_eq!(b.autoscroll, 0.);
        b.mouse_up(at(3., 1.), gpui::MouseButton::Left, &plain);
    }

    // Claude Code writes a paragraph as full rows with hard newlines; a
    // copy across the wrap joins them with a space, while a short row (a
    // code line, a list item) keeps its newline, and a different indent
    // is a different block.
    #[test]
    fn a_tui_wrapped_paragraph_copies_as_one_line() {
        let mut b = body();
        let cols = b.cols() as usize;
        // Rows 0 and 1 filled to within a word of the wrap width (two of
        // them: one long row among short ones is not a wrap), row 2 the
        // paragraph's tail, row 3 short, row 4 continuing after a short
        // row. The wrap width is the text's own, well short of the grid.
        let filler = "x".repeat(cols / 2);
        let text = format!(
            "  {filler} words\r\n  {filler} more\r\n  continue here\r\n  short\r\n  after\r\n"
        );
        b.feed(text.as_bytes());
        let at = |col: f64, row: f64| Point {
            x: PAD + col * 8.4 + 1.,
            y: PAD + row * 14. * 1.2 + 1.,
        };
        let onto = |col: f64, row: f64| Point {
            x: PAD + col * 8.4 + 7.,
            y: PAD + row * 14. * 1.2 + 1.,
        };
        let plain = gpui::Modifiers::default();
        b.mouse_down(at(2., 0.), gpui::MouseButton::Left, &plain, 1);
        b.mouse_move(onto(6., 4.), &plain);
        b.mouse_up(onto(6., 4.), gpui::MouseButton::Left, &plain);
        let copied = b.grid.selection_text().unwrap();
        assert_eq!(
            copied,
            format!("{filler} words {filler} more continue here\n  short\n  after")
        );
    }

    #[test]
    fn a_copy_keeps_real_line_breaks_and_drops_blank_tails() {
        let mut b = body();
        b.feed(b"one two three four\r\nfive six seven\r\n");
        let at = |col: f64, row: f64| Point {
            x: PAD + col * 8.4 + 1.,
            y: PAD + row * 14. * 1.2 + 1.,
        };
        let onto = |col: f64, row: f64| Point {
            x: PAD + col * 8.4 + 7.,
            y: PAD + row * 14. * 1.2 + 1.,
        };
        let plain = gpui::Modifiers::default();
        b.mouse_down(at(4., 0.), gpui::MouseButton::Left, &plain, 1);
        b.mouse_move(onto(12., 0.), &plain);
        b.mouse_up(onto(12., 0.), gpui::MouseButton::Left, &plain);
        assert_eq!(b.grid.selection_text().as_deref(), Some("two three"));
        // Across two rows from the middle.
        b.mouse_down(at(4., 0.), gpui::MouseButton::Left, &plain, 1);
        b.mouse_move(onto(3., 1.), &plain);
        b.mouse_up(onto(3., 1.), gpui::MouseButton::Left, &plain);
        assert_eq!(
            b.grid.selection_text().as_deref(),
            Some("two three four\nfive")
        );
        // Ending past the row's last character, in the blank tail: no
        // trailing newline, no trailing spaces.
        b.mouse_down(at(4., 0.), gpui::MouseButton::Left, &plain, 1);
        b.mouse_move(onto(40., 0.), &plain);
        b.mouse_up(onto(40., 0.), gpui::MouseButton::Left, &plain);
        assert_eq!(b.grid.selection_text().as_deref(), Some("two three four"));
        // Starting in the blank tail of a row and ending mid next row.
        b.mouse_down(at(30., 0.), gpui::MouseButton::Left, &plain, 1);
        b.mouse_move(onto(3., 1.), &plain);
        b.mouse_up(onto(3., 1.), gpui::MouseButton::Left, &plain);
        assert_eq!(b.grid.selection_text().as_deref(), Some("\nfive"));
        // A double-click word.
        b.mouse_down(at(5., 1.), gpui::MouseButton::Left, &plain, 2);
        b.mouse_up(at(5., 1.), gpui::MouseButton::Left, &plain);
        assert_eq!(b.grid.selection_text().as_deref(), Some("six"));
    }

    // A crowded frame draws every card as bars, and a double-click there fits
    // the card (`pan_mode::double_click_fits`); a readable card says no.
    #[test]
    fn a_crowded_terminal_reports_that_it_draws_bars() {
        use crate::body::CardBody;
        let mut b = body();
        assert!(!b.draws_bars());
        b.set_crowded(true);
        assert!(b.draws_bars());
        b.set_crowded(false);
        assert!(!b.draws_bars());
    }
}
