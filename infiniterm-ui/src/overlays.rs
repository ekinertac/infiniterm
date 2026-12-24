//! The template: the title bar with the workspace tabs, the canvas element,
//! the status bar, and the overlays (palette, name prompt, shortcuts panel).
//! Port of `App.svelte`'s markup and of `Palette.svelte`, `NamePrompt.svelte`,
//! `ShortcutPanel.svelte`, `WorkspaceTabs.svelte`, `StatusBar.svelte`,
//! `TitleBar.svelte`.
//!
//! Plain div trees. The palette and the prompt take the keys while open
//! (`input.rs` routes them here), so no card is listening and Enter, Escape
//! and the arrows are safe despite the cmd-only rule. Attention on a tab is
//! a dot, never a switch: the waiting colour for a card BLOCKED ON YOU, a
//! dimmer clay for `working`, never merged. A card that merely finished
//! gets no dot: the dot is a request, and one that is always on is not.
use crate::AppView;
use gpui::{
    canvas, div, prelude::*, px, Context, KeyDownEvent, Keystroke, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Render, ScrollWheelEvent, Window,
};
use infiniterm_core::agent_state::AgentState;
use infiniterm_core::format_zoom::format_zoom;
use infiniterm_core::palette::{
    fit_label, highlight, rank, rank_loose, sectionise, step_index, RankedItem, MAX_RESULTS,
};
use infiniterm_core::palette_usage::{recent_keys, usage_bonus, use_key, RECENT_LIMIT};
use infiniterm_core::saved_layout::CardKind;
use infiniterm_core::shortcuts::{filter_shortcuts, shortcut_sections, GESTURES};
use infiniterm_core::workspaces::reading_order;

/// Rows the palette shows at once; the selection is kept inside the window.
const PALETTE_ROWS: usize = 14;

/// How much of a palette row a snippet's first line may take before the
/// ellipsis; the name is the thing to read, the line is a reminder.
const SNIPPET_HINT_MAX_W_PX: f32 = 360.;
/// The workspace tabs' label size, shared by the "+" new-tab control and
/// by the editor and browser cards' tabs (`tab_strip.rs`, #693), so a card
/// tab reads at the size of a workspace tab.
pub(crate) const TAB_LABEL_FONT_PX: f32 = 12.;
/// A workspace tab's program icon, as a multiple of the label size, so a
/// glyph or a logo reads a little larger than the lower-case text beside it.
const TAB_ICON_SCALE: f32 = 1.25;
/// A workspace tab's padding on each side of its content, before
/// `tab.paddingX` has its say. A card tab's too, before `cardTab.paddingX`.
pub(crate) const TAB_PAD_X_PX: f32 = 6.;
/// A workspace tab's agent dots, one per agent card: a hint, not a badge.
const TAB_DOT_PX: f32 = 6.;
/// An idle card's dot is a lamp that is off: there, and no louder.
const TAB_IDLE_DOT_ALPHA: f32 = 0.45;
/// The working dot is dimmer than the waiting one, so a card still running
/// doesn't visually shout as loud as one already asking for you.
const TAB_WORKING_DOT_ALPHA: f32 = 0.6;
/// The title bar's tabs start clear of the traffic lights. Zero where
/// there are none: on Windows the system draws its own caption above this
/// row, so the inset would be 84 pixels of nothing at the left of the tabs.
#[cfg(target_os = "macos")]
const TITLE_BAR_TRAFFIC_LIGHT_INSET_PX: f32 = 84.;
#[cfg(not(target_os = "macos"))]
const TITLE_BAR_TRAFFIC_LIGHT_INSET_PX: f32 = 8.;
/// Below this the status bar's fps reads as a stall, not a frame rate.
const LOW_FPS_THRESHOLD: f32 = 50.;
/// A key cap: the panel's own ground for ink on a near-white cap, which
/// inverts with the theme (a light theme's `text_bright` is dark, and the
/// cap goes dark with light ink). Shared by the palette's hints and the
/// shortcuts panel's rows.
pub fn key_cap_box(key: &str, chrome: &crate::chrome::Chrome, ui: f32) -> gpui::Div {
    gpui::div()
        .px(px(KEY_CAP_PAD_X_PX * ui))
        .py(px(KEY_CAP_PAD_Y_PX * ui))
        .rounded_sm()
        .bg(chrome.text_bright)
        .font_weight(chrome.typography.bold.weight)
        .text_size(px(chrome.typography.size(KEY_CAP_FONT_PX) * ui))
        .text_color(chrome.bar_bg)
        .child(key.to_string())
}

/// What the palette calls everything that is not one of the five most
/// recently used entries.
const PALETTE_REST_TITLE: &str = "all";
/// A palette section heading ("recent", and so on).
pub const PALETTE_SECTION_FONT_PX: f32 = 10.;
/// The text inside a keycap badge, in a palette hint or the shortcuts
/// panel. A key cap is read, not scanned: at 10 px against the panel it was
/// the least legible thing in the app.
const KEY_CAP_FONT_PX: f32 = 12.;
/// A key cap's padding. Enough that a single letter is a key and not a
/// character that happens to have a border.
const KEY_CAP_PAD_X_PX: f32 = 6.;
const KEY_CAP_PAD_Y_PX: f32 = 1.;
/// A secondary caption below an overlay's title: the prompt's label, and
/// the shortcuts panel's section and gesture headings.
const CAPTION_FONT_PX: f32 = 11.;
/// An overlay's body text: the palette's rows, the prompt's field, the
/// shortcuts list.
pub const OVERLAY_BODY_FONT_PX: f32 = 13.;
/// A text field's minimum height in lines of the body font, so an empty
/// field is not a sliver (the save-as field once opened as one).
pub const FIELD_LINE_HEIGHT: f32 = 1.4;
/// The palette and shortcuts panel sit this far from the top, clear of the
/// title bar.
pub const OVERLAY_TOP_PAD_PX: f32 = 80.;
const PALETTE_WIDTH_PX: f32 = 640.;
/// The prompt sits lower than the palette: it interrupts one action, not a
/// search.
const PROMPT_TOP_PAD_PX: f32 = 120.;
const PROMPT_WIDTH_PX: f32 = 480.;
/// The dialog's insides: padding, the gap between its rows, and the buttons.
const DIALOG_PAD_PX: f32 = 16.;
/// The About window: the icon's side, the space between its lines, the
/// name's size, and the address it links to.
/// How far a remote instance's title bar leans toward its host's colour.
const REMOTE_BAR_TINT: f32 = 0.32;
const ABOUT_ICON_PX: f32 = 96.;
const ABOUT_GAP_PX: f32 = 6.;
const ABOUT_TITLE_FONT_PX: f32 = 18.;
const ABOUT_SITE: &str = "https://infiniterm.app";
const DIALOG_GAP_PX: f32 = 10.;
const DIALOG_BUTTON_GAP_PX: f32 = 8.;
const DIALOG_BUTTON_PAD_X_PX: f32 = 12.;
const DIALOG_BUTTON_PAD_Y_PX: f32 = 6.;
const DIALOG_KEY_PAD_PX: f32 = 5.;
/// The key cap's ground on a button: dark enough for white ink on orange.
const DIALOG_KEY_BG_ALPHA: f32 = 0.35;
/// The shortcuts list scrolls past this height rather than growing the
/// window to fit every command.
const SHORTCUTS_LIST_MAX_H_PX: f32 = 720.;
/// A shortcuts or gestures row's vertical padding.
const SHORTCUTS_ROW_PAD_PX: f32 = 4.;
const SHORTCUTS_WIDTH_PX: f32 = 680.;
/// The shortcuts panel's own title, larger than its rows: read first.
const PANEL_TITLE_FONT_PX: f32 = 15.;

impl AppView {
    fn command_labels(&self) -> Vec<(String, String)> {
        self.registry
            .all()
            .iter()
            .map(|c| (c.id.clone(), c.label.clone()))
            .collect()
    }

    /// The ranked list for the open source, sectioned into recent and rest.
    fn palette_rows(&self) -> (Vec<RankedItem>, usize, Vec<(String, usize)>) {
        let Some(source) = self.model.palette.source else {
            return (vec![], 0, vec![]);
        };
        let labels = self.command_labels();
        let labels_ref: Vec<(&str, &str)> = labels
            .iter()
            .map(|(i, l)| (i.as_str(), l.as_str()))
            .collect();
        let items = self.model.palette_items(source, &labels_ref);
        // A menu keeps its designed order: no usage bonus to reorder it and
        // no recent/rest split to move a row under a heading. Typing still
        // filters, and `rank` is stable, so what is left is in the order
        // the source listed it. See `Source::keeps_its_order`.
        if source.keeps_its_order() {
            // A symbol is found by its letters (`gtsym` for `get_symbols`), as
            // a path or a source line is, not by whole words as a command is.
            let ranked = if source.matches_loosely()
                || source == infiniterm_core::model::palette_state::Source::Symbols
            {
                rank_loose(&items, &self.model.palette.query, MAX_RESULTS, |_| 0.)
            } else {
                rank(&items, &self.model.palette.query, MAX_RESULTS, |_| 0.)
            };
            // The active theme stands apart from the choices: an untitled
            // heading after it is a rule (#72). Only while it leads the list;
            // typing may filter it away.
            let active_first = ranked.items.first().is_some_and(|i| {
                i.item.hint.as_deref()
                    == Some(infiniterm_core::model::palette_state::ACTIVE_THEME_HINT)
            });
            let heads = if matches!(
                source,
                infiniterm_core::model::palette_state::Source::Themes
                    | infiniterm_core::model::palette_state::Source::UiThemes
            ) && active_first
                && ranked.items.len() > 1
            {
                vec![(String::new(), 1)]
            } else {
                vec![]
            };
            return (ranked.items, ranked.total, heads);
        }
        let usage = &self.model.usage;
        let bonus = |id: &str| usage_bonus(usage.get(&use_key(source.id(), id)));
        // Paths are matched loosely: `edbody` is `src/editor_body.rs`.
        let ranked = if source.matches_loosely() {
            rank_loose(&items, &self.model.palette.query, MAX_RESULTS, bonus)
        } else {
            rank(&items, &self.model.palette.query, MAX_RESULTS, bonus)
        };
        let recent = recent_keys(usage, RECENT_LIMIT);
        // Both halves are titled: the five you actually use, then everything
        // else. Without a heading on the second one the list read as one run
        // of commands whose order nobody could explain.
        let sections = sectionise(
            &ranked.items,
            &recent,
            |item| use_key(source.id(), &item.id),
            PALETTE_REST_TITLE,
        );
        let mut flat = vec![];
        let mut heads = vec![];
        for s in sections {
            if !s.title.is_empty() {
                heads.push((s.title.clone(), flat.len()));
            }
            flat.extend(s.items);
        }
        (flat, ranked.total, heads)
    }

    /// Whether the key was taken. A key the field ignored is left for
    /// macOS's input context, so a dead key can begin a composition.
    pub fn palette_key(&mut self, k: &Keystroke, cx: &mut gpui::App) -> bool {
        let Some(source) = self.model.palette.source else {
            return false;
        };
        let mut taken = true;
        let (flat, _, _) = self.palette_rows();
        let index = self.model.palette.index.min(flat.len().saturating_sub(1));
        match k.key.as_str() {
            "escape" => self.model.close_palette(false),
            "enter" => {
                if let Some(item) = flat.get(index) {
                    let id = item.item.id.clone();
                    self.model.note_use(source, &id);
                    self.model.close_palette(true);
                    // Shift+Enter: the command's other way, if it has one.
                    self.model.run_shifted = k.modifiers.shift;
                    self.model.palette_run(source, &id);
                }
            }
            "down" => self.model.palette.index = step_index(index, flat.len(), 1),
            "up" => self.model.palette.index = step_index(index, flat.len(), -1),
            _ => {
                let paste = (k.modifiers.platform && k.key == "v")
                    .then(|| cx.read_from_clipboard().and_then(|c| c.text()))
                    .flatten();
                let edit = self.query_field.key(k, paste.as_deref());
                if let Some(text) = edit.clipboard() {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_string()));
                }
                if edit.changed() {
                    self.model.palette.query = self.query_field.text.clone();
                    self.model.palette.index = 0;
                }
                taken = !matches!(edit, crate::field::Edit::Ignored);
            }
        }
        // Live preview follows the highlight, which is the point for themes.
        if self.model.palette.source == Some(source) {
            let (flat, _, _) = self.palette_rows();
            let index = self.model.palette.index.min(flat.len().saturating_sub(1));
            let id = flat.get(index).map(|i| i.item.id.clone());
            self.model.palette_preview(source, id.as_deref());
        }
        self.perform_effects();
        // A pick that ran no command (a greyed row, a theme) left it set.
        self.model.run_shifted = false;
        taken
    }

    /// The panel takes the keys while open: Escape closes, typing filters.
    /// The commands the panel shows for its filter, in order, with the list
    /// child each row is (a section's heading comes before its rows), for
    /// the highlight, the copy and the scroll.
    fn shortcut_rows(&self) -> Vec<(String, usize)> {
        let labels = self.command_labels();
        let labels_ref: Vec<(&str, &str)> = labels
            .iter()
            .map(|(i, l)| (i.as_str(), l.as_str()))
            .collect();
        let sections = filter_shortcuts(
            &shortcut_sections(
                // As this platform shows its chords (`Model::shown_keymap`).
                &self.model.shown_keymap(),
                &labels_ref,
                self.model.modifier_labels(),
            ),
            &self.shortcuts_field.text,
        );
        let mut rows = vec![];
        let mut child = 0;
        for s in sections {
            child += 1;
            for sc in s.shortcuts {
                rows.push((sc.id, child));
                child += 1;
            }
        }
        rows
    }

    pub fn shortcuts_key(&mut self, k: &Keystroke, cx: &mut gpui::App) -> bool {
        if k.key == "escape" {
            self.model.shortcuts_open = false;
            self.shortcuts_field = crate::field::Field::default();
            self.shortcuts_index = 0;
            return true;
        }
        let m = &k.modifiers;
        let plain = !m.platform && !m.alt && !m.control && !m.shift;
        let rows = self.shortcut_rows();
        // Up and Down walk the rows; the scroll follows the highlight.
        if plain && (k.key == "down" || k.key == "up") {
            let last = rows.len().saturating_sub(1);
            self.shortcuts_index = if k.key == "down" {
                (self.shortcuts_index + 1).min(last)
            } else {
                self.shortcuts_index.saturating_sub(1)
            };
            if let Some((_, child)) = rows.get(self.shortcuts_index) {
                self.shortcuts_scroll.scroll_to_item(*child);
            }
            return true;
        }
        // Cmd+C copies the highlighted command's id, what keybindings.json
        // binds (#76); a selection in the filter field is copied instead.
        if m.platform
            && !m.shift
            && !m.alt
            && !m.control
            && k.key == "c"
            && !self.shortcuts_field.selected()
        {
            if let Some((id, _)) = rows.get(self.shortcuts_index) {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(id.clone()));
                self.model.notify(format!("copied {id}"));
            }
            return true;
        }
        let paste = (k.modifiers.platform && k.key == "v")
            .then(|| cx.read_from_clipboard().and_then(|c| c.text()))
            .flatten();
        let edit = self.shortcuts_field.key(k, paste.as_deref());
        if let Some(text) = edit.clipboard() {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_string()));
        }
        // A new filter starts the highlight on its first match.
        if edit.changed() {
            self.shortcuts_index = 0;
            self.shortcuts_scroll.scroll_to_item(0);
        }
        !matches!(edit, crate::field::Edit::Ignored)
    }

    pub fn prompt_key(&mut self, k: &Keystroke, cx: &mut gpui::App) -> bool {
        let confirm = self.model.prompt.confirm;
        let mut taken = true;
        let back = k.modifiers.shift;
        let settled = match k.key.as_str() {
            "escape" => self.model.prompt.settle(None),
            // A confirm's buttons are walked by keys and Enter presses the
            // highlighted one (prompt.rs says why one key, not macOS's two).
            "enter" if confirm => self.model.prompt.press_choice(),
            "left" | "up" if confirm => {
                self.model.prompt.move_choice(-1);
                None
            }
            "right" | "down" if confirm => {
                self.model.prompt.move_choice(1);
                None
            }
            "tab" if confirm => {
                self.model.prompt.move_choice(if back { -1 } else { 1 });
                None
            }
            "enter" => {
                let v = self.model.prompt.value.clone();
                self.model.prompt.settle(Some(&v))
            }
            _ if !confirm => {
                let paste = (k.modifiers.platform && k.key == "v")
                    .then(|| cx.read_from_clipboard().and_then(|c| c.text()))
                    .flatten();
                let edit = self.prompt_field.key(k, paste.as_deref());
                if let Some(text) = edit.clipboard() {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_string()));
                }
                if edit.changed() {
                    self.model.prompt.value = self.prompt_field.text.clone();
                }
                taken = !matches!(edit, crate::field::Edit::Ignored);
                None
            }
            _ => None,
        };
        if let Some((pending, text)) = settled {
            self.model
                .answer(pending, text, |path| std::path::Path::new(path).exists());
        }
        self.perform_effects();
        taken
    }
}

impl AppView {
    /// A window-level fill (canvas, title bar, status bar) at the window's
    /// opacity; cards, dialogs and text keep theirs.
    pub fn window_fill(&self, c: gpui::Hsla) -> gpui::Hsla {
        crate::chrome::with_alpha(c, c.a * self.model.config.ui.window_opacity as f32)
    }

    /// Tells gpui whether the window may show the desktop through it, and
    /// whether blurred. Only on a change: the call touches the NSWindow.
    fn sync_window_background(&mut self, window: &mut Window) {
        use gpui::WindowBackgroundAppearance as Bg;
        let ui = &self.model.config.ui;
        let want = if ui.window_opacity >= 1. {
            Bg::Opaque
        } else if ui.window_blur {
            Bg::Blurred
        } else {
            Bg::Transparent
        };
        if self.window_bg != Some(want) {
            window.set_background_appearance(want);
            self.window_bg = Some(want);
        }
    }

    /// Keeps the two fields in step with the model's strings: a prompt that
    /// just opened gets its suggestion selected; a palette query that the
    /// model reset (it always resets on open) empties the field.
    fn sync_fields(&mut self) {
        let open = self.model.prompt.is_open();
        let serial = self.model.prompt.serial;
        if open && (!self.prompt_was_open || serial != self.prompt_serial) {
            self.prompt_field = match self.model.prompt.select {
                Some((a, b)) => crate::field::Field::open_selecting(&self.model.prompt.value, a, b),
                None => crate::field::Field::open(&self.model.prompt.value, true),
            };
        }
        self.prompt_was_open = open;
        self.prompt_serial = serial;
        if !self.model.shortcuts_open && !self.shortcuts_field.text.is_empty() {
            self.shortcuts_field = crate::field::Field::default();
        }
        if self.model.palette.query != self.query_field.text {
            self.query_field = crate::field::Field::open(&self.model.palette.query, false);
        }
        // The command opens the box with the card's address already in it,
        // SELECTED, so the first character typed replaces the whole URL the
        // way it does in a browser.
        if self.model.omni.open && self.model.omni.query != self.omni_field.text {
            self.omni_field = crate::field::Field::open(&self.model.omni.query, true);
        }
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_fields();
        // Chords are drawn as the platform shows them; the table follows a
        // changed keymap before anything below draws one.
        self.sync_platform_keys();
        self.sync_window_background(window);
        if !self.window_titled {
            if let Some(r) = &self.model.remote {
                window.set_window_title(&format!("infiniterm: {}", r.name));
                self.window_titled = true;
            }
        }
        // A fade is an animation: the system's reduced-motion switch and
        // `ui.animations` turn it into a cut.
        let animate = self.model.config.ui.animations && !self.reduce_motion;
        // A joined window's pictures are the host's files (#560).
        let host = self
            .viewer
            .then(|| self.file_source())
            .filter(|s| !s.is_local());
        self.background.update(
            &self.model.config.ui,
            crate::background_show::Pictures {
                bundled: self.backgrounds_dir.as_deref(),
                host: host.as_ref(),
            },
            animate,
            crate::now_ms(),
            window,
            cx,
        );
        let background = self.background.layers(
            self.model.config.ui.background_image_fit,
            self.window_fill(self.chrome.canvas_bg),
        );
        let chrome = self.chrome.clone();
        let entity = cx.entity();
        let focus = self.focus.clone();
        // Linux with client-side decorations: the window's buttons at the
        // end of the bar and resize bands on the border (`window_frame.rs`).
        #[cfg(all(unix, not(target_os = "macos")))]
        let frame = crate::window_frame::client_tiling(window);
        #[cfg(all(unix, not(target_os = "macos")))]
        let (trailing, edges) = match frame {
            Some(tiling) => (
                Some(self.window_buttons(window, self.chrome.text)),
                self.window_edges(tiling),
            ),
            None => (None, vec![]),
        };
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        let (trailing, edges): (Option<gpui::AnyElement>, Vec<gpui::AnyElement>) = (None, vec![]);
        let title_bar = self.render_title_bar(trailing, cx);
        let status_bar = self.render_status_bar(cx);
        let palette = self
            .model
            .palette_open()
            .then(|| self.render_palette(window, cx));
        let prompt = self.model.prompt.is_open().then(|| self.render_prompt(cx));
        let shortcuts = self.model.shortcuts_open.then(|| self.render_shortcuts(cx));
        let omnibox = self.model.omni.open.then(|| self.render_omnibox(cx));
        let whats_new = self.model.whats_new_open.then(|| self.render_whats_new(cx));
        let find_bar = self.model.find.open.then(|| self.render_find_bar(cx));
        let keycast = self
            .keycasts_alive(crate::now_ms())
            .then(|| self.render_keycast());
        let switcher = self
            .model
            .switcher
            .is_some()
            .then(|| self.render_switcher());
        // A drawn right-click menu (off macOS), over everything, title bar
        // included: a tab's menu opens from there.
        let menu = self
            .model
            .menu
            .is_some()
            .then(|| self.render_menu(window, cx));

        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(if self.model.config.ui.window_opacity < 1. {
                crate::chrome::with_alpha(chrome.canvas_bg, 0.)
            } else {
                chrome.canvas_bg
            })
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if this.key_down(e, cx) {
                    // Marks the key equivalent handled, or macOS sends
                    // the same key again as a key down.
                    cx.stop_propagation();
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &crate::AboutApp, _, cx| {
                this.run_command("app.about");
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &crate::CheckForUpdates, _, cx| {
                this.run_command("app.update.check");
                this.perform_effects();
                cx.notify();
            }))
            // Ctrl coming up commits the card switcher, the way letting go
            // of Cmd commits Cmd+Tab. gpui reports modifier changes to the
            // focused element like keys, so no NSEvent monitor is needed.
            // The PHYSICAL Ctrl, on every platform: the switcher is held with
            // Ctrl (Ctrl+Tab), and `roles` would turn Ctrl into Cmd for the
            // mouse off the Mac and commit it at once.
            .on_modifiers_changed(cx.listener(|this, e: &gpui::ModifiersChangedEvent, _, cx| {
                if this.model.switcher.is_some() && !e.modifiers.control {
                    this.model.switcher_commit();
                    this.perform_effects();
                    this.redraw = true;
                    cx.notify();
                }
            }))
            // The pointer over the title bar or the status bar is not over a
            // card edge or a page: the canvas's hover state (the card edge's
            // resize cursor, a browser page's cursor) is dropped there, or
            // it would keep answering for a pointer that left (#256).
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                let top = this.titlebar_h();
                let y = f32::from(e.position.y) as f64;
                let outside = y < top as f64 || y > top as f64 + this.model.view_size.h;
                if outside && (this.hover_edge.is_some() || this.hover_body.is_some()) {
                    this.hover_edge = None;
                    this.hover_body = None;
                    cx.notify();
                }
            }))
            .child(title_bar)
            .child(
                div()
                    .flex_1()
                    .relative()
                    .overflow_hidden()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, e: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus);
                            this.mouse_down(e);
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(|this, e: &MouseDownEvent, _, _| this.mouse_down(e)),
                    )
                    // The mouse's back and forward buttons go through the
                    // page under the pointer, like a browser's.
                    .on_mouse_down(
                        MouseButton::Navigate(gpui::NavigationDirection::Back),
                        cx.listener(|this, e: &MouseDownEvent, _, cx| {
                            this.mouse_navigate(e, false);
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Navigate(gpui::NavigationDirection::Forward),
                        cx.listener(|this, e: &MouseDownEvent, _, cx| {
                            this.mouse_navigate(e, true);
                            cx.notify();
                        }),
                    )
                    // A browser card's own right-click menu (the page asks for
                    // it once the down and up both arrive); every other body
                    // ignores the button, same as it always has.
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, e: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus);
                            this.mouse_down(e);
                            this.open_context_menu(e, cx);
                            cx.notify();
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, e: &MouseUpEvent, _, _| this.mouse_up(e)),
                    )
                    .on_mouse_up(
                        MouseButton::Middle,
                        cx.listener(|this, e: &MouseUpEvent, _, _| this.mouse_up(e)),
                    )
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|this, e: &MouseUpEvent, _, _| this.mouse_up(e)),
                    )
                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, _| this.mouse_move(e)))
                    .on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, _, _| this.wheel(e)))
                    // A file from the Finder. gpui turns the platform's drag
                    // into its own, so the paths arrive as ExternalPaths and
                    // the position is where the pointer let go.
                    .on_drop(
                        cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                            let at = this.to_content(window.mouse_position());
                            this.file_drop(paths.paths(), at);
                            cx.notify();
                        }),
                    )
                    .children(background)
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, cx| {
                                // macOS's text input system, for the emoji
                                // panel, dead keys and input methods. Has to
                                // be re-registered every paint; see ime.rs.
                                window.handle_input(
                                    &focus,
                                    gpui::ElementInputHandler::new(bounds, entity.clone()),
                                    cx,
                                );
                                let more = entity.update(cx, |this, cx| {
                                    let started = std::time::Instant::now();
                                    this.frame(bounds, window, cx);
                                    if std::env::var_os("INFINITERM_KEYLOG").is_some() {
                                        eprintln!(
                                            "[main-window] frame {} us",
                                            started.elapsed().as_micros()
                                        );
                                    }
                                    this.needs_frame()
                                });
                                // Only while something moves or arrives; an idle
                                // canvas draws nothing until the poll task or an
                                // event wakes it.
                                if more {
                                    window.request_animation_frame();
                                }
                            },
                        )
                        .size_full(),
                    )
                    .children(palette)
                    .children(prompt)
                    .children(shortcuts)
                    .children(omnibox)
                    .children(whats_new)
                    .children(find_bar)
                    .children(keycast)
                    .children(switcher),
            )
            .child(status_bar)
            .children(menu)
            .children(edges)
    }
}

impl AppView {
    /// `trailing`: anything at the bar's right end after the host chip (the
    /// window's own buttons on Linux with client-side decorations).
    fn render_title_bar(
        &self,
        trailing: Option<gpui::AnyElement>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // The interface multiplier (Cmd+Shift+= / -) reaches the tabs and the panels.
        let ui = self.model.ui_scale as f32;
        let chrome = &self.chrome;
        let tab_font_px = chrome.typography.size(TAB_LABEL_FONT_PX) * ui;
        let active = self.model.active_workspace.clone();
        // Any window can wear a colour (`window.color`): a remote one its
        // host's, the local one its choice, and none is the normal bar. The
        // tabs follow it (#173): the chosen tab's fill leans the same way and
        // the other names are drawn brighter, since the muted grey was made
        // for the plain bar and fades on a tint.
        let wear = self.model.window_color();
        let crate::chrome::TabColors {
            bar,
            idle_text,
            idle_faint,
            chosen_fill,
        } = crate::chrome::tab_colors(chrome, wear, REMOTE_BAR_TINT);
        // The ui theme (#425, #511) wins over the tint for the ground and sets the edge.
        let bar_style = chrome.bar_style(&self.model.ui_theme.titlebar, bar);
        // The tab keys of the same file (#544); unset keys are the tab as it was.
        let tab_style = chrome.tab_style(&self.model.ui_theme.tab, chosen_fill);
        let tab_radius = tab_style.radius.map(|r| px(r * ui));
        let tab_pad_x = tab_style.padding_x.unwrap_or(TAB_PAD_X_PX);
        // The program icons (#544): off unless the theme turns them on.
        let tab_theme = &self.model.ui_theme.tab;
        let icons_on = tab_theme.icons == Some(true);
        // `tab.iconSize` follows the interface size like the label does.
        let icon_px = infiniterm_core::tab_icon::size_px(
            tab_theme.icon_size.map(|s| s * f64::from(ui)),
            f64::from(tab_font_px * TAB_ICON_SCALE),
        ) as f32;
        let icon_style = tab_theme.icon_style.unwrap_or_default();
        let icons_dir =
            infiniterm_core::config_files::ui_theme_icons_dir(&self.model.ui_theme_name);
        let focused_card = self.model.selection.focused_id.as_deref();
        let shell = infiniterm_core::tab_icon::shell_name(
            &self.model.config.terminal.shell,
            std::env::var("SHELL").ok().as_deref(),
        );
        // Refilled by each tab's `canvas` below while it paints (#667).
        self.tab_bounds.borrow_mut().clear();
        // The "+" control's window bounds, filled while it paints.
        let plus_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>> =
            Default::default();
        // The tabs scroll sideways once they outgrow the bar (#912); a
        // vertical wheel scrolls them too, since gpui turns it sideways for a
        // row that scrolls on x only. `min_w_0` lets the row be narrower
        // than its tabs; each tab is `flex_none` so it keeps its width.
        let mut tabs = div()
            .id("workspace-tabs")
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&self.tabs_scroll);
        // The row's child index of the active tab, which the separators
        // shift, for `scroll_to_item`.
        let mut children = 0;
        let mut active_child = None;
        for (index, ws) in self.model.workspaces.iter().enumerate() {
            let cards = self.model.cards_on(Some(&ws.id));
            let is_active = active.as_deref() == Some(&ws.id);
            // One dot per card, in the cards' reading order on the canvas, so
            // the row of dots is the row of cards, each the card's own
            // colour: a done card is green only until you have looked at
            // it (`Model::clear_seen_done`), so a lit dot is news.
            let rects: Vec<_> = cards.iter().map(|c| c.rect).collect();
            let dots: Vec<_> = reading_order(&rects)
                .into_iter()
                .map(|i| cards[i].agent)
                .collect();
            // The icon of the program in the workspace's focused card (the
            // first card when none is focused); an enabled icon always draws.
            let focused_card = infiniterm_core::tab_icon::tab_focus(
                is_active,
                focused_card,
                ws.focused.as_deref(),
            );
            let icon = icons_on.then(|| {
                let shown: Vec<(bool, Option<infiniterm_core::tab_icon::Subject>)> =
                    reading_order(&rects)
                        .into_iter()
                        .map(|i| {
                            (
                                focused_card == Some(cards[i].id.as_str()),
                                infiniterm_core::tab_icon::subject(
                                    cards[i].kind,
                                    cards[i].proc.as_deref(),
                                    cards[i].agent,
                                    cards[i].agent_kind.as_deref(),
                                    cards[i].agent_session.as_deref(),
                                    self.model.program_owns_state(&cards[i].id),
                                ),
                            )
                        })
                        .collect();
                let has_file = |f: &str| {
                    icons_dir.as_ref().is_some_and(|d| {
                        self.icon_files.borrow_mut().has_file(
                            d,
                            f,
                            crate::now_ms(),
                            |p| p.metadata().and_then(|m| m.modified()).ok(),
                            |p| p.is_file(),
                        )
                    })
                };
                infiniterm_core::tab_icon::choose_subject(
                    infiniterm_core::tab_icon::representative(&shown)
                        .unwrap_or(infiniterm_core::tab_icon::Subject::Program(&shell)),
                    icon_style,
                    &tab_theme.icon_map,
                    &has_file,
                )
            });
            let id = ws.id.clone();
            let menu_id = ws.id.clone();
            let drop_line = chrome.text_bright;
            let mut tab = div()
                .id(gpui::SharedString::from(format!("tab-{}", ws.id)))
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                // The side borders are always there (clear) so the drop line
                // appears without moving the tabs: 2 px border plus the
                // padding (`tab.paddingX`, 6 px unless the theme sets it).
                .border_l_2()
                .border_r_2()
                .border_color(gpui::transparent_black())
                .px(px(tab_pad_x))
                .py_1()
                .map(|d| match tab_radius {
                    Some(r) => d.rounded(r),
                    None => d.rounded_sm(),
                })
                .text_size(px(tab_font_px))
                .font_weight(if is_active {
                    chrome.typography.bold.weight
                } else {
                    chrome.typography.regular.weight
                })
                .text_color(if is_active {
                    chrome.text_bright
                } else {
                    idle_text
                })
                .when_some(
                    if is_active {
                        Some(tab_style.active_fill)
                    } else {
                        tab_style.idle_fill
                    },
                    |d, fill| d.bg(fill.background()),
                )
                .cursor_pointer()
                .when(!is_active, |d| {
                    d.hover(|s| s.bg(crate::chrome::hover_fill(chosen_fill)))
                })
                // A card dragged over this tab (#667): lit like a hovered tab,
                // since the pointer is not hovering it as far as gpui knows
                // (the drag is the canvas's own gesture).
                .when(self.drop_tab.as_deref() == Some(ws.id.as_str()), |d| {
                    d.bg(crate::chrome::hover_fill(chosen_fill))
                })
                // Drag a tab onto another to take its place (#242).
                .on_drag(
                    crate::tab_drag::DraggedTab {
                        id: ws.id.clone(),
                        from: index,
                        name: ws.name.clone(),
                        font_family: chrome.typography.family.clone().into(),
                        font_weight: chrome.typography.bold.weight,
                        font_px: tab_font_px,
                        bg: chosen_fill,
                        fg: chrome.text_bright,
                    },
                    |dragged, _, _, cx| cx.new(|_| crate::tab_drag::TabGhost(dragged.clone())),
                )
                // A line at the edge where the dragged tab will sit after the
                // drop, not a fill on the tab under it (#417).
                .drag_over::<crate::tab_drag::DraggedTab>(move |style, dragged, _, _| {
                    match infiniterm_core::workspaces::drop_side(dragged.from, index) {
                        Some(infiniterm_core::workspaces::DropSide::Left) => {
                            style.border_l_2().border_color(drop_line)
                        }
                        Some(infiniterm_core::workspaces::DropSide::Right) => {
                            style.border_r_2().border_color(drop_line)
                        }
                        None => style,
                    }
                })
                .on_drop(
                    cx.listener(move |this, dragged: &crate::tab_drag::DraggedTab, _, cx| {
                        this.model.move_workspace(&dragged.id, index);
                        this.perform_effects();
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        this.open_tab_menu(&menu_id, e, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        // The bar behind a tab would start a window drag; the
                        // tab's own drag is the one wanted here (#414).
                        cx.stop_propagation();
                        this.model.show_workspace(&id);
                        this.perform_effects();
                        // A double-click on the name renames it (#413), the
                        // way a double-click on a card's label fits the card.
                        // The first click already made this workspace the
                        // active one, which is what the command renames.
                        if e.click_count >= 2 {
                            this.run_command("workspace.rename");
                        }
                        cx.notify();
                    }),
                )
                .when_some(icon, |d, icon| match icon {
                    // The icon font is only registered as a FALLBACK
                    // (`icon_font.rs`), so the glyph goes through a run whose
                    // font names it, like the terminal's text.
                    infiniterm_core::tab_icon::Icon::Glyph(glyph) => {
                        let run = gpui::TextRun {
                            len: glyph.len(),
                            font: crate::terminal_body::term_font(&chrome.typography.family),
                            color: if is_active {
                                chrome.text_bright
                            } else {
                                idle_text
                            },
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        d.child(
                            div()
                                .flex_none()
                                .text_size(px(icon_px))
                                .child(gpui::StyledText::new(glyph).with_runs(vec![run])),
                        )
                    }
                    infiniterm_core::tab_icon::Icon::File(file) => {
                        let path = icons_dir.as_ref().map(|dir| dir.join(&file));
                        d.when_some(path, |d, path| {
                            d.child(
                                gpui::img(path)
                                    .flex_none()
                                    .size(px(icon_px))
                                    .object_fit(gpui::ObjectFit::Contain),
                            )
                        })
                    }
                })
                // The name's slot is always as wide as the bold name, so the
                // chosen tab's bold weight does not shift its neighbours: a
                // hidden bold copy sizes the slot, the visible name is
                // centred over it.
                .child(
                    div()
                        .relative()
                        .child(
                            div()
                                .invisible()
                                .font_weight(chrome.typography.bold.weight)
                                .child(ws.name.clone()),
                        )
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .justify_center()
                                .child(ws.name.clone()),
                        ),
                );
            // One dot per card, in the colour its border wears, so the
            // dots and the cards they send you to agree; grey for a card
            // with nothing to say, so the row reads as lamps.
            for state in dots {
                let color = match state {
                    AgentState::Waiting => chrome.agent_waiting,
                    AgentState::Failed => chrome.agent_failed,
                    AgentState::Working => {
                        crate::chrome::with_alpha(chrome.agent_working, TAB_WORKING_DOT_ALPHA)
                    }
                    AgentState::Done => chrome.agent_done,
                    AgentState::None => crate::chrome::with_alpha(idle_faint, TAB_IDLE_DOT_ALPHA),
                };
                tab = tab.child(
                    div()
                        .w(px(TAB_DOT_PX * ui))
                        .h(px(TAB_DOT_PX * ui))
                        .rounded_full()
                        .bg(color),
                );
            }
            // This tab's window bounds, for a card drag to hit-test (#667): an
            // invisible child that fills the tab and reports where it painted.
            // Only the part the scrolled row shows (#912): a tab scrolled out
            // of view is no drop target and does not stop the bar's drag.
            let (store, tab_ws) = (self.tab_bounds.clone(), ws.id.clone());
            tab = tab.child(
                gpui::canvas(
                    move |bounds, window, _| {
                        let shown = bounds.intersect(&window.content_mask().bounds);
                        if !shown.is_empty() {
                            store.borrow_mut().push((tab_ws.clone(), shown));
                        }
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .size_full(),
            );
            // A one pixel outline over the tab's edge. It is a child, not the
            // tab's own border, so the drop line's side borders stay put.
            let outline = if is_active {
                tab_style.active_border
            } else {
                tab_style.idle_border
            };
            if let Some(color) = outline {
                tab = tab.relative().child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .map(|d| match tab_radius {
                            Some(r) => d.rounded(r),
                            None => d.rounded_sm(),
                        })
                        .border_1()
                        .border_color(color),
                );
            }
            // A line between two idle neighbours; none touches the chosen tab
            // unless `tab.separatorAroundActive` asks for it (#869).
            let after_active = index > 0
                && active.as_deref() == self.model.workspaces.get(index - 1).map(|w| w.id.as_str());
            // The slot is always there (clear next to the chosen tab) so
            // choosing a tab does not change the row's width.
            if let (Some(color), true) = (tab_style.separator, index > 0) {
                let shown = tab_style.separator_around_active || (!is_active && !after_active);
                tabs = tabs.child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .h(px(14. * ui))
                        .when(shown, |d| d.bg(color)),
                );
                children += 1;
            }
            if is_active {
                active_child = Some(children);
            }
            tabs = tabs.child(tab);
            children += 1;
        }
        // A switch (a click, Ctrl+digit, a new workspace) brings the chosen
        // tab into view once; between switches the row stays where the user
        // scrolled it (#912).
        {
            let mut scrolled_to = self.tabs_scrolled_to.borrow_mut();
            if *scrolled_to != active {
                if let Some(child) = active_child {
                    self.tabs_scroll.scroll_to_item(child);
                }
                *scrolled_to = active.clone();
            }
        }
        // The "+" sits outside the scrolled row so it is always reachable.
        let plus = div()
            .id("tab-new")
            .flex_none()
            .cursor_pointer()
            .hover(|s| s.bg(crate::chrome::hover_fill(chosen_fill)))
            .px_2()
            .py_1()
            .text_size(px(tab_font_px))
            .text_color(idle_faint)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.run_command("workspace.new");
                    cx.notify();
                }),
            )
            .child("+")
            // Where it painted, so the bar does not drag from it
            // (`title_drag::hover`).
            .child({
                let plus = plus_bounds.clone();
                gpui::canvas(move |bounds, _, _| plus.set(Some(bounds)), |_, _, _, _| ())
                    .absolute()
                    .size_full()
            });
        // A remote instance wears its host's colour: the bar leans toward it and
        // a chip on the right names the host, so it is never taken for the
        // local canvas (#118).
        let remote = self.model.remote.clone();
        let chip = remote.map(|r| {
            let color = gpui::rgb(
                ((r.color.0 as u32) << 16) | ((r.color.1 as u32) << 8) | r.color.2 as u32,
            );
            let luma =
                0.299 * r.color.0 as f32 + 0.587 * r.color.1 as f32 + 0.114 * r.color.2 as f32;
            div()
                .flex_none()
                .px_2()
                .py_0p5()
                .rounded_md()
                .bg(color)
                .text_color(if luma > 140. {
                    gpui::black()
                } else {
                    gpui::white()
                })
                .text_size(px(tab_font_px))
                .font_weight(chrome.typography.bold.weight)
                .child(r.name)
        });
        let bar = div()
            .h(px(self.titlebar_h()))
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .pl(px(TITLE_BAR_TRAFFIC_LIGHT_INSET_PX))
            .pr_2()
            .bg(self.window_fill(bar_style.bg))
            .border_b_1()
            .border_color(bar_style.border.unwrap_or(gpui::transparent_black()))
            .font_family(chrome.typography.family.clone())
            .font_weight(chrome.typography.regular.weight);
        // A card drag that reaches the title bar (#667). The drag is the
        // canvas's own gesture and its mouse listeners sit on the canvas, so
        // a pointer over the bar (outside it) reaches nobody: these two
        // window-level listeners hand the moves and the release over the bar
        // to the same `mouse_move` and `mouse_up`, only while a card gesture
        // runs. Bubble phase only, once, and only over the bar: over the
        // canvas the canvas's own listeners already ran.
        let entity = cx.entity();
        #[cfg(target_os = "macos")]
        let tab_bounds = self.tab_bounds.clone();
        let bar = bar.child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    // Every move with no button held, anywhere in the window:
                    // the window is movable only while the pointer is on the
                    // bare bar, so AppKit drags it from there and never from
                    // a tab or the "+" (`title_drag.rs`).
                    #[cfg(target_os = "macos")]
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, _| {
                        if phase != gpui::DispatchPhase::Capture || e.pressed_button.is_some() {
                            return;
                        }
                        let tabs = tab_bounds.borrow();
                        let controls = tabs.iter().map(|(_, b)| *b).chain(plus_bounds.get());
                        crate::title_drag::hover(crate::title_drag::on_bare_bar(
                            bounds, controls, e.position,
                        ));
                    });
                    let (moves, ups) = (entity.clone(), entity.clone());
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase != gpui::DispatchPhase::Bubble || !bounds.contains(&e.position) {
                            return;
                        }
                        moves.update(cx, |this, cx| {
                            if this.gesture.is_some() {
                                this.mouse_move(e);
                                cx.notify();
                            }
                        });
                    });
                    window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                        if phase != gpui::DispatchPhase::Bubble || !bounds.contains(&e.position) {
                            return;
                        }
                        ups.update(cx, |this, cx| {
                            if this.gesture.is_some() {
                                this.mouse_up(e);
                                this.perform_effects();
                                cx.notify();
                            }
                        });
                    });
                },
            )
            .absolute()
            .size_full(),
        );
        // A double-click that reaches the bar itself (not a tab or the "+",
        // which stop it) does the system's title bar action. The drag is
        // AppKit's own, while the pointer is on the bare bar (`title_drag.rs`).
        #[cfg(target_os = "macos")]
        let bar = bar.on_mouse_down(MouseButton::Left, |e: &MouseDownEvent, window, _| {
            if e.click_count >= 2 {
                window.titlebar_double_click();
            }
        });
        // Linux moves and maximises through the window manager, the move
        // only once the pointer travels with the button held; Windows as
        // before (`not_macos.rs::title_drag`).
        #[cfg(not(target_os = "macos"))]
        let bar = bar
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, _| {
                    let at = (f32::from(e.position.x), f32::from(e.position.y));
                    this.title_press = crate::title_drag::press(window, e.click_count, at);
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, _| {
                let Some(from) = this.title_press else { return };
                if e.pressed_button != Some(MouseButton::Left) {
                    this.title_press = None;
                    return;
                }
                let to = (f32::from(e.position.x), f32::from(e.position.y));
                if crate::title_drag::moved(window, from, to) {
                    this.title_press = None;
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.title_press = None),
            );
        // The tabs and the "+" share the room left of the chip; `min_w_0`
        // lets this group shrink below its content so the row scrolls.
        let bar = bar.child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .min_w_0()
                .child(tabs)
                .child(plus),
        );
        match trailing {
            None => bar.children(chip).into_any_element(),
            Some(buttons) => bar
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .children(chip)
                        .child(buttons),
                )
                .into_any_element(),
        }
    }

    /// Whether the focused card is a locked browser: the one fact the
    /// status bar needs to say the keyboard currently means something
    /// different than it did a keystroke ago.
    fn browser_lock_indicator(&self) -> Option<String> {
        if self.model.reading.is_some() {
            return Some("zoomed: Cmd+Up/Down pan, Cmd+1 leaves".into());
        }
        // What is typed goes to more than the card with the cursor.
        let along = self.model.typing_along().len();
        if along > 0 {
            return Some(format!("typing to {} cards", along + 1));
        }
        self.model
            .focused()
            .filter(|c| c.locked)
            .and_then(|c| match c.kind {
                CardKind::Browser => Some("locked: browser".into()),
                CardKind::Editor => Some("locked: editor".into()),
                CardKind::Diff => Some("locked: diff".into()),
                _ => None,
            })
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let chrome = &self.chrome;
        let m = &self.model;
        let size = px((m.config.ui.status_bar_size * m.ui_scale) as f32);
        let mut left = format!(
            "{}   {} card{}",
            format_zoom(m.viewport.scale),
            m.card_count(),
            if m.card_count() == 1 { "" } else { "s" }
        );
        if let Some(c) = m.focused() {
            left.push_str(&format!("   {}", m.numbered_label(c)));
        }
        if m.selection.maximized {
            left.push_str("   maximised");
        }
        let pwd = m
            .config
            .ui
            .status_bar_pwd
            .then(|| m.focused())
            .flatten()
            .and_then(|c| {
                infiniterm_core::card_label::status_bar_path(
                    c.kind,
                    &m.label_of(c),
                    &c.cwd,
                    &m.home,
                )
            });
        let pwd_right =
            m.config.ui.status_bar_pwd_side == infiniterm_core::config::StatusBarSide::Right;
        if let Some(p) = pwd.as_deref().filter(|_| !pwd_right) {
            left.push_str(&format!("   {p}"));
        }
        let notice = m.notice.clone().unwrap_or_default();
        // Only while frames are drawn back to back; at rest, nothing
        // (issue #16: a rationed canvas read "6 fps" in the warn colour).
        let rate = m
            .config
            .ui
            .show_fps
            .then(|| self.frame_rate.shown(crate::now_ms()))
            .flatten();
        let right = rate.map(|r| format!("{r:.0} fps")).unwrap_or_default();
        let fps_color = if rate.is_some_and(|r| r < LOW_FPS_THRESHOLD as f64) {
            chrome.warn
        } else {
            chrome.text_faint
        };
        let bar_style = chrome.bar_style(&m.ui_theme.statusbar, chrome.bar_bg);
        div()
            .h(px(self.statusbar_h()))
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .px_2()
            .bg(self.window_fill(bar_style.bg))
            .border_t_1()
            .border_color(bar_style.border.unwrap_or(gpui::transparent_black()))
            .font_family(chrome.typography.family.clone())
            .font_weight(chrome.typography.regular.weight)
            .text_size(size)
            .text_color(chrome.text_muted)
            // A long directory (`ui.statusBarPwd`, #371) is cut with an
            // ellipsis rather than pushed over the notice.
            .child(div().min_w_0().truncate().child(left))
            .child(div().text_color(chrome.text).child(notice))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    // The directory gives way first: it shrinks and is cut,
                    // the build number and the other segments keep their size.
                    .min_w_0()
                    .children(
                        pwd.filter(|_| pwd_right)
                            .map(|p| div().min_w_0().truncate().child(p)),
                    )
                    // Every download in progress, as one readout (#819).
                    .children(
                        self.download_readout
                            .as_ref()
                            .map(|t| div().text_color(chrome.text).child(t.clone())),
                    )
                    .children(
                        self.browser_lock_indicator()
                            .map(|label| div().text_color(chrome.warn).child(label)),
                    )
                    // A settings.json that was not accepted stays said until a
                    // valid one lands: the notice fades, and the app keeps
                    // running on the old settings, so nothing else would tell.
                    .children(m.settings_error.as_ref().map(|e| {
                        div()
                            .text_color(chrome.warn)
                            .child(format!("settings.json not applied: {e}"))
                    }))
                    // A closed card whose agent waits for you, and the key
                    // that brings it back (lifecycle.rs, parked).
                    .children(m.waiting_parked().map(|c| {
                        div().text_color(chrome.warn).child(format!(
                            "{} (closed) is waiting for you: Alt+T",
                            m.numbered_label(c)
                        ))
                    }))
                    // A downloaded update stays said, in the colour that
                    // asks for attention, until the restart installs it;
                    // the notice alone faded before Ekin could read it.
                    // A click is the restart (`app.update.install`).
                    .children(
                        self.updater
                            .as_ref()
                            .and_then(|u| u.staged.as_ref())
                            .map(|s| {
                                div()
                                    .id("update-ready")
                                    .cursor_pointer()
                                    .px_1()
                                    .rounded_sm()
                                    .bg(chrome.warn)
                                    .text_color(chrome.bar_bg)
                                    .child(infiniterm_core::update::update_hint(
                                        &s.version, s.build,
                                    ))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                            this.run_command("app.update.install");
                                            this.perform_effects();
                                            cx.notify();
                                        }),
                                    )
                            }),
                    )
                    // Linux tells rather than installs (`updater.rs`): the
                    // newer build stays said here, and a click says again
                    // the command that installs it.
                    .children(self.updater.as_ref().and_then(|u| u.available).map(
                        |(build, hint)| {
                            div()
                                .id("update-available")
                                .cursor_pointer()
                                .px_1()
                                .rounded_sm()
                                .bg(chrome.warn)
                                .text_color(chrome.bar_bg)
                                .child(format!("Build {build} is out"))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                        this.model.notify(format!("To install it: {hint}"));
                                        this.redraw = true;
                                        cx.notify();
                                    }),
                                )
                        },
                    ))
                    .child(div().text_color(fps_color).child(right))
                    // Which version and build this is, for a bug report from a
                    // friend. Each part has its own hide setting.
                    .children(
                        status_version_text(
                            (!m.config.ui.hide_version).then_some(env!("CARGO_PKG_VERSION")),
                            self.build.filter(|_| !m.config.ui.hide_build_number),
                        )
                        .map(|text| div().text_color(chrome.text_faint).child(text)),
                    ),
            )
    }

    fn render_palette(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The interface multiplier (Cmd+Shift+= / -) reaches the tabs and the panels.
        let ui = self.model.ui_scale as f32;
        let chrome = &self.chrome;
        let Some(source) = self.model.palette.source else {
            return div();
        };
        let (flat, total, heads) = self.palette_rows();
        let index = self.model.palette.index.min(flat.len().saturating_sub(1));
        let start = index
            .saturating_sub(PALETTE_ROWS - 1)
            .min(flat.len().saturating_sub(PALETTE_ROWS));
        let query = self.model.palette.query.clone();
        // What a label may take of a row (#492): the sheet's width less its
        // border and the row's padding, measured in the palette's own font.
        let rem = f32::from(window.rem_size());
        let palette_w = PALETTE_WIDTH_PX * ui;
        let source_hint_is_prose = matches!(
            source,
            infiniterm_core::model::palette_state::Source::Snippets
                | infiniterm_core::model::palette_state::Source::Themes
                | infiniterm_core::model::palette_state::Source::UiThemes
        );
        let body_px = px(chrome.typography.size(OVERLAY_BODY_FONT_PX) * ui);
        let cap_px = px(chrome.typography.size(KEY_CAP_FONT_PX) * ui);
        let mut body_font = gpui::font(chrome.typography.family.clone());
        body_font.weight = chrome.typography.regular.weight;
        let mut cap_font = gpui::font(chrome.typography.family.clone());
        cap_font.weight = chrome.typography.bold.weight;
        let measure = |text: &str, cap: bool| -> f32 {
            let (size, font) = if cap {
                (cap_px, &cap_font)
            } else {
                (body_px, &body_font)
            };
            f32::from(crate::text::shape(window, text, size, font, chrome.text).width)
        };
        let mut list = div().flex().flex_col();
        if flat.is_empty() {
            list = list.child(
                div()
                    .px_3()
                    .py_2()
                    .text_color(chrome.text_faint)
                    .child("nothing matches"),
            );
        }
        for (i, item) in flat.iter().enumerate().skip(start).take(PALETTE_ROWS) {
            if let Some((title, at)) = heads.iter().find(|(_, at)| *at == i) {
                if title.is_empty() {
                    // An untitled heading is a plain rule: the line under
                    // the active theme (#72), no room kept for words.
                    list = list.child(div().mx_3().my_1().h(px(1.)).bg(chrome.bar_border));
                } else {
                    list = list.child(
                        div()
                            .px_3()
                            .pt_2()
                            .pb_1()
                            // A rule above every heading but the first, so the
                            // split is visible before the words are read.
                            .when(*at > 0, |d| {
                                d.border_t_1().border_color(chrome.bar_border).mt_1()
                            })
                            .font_weight(chrome.typography.bold.weight)
                            .text_size(px(chrome.typography.size(PALETTE_SECTION_FONT_PX) * ui))
                            .text_color(chrome.text_faint)
                            .child(title.clone()),
                    );
                }
            }
            let selected = i == index;
            let id = item.item.id.clone();
            // The label gets what the keys (or a snippet's first line) leave
            // of the row, and is cut to it with an ellipsis (#492): a card's
            // label can be a whole sentence.
            let hint_room = match &item.item.hint {
                None => 0.,
                Some(hint) if source_hint_is_prose => {
                    measure(hint, false).min(SNIPPET_HINT_MAX_W_PX * ui)
                }
                Some(hint) => hint
                    .split(' ')
                    .map(|key| measure(key, true) + 2. * KEY_CAP_PAD_X_PX * ui + 0.25 * rem)
                    .sum(),
            };
            let room = (palette_w - 2. - 1.5 * rem - hint_room - 0.5 * rem).max(0.);
            let fitted = fit_label(&item.item.label, &item.matched.matches, room, |t| {
                measure(t, false)
            });
            // A command that cannot run now is listed greyed (#645): still
            // found by the search, so it is clear it exists.
            let greyed = matches!(
                source,
                infiniterm_core::model::palette_state::Source::Commands
            ) && !self.model.command_enabled(&id);
            let mut label = div()
                .flex()
                .gap_0()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .when(greyed, |d| d.text_color(chrome.text_faint));
            for run in highlight(&fitted.text, &fitted.matches) {
                label = label.child(
                    div()
                        .when(run.hit, |d| d.text_color(chrome.sel_bg))
                        .child(run.text),
                );
            }
            let mut row = div()
                .id(gpui::SharedString::from(format!("row-{id}")))
                .flex()
                .items_center()
                .justify_between()
                .px_3()
                .py_1()
                .when(selected, |d| d.bg(chrome.row_selected))
                .cursor_pointer()
                .when(!selected, |d| {
                    d.hover(|s| s.bg(crate::chrome::hover_fill(chrome.row_selected)))
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        this.model.note_use(source, &id);
                        this.model.close_palette(true);
                        this.model.palette_run(source, &id);
                        this.perform_effects();
                        cx.notify();
                    }),
                )
                .child(label);
            if let Some(hint) = &item.item.hint {
                // A hint is a chord, one cap per key, for every source but
                // the snippets, whose hint is the text's first line and
                // reads as prose: faint, one line, cut with an ellipsis.
                // The themes' "active" is a word, not a chord.
                if matches!(
                    source,
                    infiniterm_core::model::palette_state::Source::Snippets
                        | infiniterm_core::model::palette_state::Source::Themes
                        | infiniterm_core::model::palette_state::Source::UiThemes
                ) {
                    row = row.child(
                        div()
                            .max_w(px(SNIPPET_HINT_MAX_W_PX * ui))
                            .truncate()
                            .text_color(chrome.text_faint)
                            .child(hint.clone()),
                    );
                } else {
                    let mut keys = div().flex().gap_1();
                    for key in hint.split(' ') {
                        keys = keys.child(key_cap_box(key, chrome, ui));
                    }
                    row = row.child(keys);
                }
            }
            list = list.child(row);
        }
        let cut = total.saturating_sub(flat.len());
        if cut > 0 {
            // Said out loud: a list that silently stops looks like a list that ended.
            list = list.child(
                div()
                    .px_3()
                    .py_2()
                    .text_color(chrome.text_faint)
                    .child(format!("{cut} more, type to narrow")),
            );
        }
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .justify_center()
            .pt(px(OVERLAY_TOP_PAD_PX * ui))
            // No sheet over the canvas while themes are browsed: the theme is
            // previewed on the cards behind it.
            .bg(if source.dims_canvas() {
                chrome.overlay_backdrop
            } else {
                crate::chrome::with_alpha(chrome.overlay_backdrop, 0.)
            })
            // A click outside the sheet closes it, as Escape does (and puts a
            // previewed theme back); a click on the sheet stays on the sheet.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.model.close_palette(false);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w(px(PALETTE_WIDTH_PX * ui))
                    .h(px(0.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .bg(chrome.overlay_bg)
                            .border_1()
                            .border_color(chrome.overlay_border)
                            .rounded_md()
                            .shadow_lg()
                            .font_family(chrome.typography.family.clone())
                            .font_weight(chrome.typography.regular.weight)
                            .text_size(px(chrome.typography.size(OVERLAY_BODY_FONT_PX) * ui))
                            .text_color(chrome.text)
                            .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                                cx.stop_propagation()
                            })
                            .child(
                                div()
                                    .px_3()
                                    .py_2()
                                    .border_b_1()
                                    .border_color(chrome.control_border)
                                    .text_color(if query.is_empty() {
                                        chrome.text_faint
                                    } else {
                                        chrome.text_bright
                                    })
                                    .when(query.is_empty(), |d| {
                                        d.child(crate::field::Field::empty_with_placeholder(
                                            source.placeholder(),
                                        ))
                                    })
                                    .when(!query.is_empty(), |d| {
                                        d.child(self.query_field.inline_composing(
                                            chrome.sel_bg,
                                            chrome.sel_fg,
                                            self.composing.as_deref(),
                                        ))
                                    }),
                            )
                            .child(list),
                    ),
            )
    }

    /// The dialog's verdict from a button: yes or no, then the answer.
    /// A dialog button pressed, by what it does (a click, or a chord the
    /// dialog takes first: Cmd+D, Cmd+.).
    pub fn prompt_press(&mut self, kind: infiniterm_core::prompt::ButtonKind) {
        if let Some((pending, text)) = self.model.prompt.press(kind) {
            self.model
                .answer(pending, text, |path| std::path::Path::new(path).exists());
        }
        self.perform_effects();
    }

    pub fn prompt_settle(&mut self, yes: bool) {
        let v = self.model.prompt.value.clone();
        let settled = self.model.prompt.settle(yes.then_some(v.as_str()));
        if let Some((pending, text)) = settled {
            self.model
                .answer(pending, text, |path| std::path::Path::new(path).exists());
        }
        self.perform_effects();
    }

    /// One dialog, three shapes: a text prompt (label, field, the two keys
    /// as a caption), a confirm (question, Cancel and the action as
    /// buttons) and an alert (message, OK). Centred, modal in look, and
    /// every button has its key beside it because the keyboard is how the
    /// app is used; the buttons are there so a mouse is not refused.
    /// What the About window says (#90): the icon, the name, the version and
    /// build, who made it and where it lives. The website is a link. A Mac
    /// registered with `ift licence` (#106) also says who it is licensed to;
    /// an unregistered one says nothing, by design: no nag.
    fn about_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        use std::sync::{Arc, OnceLock};
        static ICON: OnceLock<Arc<gpui::Image>> = OnceLock::new();
        let icon = ICON
            .get_or_init(|| {
                Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Png,
                    include_bytes!("../../assets/icon.png").to_vec(),
                ))
            })
            .clone();
        let ui = self.model.ui_scale as f32;
        let chrome = &self.chrome;
        let version = match self.build {
            Some(b) => format!("Version {} (build {b})", env!("CARGO_PKG_VERSION")),
            None => format!("Version {}", env!("CARGO_PKG_VERSION")),
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(ABOUT_GAP_PX * ui))
            .child(gpui::img(icon).size(px(ABOUT_ICON_PX * ui)))
            .child(
                div()
                    .text_color(chrome.text_bright)
                    .font_weight(chrome.typography.bold.weight)
                    .text_size(px(chrome.typography.size(ABOUT_TITLE_FONT_PX) * ui))
                    .child("infiniterm"),
            )
            .child(div().text_color(chrome.text_muted).child(version))
            .child(div().text_color(chrome.text_muted).child("by Ekin Ertac"))
            // shortcut: reads a tiny file each frame the About window is
            // drawn, and frames come on demand, so a handful per opening.
            .children(
                infiniterm_core::licence::read(&infiniterm_core::licence::path()).map(|l| {
                    div()
                        .text_color(chrome.text_muted)
                        .child(infiniterm_core::licence::licensed_to(&l))
                }),
            )
            .child(
                div()
                    .id("about-site")
                    .text_color(chrome.focus_ring)
                    .cursor_pointer()
                    .child(ABOUT_SITE.trim_start_matches("https://"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _: &MouseDownEvent, _, cx| {
                            cx.open_url(ABOUT_SITE);
                        }),
                    ),
            )
    }

    fn render_prompt(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // The interface multiplier (Cmd+Shift+= / -) reaches the tabs and the panels.
        let ui = self.model.ui_scale as f32;
        let chrome = self.chrome.clone();
        let p = &self.model.prompt;
        let is_confirm = p.confirm && !p.alert;
        let is_alert = p.alert;
        let field = self.prompt_field.inline_composing(
            chrome.sel_bg,
            chrome.sel_fg,
            self.composing.as_deref(),
        );
        // The key sits in a translucent cap so it reads on either button:
        // white ink on the dark Cancel, the same on the orange action.
        let key_cap = |label: &str, chrome: &crate::chrome::Chrome| {
            div()
                .px(px(DIALOG_KEY_PAD_PX * ui))
                .rounded_sm()
                .bg(crate::chrome::with_alpha(
                    gpui::black(),
                    DIALOG_KEY_BG_ALPHA,
                ))
                .text_color(chrome.text_bright)
                .font_weight(chrome.typography.bold.weight)
                .text_size(px(chrome.typography.size(KEY_CAP_FONT_PX) * ui))
                .child(label.to_string())
        };
        let button = |label: String, key: &str, primary: bool, chrome: &crate::chrome::Chrome| {
            div()
                .flex()
                .items_center()
                .gap(px(DIALOG_BUTTON_GAP_PX * ui))
                .px(px(DIALOG_BUTTON_PAD_X_PX * ui))
                .py(px(DIALOG_BUTTON_PAD_Y_PX * ui))
                .rounded_md()
                .border_1()
                .border_color(if primary {
                    chrome.sel_bg
                } else {
                    chrome.control_border
                })
                .bg(if primary {
                    chrome.sel_bg
                } else {
                    chrome.control_bg
                })
                .text_color(if primary { chrome.sel_fg } else { chrome.text })
                .child(label)
                // No key, no cap: an empty badge read as a lost shortcut.
                .children((!key.is_empty()).then(|| key_cap(key, chrome)))
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(DIALOG_GAP_PX * ui))
            .p(px(DIALOG_PAD_PX * ui))
            .bg(chrome.overlay_bg)
            .border_1()
            .border_color(chrome.overlay_border)
            .rounded_lg()
            .shadow_lg()
            .font_family(chrome.typography.family.clone())
            .font_weight(chrome.typography.regular.weight)
            .text_size(px(chrome.typography.size(OVERLAY_BODY_FONT_PX) * ui));
        if is_confirm || is_alert {
            // The question, then the buttons: Cancel on the left, the verb on
            // the right in the selection colour, as macOS lays them out.
            body = if p.about {
                body.child(self.about_card(cx))
            } else {
                body.child(div().text_color(chrome.text_bright).child(p.label.clone()))
            };
            let mut row = div()
                .flex()
                .justify_end()
                .gap(px(DIALOG_BUTTON_GAP_PX * ui))
                .pt(px(DIALOG_GAP_PX * ui));
            // Left to right as macOS lays them out (Don't Save, Cancel, the
            // action). The highlighted button wears the focus ring and the
            // `enter` cap, since Enter presses it; the others keep their
            // own keys.
            use infiniterm_core::prompt::ButtonKind;
            for (i, (label, kind)) in p.buttons().into_iter().enumerate() {
                let lit = i == p.choice;
                let key = if lit {
                    "enter"
                } else {
                    match kind {
                        ButtonKind::Cancel => "esc",
                        ButtonKind::Alt => "\u{2318}D",
                        ButtonKind::Primary => "",
                    }
                };
                let mut b = button(label, key, kind == ButtonKind::Primary, &chrome);
                if lit {
                    b = b.border_2().border_color(chrome.focus_ring);
                }
                row = row.child(b.cursor_pointer().hover(|s| s.opacity(0.85)).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        this.prompt_press(kind);
                        cx.notify();
                    }),
                ));
            }
            // About has no buttons (Ekin, 2026-10-04): Enter, Escape or a
            // click outside closes it, and the app menu checks for updates.
            if !p.about {
                body = body.child(row);
            }
        } else {
            body = body
                .child(
                    div()
                        .text_color(chrome.text_muted)
                        .font_weight(chrome.typography.bold.weight)
                        .text_size(px(chrome.typography.size(CAPTION_FONT_PX) * ui))
                        .child(p.label.clone()),
                )
                .child(
                    div()
                        .flex()
                        .px_2()
                        .py_1()
                        // An empty field is still a line tall.
                        .min_h(px(chrome.typography.size(OVERLAY_BODY_FONT_PX)
                            * ui
                            * FIELD_LINE_HEIGHT))
                        .rounded_sm()
                        .bg(chrome.control_bg)
                        .border_1()
                        .border_color(chrome.control_border)
                        .text_color(chrome.text_bright)
                        // The selection is drawn by the field itself now,
                        // only over the selected part.
                        .child(field),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(DIALOG_BUTTON_GAP_PX * ui))
                        .items_center()
                        .text_color(chrome.text_faint)
                        .text_size(px(chrome.typography.size(KEY_CAP_FONT_PX) * ui))
                        .child(key_cap("enter", &chrome))
                        .child("confirm")
                        .child(key_cap("esc", &chrome))
                        .child("cancel"),
                );
        }
        // A dim sheet over the canvas says "answer this first"; a click on
        // it is a cancel, the way a sheet's outside is.
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(PROMPT_TOP_PAD_PX * ui))
            .bg(chrome.overlay_backdrop)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.prompt_settle(false);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w(px(PROMPT_WIDTH_PX * ui))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
                    )
                    .child(body),
            )
    }

    /// The palette's shape and place, on purpose: the two are the same kind
    /// of thing, a searchable list of what the app can do. Taller, because
    /// this one is meant to be read as well as searched.
    fn render_shortcuts(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // The interface multiplier (Cmd+Shift+= / -) reaches the tabs and the panels.
        let ui = self.model.ui_scale as f32;
        let chrome = &self.chrome;
        let labels = self.command_labels();
        let labels_ref: Vec<(&str, &str)> = labels
            .iter()
            .map(|(i, l)| (i.as_str(), l.as_str()))
            .collect();
        let query = self.shortcuts_field.text.clone();
        let sections = filter_shortcuts(
            &shortcut_sections(
                // As this platform shows its chords (`Model::shown_keymap`).
                &self.model.shown_keymap(),
                &labels_ref,
                self.model.modifier_labels(),
            ),
            &query,
        );
        let key_box = |key: &str| key_cap_box(key, chrome, ui);
        let mut row_ix = 0usize;
        let highlighted = self.shortcuts_index;
        let mut list = div()
            .id("shortcuts-list")
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.shortcuts_scroll)
            .max_h(px(SHORTCUTS_LIST_MAX_H_PX * ui))
            .pb_2();
        for s in sections {
            list = list.child(
                div()
                    .px_4()
                    .pt_3()
                    .pb_1()
                    .font_weight(chrome.typography.bold.weight)
                    .text_size(px(chrome.typography.size(CAPTION_FONT_PX) * ui))
                    .text_color(chrome.text_muted)
                    .child(s.title.to_uppercase()),
            );
            for sc in s.shortcuts {
                let mut keys = div().flex().gap_2();
                for chord in sc.chords {
                    let mut k = div().flex().gap_1();
                    for key in chord.split(' ') {
                        k = k.child(key_box(key));
                    }
                    keys = keys.child(k);
                }
                let this_row = row_ix;
                row_ix += 1;
                list = list.child(
                    div()
                        .id(gpui::SharedString::from(format!("sc-{}", sc.id)))
                        .flex()
                        .justify_between()
                        .px_4()
                        .py(px(SHORTCUTS_ROW_PAD_PX * ui))
                        .when(this_row == highlighted, |d| d.bg(chrome.row_selected))
                        .cursor_pointer()
                        .when(this_row != highlighted, |d| {
                            d.hover(|s| s.bg(crate::chrome::hover_fill(chrome.row_selected)))
                        })
                        // A click highlights the row, for Cmd+C (#76).
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                this.shortcuts_index = this_row;
                                cx.notify();
                            }),
                        )
                        // The id beside the label, faint: what keybindings.json
                        // binds, which nothing in the app showed (#74).
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap_2()
                                .child(div().text_color(chrome.text).child(sc.label))
                                .child(div().text_color(chrome.text_faint).child(sc.id)),
                        )
                        .child(keys),
                );
            }
        }
        // Gestures are not commands, so they are filtered here by the same rule.
        let q = query.trim().to_lowercase();
        let gestures: Vec<_> = GESTURES
            .iter()
            .filter(|(keys, label, _)| {
                q.is_empty()
                    || label.to_lowercase().contains(&q)
                    || keys.to_lowercase().contains(&q)
            })
            .collect();
        if !gestures.is_empty() {
            list = list.child(
                div()
                    .px_4()
                    .pt_3()
                    .pb_1()
                    .font_weight(chrome.typography.bold.weight)
                    .text_size(px(chrome.typography.size(CAPTION_FONT_PX) * ui))
                    .text_color(chrome.text_muted)
                    .child("GESTURES"),
            );
            for (keys, label, _) in gestures {
                list = list.child(
                    div()
                        .flex()
                        .justify_between()
                        .px_4()
                        .py(px(SHORTCUTS_ROW_PAD_PX * ui))
                        .child(div().text_color(chrome.text).child(*label))
                        .child(div().text_color(chrome.text_mid).child(*keys)),
                );
            }
        }
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .justify_center()
            .pt(px(OVERLAY_TOP_PAD_PX * ui))
            .bg(chrome.overlay_backdrop)
            // A click outside the sheet closes the panel, as Escape does.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.model.shortcuts_open = false;
                    this.shortcuts_field = crate::field::Field::default();
                    this.shortcuts_index = 0;
                    cx.notify();
                }),
            )
            .child(
                div().w(px(SHORTCUTS_WIDTH_PX * ui)).h(px(0.)).child(
                    div()
                        .flex()
                        .flex_col()
                        .bg(chrome.overlay_bg)
                        .border_1()
                        .border_color(chrome.overlay_border)
                        .rounded_md()
                        .shadow_lg()
                        .font_family(chrome.typography.family.clone())
                        .font_weight(chrome.typography.regular.weight)
                        .text_size(px(chrome.typography.size(OVERLAY_BODY_FONT_PX) * ui))
                        .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                            cx.stop_propagation()
                        })
                        .child(
                            div()
                                .px_4()
                                .py_3()
                                .border_b_1()
                                .border_color(chrome.card_border)
                                .font_weight(chrome.typography.bold.weight)
                                .text_size(px(chrome.typography.size(PANEL_TITLE_FONT_PX) * ui))
                                .text_color(if query.is_empty() {
                                    chrome.text_faint
                                } else {
                                    chrome.text_bright
                                })
                                .when(query.is_empty(), |d| {
                                    d.child(crate::field::Field::empty_with_placeholder(
                                        "Filter shortcuts",
                                    ))
                                })
                                .when(!query.is_empty(), |d| {
                                    d.child(self.shortcuts_field.inline_composing(
                                        chrome.sel_bg,
                                        chrome.sel_fg,
                                        self.composing.as_deref(),
                                    ))
                                }),
                        )
                        .child(list),
                ),
            )
    }
}

/// The status bar's right end: the version and the build, whichever are not
/// hidden (`ui.hideVersion`, `ui.hideBuildNumber`), or nothing when both are.
fn status_version_text(version: Option<&str>, build: Option<u64>) -> Option<String> {
    let parts: Vec<String> = [
        version.map(str::to_string),
        build.map(|b| format!("build {b}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

#[cfg(test)]
mod status_version_tests {
    use super::status_version_text;

    #[test]
    fn the_status_bar_shows_the_version_and_the_build_unless_hidden() {
        assert_eq!(
            status_version_text(Some("0.6.9"), Some(1403)).as_deref(),
            Some("0.6.9 · build 1403")
        );
        assert_eq!(
            status_version_text(None, Some(1403)).as_deref(),
            Some("build 1403")
        );
        assert_eq!(
            status_version_text(Some("0.6.9"), None).as_deref(),
            Some("0.6.9")
        );
        assert_eq!(
            status_version_text(None, None),
            None,
            "both hidden: nothing"
        );
    }
}
