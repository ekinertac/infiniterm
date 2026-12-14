//! The canvas and the app around it: zoom and fit, interface scale, the
//! palette, the shortcuts panel, the settings pair, the theme picker,
//! reload. Port of `commands/canvas.ts`.
use super::palette_state::Source;
use super::{ConfigPair, Effect, Model, WHATS_NEW_FLASH_MS};
use crate::chrome::{clamp_ui_scale, UI_SCALE_STEP};
use crate::config_files::{config_path, ConfigFile};
use crate::grid::Point;
use crate::ift::{open_plan, PathKind};
use crate::saved_layout::CardKind;
use crate::viewport::{bounding_rect, centre_on, viewport_centre, MAX_SCALE, MIN_SCALE};

impl Model {
    /// Keyboard zoom, pinned to the active card at the MIDDLE of the view.
    /// The anchor is deliberately constant: pinning a visible card where it
    /// sat and centring an off-screen one made the same key behave two ways.
    /// Chains from the pending target so a held key ramps evenly.
    /// Moves the view `dx`, `dy` SCREEN pixels (so a press goes as far on screen
    /// at every zoom), animated like any viewport change (#398). A key that
    /// repeats adds its step to where the last one is heading
    /// (`pending_pan`). The focus stays where it is, as with the mouse. A hand
    /// pan ends card zoom (`stop_framing`), as the others do.
    pub fn pan_canvas(&mut self, dx: f64, dy: f64) {
        self.stop_framing();
        let scale = self.viewport.scale.max(MIN_SCALE);
        let from = self.pending_pan.unwrap_or(Point {
            x: self.viewport.x,
            y: self.viewport.y,
        });
        let to = Point {
            x: from.x + dx / scale,
            y: from.y + dy / scale,
        };
        self.pending_pan = Some(to);
        self.effects.push(Effect::AnimatePan { x: to.x, y: to.y });
    }

    pub fn open_whats_new(&mut self) {
        self.whats_new_open = true;
        self.whats_new_flash_until = 0.;
    }

    pub fn close_whats_new(&mut self) {
        self.whats_new_open = false;
    }

    /// A key was typed into the sheet: it flashes, and nothing else happens.
    pub fn flash_whats_new(&mut self) {
        self.whats_new_flash_until = self.now_ms + WHATS_NEW_FLASH_MS;
    }

    /// A frame is due while the sheet flashes and once more when it stops, so
    /// the border goes back to its colour.
    pub fn whats_new_wants_frame(&self, now_ms: f64) -> bool {
        self.whats_new_open && now_ms < self.whats_new_flash_until + 100.
    }

    pub fn whats_new_flashing(&self, now_ms: f64) -> bool {
        self.whats_new_open && now_ms < self.whats_new_flash_until
    }

    pub fn zoom_by(&mut self, factor: f64) {
        let anchor_world = match self.focused() {
            Some(c) => Point {
                x: c.rect.x + c.rect.w / 2.,
                y: c.rect.y + c.rect.h / 2.,
            },
            None => viewport_centre(self.viewport, self.view_size),
        };
        let anchor_screen = Point {
            x: self.view_size.w / 2.,
            y: self.view_size.h / 2.,
        };
        let from = self.pending_scale.unwrap_or(self.viewport.scale);
        let scale = (from * factor).clamp(MIN_SCALE, MAX_SCALE);
        self.effects.push(Effect::AnimateZoom {
            scale,
            anchor_world,
            anchor_screen,
        });
    }

    /// The size of the app's own furniture, independent of canvas zoom.
    /// Announced, because most of what it changes is a border width you are
    /// not looking at directly.
    pub fn set_ui_scale(&mut self, value: f64) {
        self.ui_scale = clamp_ui_scale(value);
        self.dirty_layout = true;
        self.notify(format!("interface {}%", (self.ui_scale * 100.).round()));
    }

    /// The settings window (#745), or the files in a joined window: its
    /// settings are the host's, and the window is out of scope for viewers.
    pub fn open_settings_window(&mut self) {
        if self.read_only && self.snapshot_seen {
            self.open_config_pair(false);
        } else {
            self.effects.push(Effect::OpenSettingsWindow);
        }
    }

    /// The config files open in the app's own editors, as a pair: the
    /// generated defaults on the left, read-only, and your overrides on the
    /// right. A file already open on this workspace is reused. Remembered as
    /// a pair so one close closes both and lands back where you were.
    pub fn open_config_pair(&mut self, keybindings: bool) {
        // In a joined window the settings are the HOST's (#433, #559): its
        // files, opened as editor cards on its paths. Where they are is the
        // host's to say, so the first time the app asks.
        if self.read_only && self.snapshot_seen {
            match self.host_config_dir.clone() {
                Some(dir) => self.open_host_config_pair(&dir, keybindings),
                None => self.effects.push(Effect::AskHostConfig { keybindings }),
            }
            return;
        }
        let (defaults_file, user_file) = if keybindings {
            (ConfigFile::KeybindingsDefault, ConfigFile::Keybindings)
        } else {
            (ConfigFile::SettingsDefault, ConfigFile::Settings)
        };
        let defaults_path = config_path(defaults_file).to_string_lossy().into_owned();
        let user_path = config_path(user_file).to_string_lossy().into_owned();
        self.open_pair(&defaults_path, &user_path);
    }

    /// The ui theme in force as a file in an editor card (Ekin, 2026-12-14:
    /// there was no way to see `my-theme.json`), beside `default.json`, which
    /// lists every key with its default as a comment. The built-in look is
    /// `default.json` alone. A theme is this client's own, so a joined window
    /// opens its own file too, not the host's.
    pub fn open_ui_theme_file(&mut self) {
        let name = if self.ui_theme_name.is_empty() {
            crate::ui_theme::DEFAULT_NAME.to_string()
        } else {
            self.ui_theme_name.clone()
        };
        let path = |n: &str| {
            crate::config_files::ui_theme_path(n).map(|p| p.to_string_lossy().into_owned())
        };
        let (Some(defaults), Some(user)) = (path(crate::ui_theme::DEFAULT_NAME), path(&name))
        else {
            self.notify(format!("\"{name}\" is not a ui theme file name"));
            return;
        };
        if user == defaults {
            let from = self.focused().map(|c| c.id.clone());
            if let Some(id) =
                self.open_in_card(open_plan(&user, PathKind::File, None), from.as_deref())
            {
                self.set_focus(Some(&id));
            }
        } else {
            self.open_pair(&defaults, &user);
        }
    }

    /// The host's config folder is known (the file service's `home`): kept,
    /// and the pair the command asked for opens.
    pub fn host_config_known(&mut self, dir: &str, keybindings: bool) {
        self.host_config_dir = Some(dir.to_string());
        self.open_host_config_pair(dir, keybindings);
    }

    fn open_host_config_pair(&mut self, dir: &str, keybindings: bool) {
        // Joined as text: the host's separator is not this machine's.
        let join = |name: &str| format!("{}/{name}", dir.trim_end_matches('/'));
        let (defaults, user) = if keybindings {
            ("keybindings.default.json", "keybindings.json")
        } else {
            ("settings.default.json", "settings.json")
        };
        self.open_pair(&join(defaults), &join(user));
    }

    /// Opens the defaults file and the user's, side by side, as one pair.
    fn open_pair(&mut self, defaults_path: &str, user_path: &str) {
        let (defaults_path, user_path) = (defaults_path.to_string(), user_path.to_string());
        let from = self.focused().cloned();
        let return_to = from
            .as_ref()
            .filter(|c| c.kind == CardKind::Terminal)
            .map(|c| c.id.clone());
        let open = |m: &mut Model, path: &str, after: Option<&str>| -> Option<String> {
            let existing = m
                .here()
                .into_iter()
                .find(|c| c.kind == CardKind::Editor && c.path.as_deref() == Some(path))
                .map(|c| c.id.clone());
            existing.or_else(|| m.open_in_card(open_plan(path, PathKind::File, None), after))
        };
        let defaults = open(self, &defaults_path, from.as_ref().map(|c| c.id.as_str()));
        let Some(user) = open(
            self,
            &user_path,
            defaults.as_deref().or(from.as_ref().map(|c| c.id.as_str())),
        ) else {
            return;
        };
        if !self.config_pairs.iter().any(|p| p.ids.contains(&user)) {
            let ids = defaults
                .iter()
                .chain(std::iter::once(&user))
                .cloned()
                .collect();
            self.config_pairs.push(ConfigPair { ids, return_to });
        }
        // Your file alone is focused and selected: the defaults card is for
        // reading, and a two-card selection meant deselecting before the
        // file you came for would take a key (#91). Both stay in view, and
        // the pair still closes as one (`config_pairs`).
        self.focus_extended(&user, vec![]);
        let rects: Vec<_> = defaults
            .iter()
            .chain(std::iter::once(&user))
            .filter_map(|id| self.card(id))
            .map(|c| c.rect)
            .collect();
        if let Some(bounds) = bounding_rect(&rects) {
            self.apply_viewport(self.fit_viewport(bounds));
        }
    }

    /// Whether the chips on this card are hidden because the view is filled by
    /// it: the maximised card (`ui.hideLabelWhenMaximised`, #71) or the card
    /// Cmd+1 fitted to the window (`ui.hideLabelWhenFitted`, a ui theme key,
    /// #511), or the only card on its workspace (#548). The status bar names
    /// the focused card either way.
    pub fn card_label_hidden(&self, card_id: &str) -> bool {
        if self.selection.focused_id.as_deref() != Some(card_id) {
            return false;
        }
        let ui = &self.config.ui;
        (ui.hide_label_when_maximised && self.selection.maximized)
            || (ui.hide_label_when_fitted
                && ((self.framing && self.framed_card.as_deref() == Some(card_id))
                    || self.is_only_card_here(card_id)))
    }

    /// The one card on the active workspace (#548): nothing else to tell it
    /// from, so `ui.hideLabelWhenFitted` hides its chips without a Cmd+1.
    fn is_only_card_here(&self, card_id: &str) -> bool {
        matches!(self.here().as_slice(), [c] if c.id == card_id)
    }

    /// Steps through the installed schemes, so trying them is one keystroke.
    pub fn cycle_theme(&mut self, delta: isize) {
        self.effects.push(Effect::RefreshThemes);
        if self.theme_names.is_empty() {
            self.effects.push(Effect::Warn(
                "no .itermcolors files in the themes directory".into(),
            ));
            return;
        }
        let n = self.theme_names.len() as isize;
        let i = self
            .theme_current
            .as_ref()
            .and_then(|c| self.theme_names.iter().position(|n| n == c))
            .map_or(-1, |i| i as isize);
        let next = ((i + delta) % n + n) % n;
        self.effects
            .push(Effect::LoadTheme(self.theme_names[next as usize].clone()));
    }
}

impl Model {
    /// `canvas.tidy` with two or more cards selected (#898): the same packing
    /// for the SELECTED cards only. The block starts at the selection's own
    /// top-left corner and keeps clear of every card that is not selected
    /// (`layout::tidy_units_clear`); the rest of the workspace does not move.
    /// A group or a split cluster moves as a unit only when all of it is
    /// selected; a part of one is tidied as loose cards.
    fn tidy_selection(m: &mut Model) {
        let sel: Vec<crate::model::Card> = m.selected().into_iter().cloned().collect();
        if sel.len() < 2 {
            return;
        }
        let here: Vec<crate::model::Card> = m.here().into_iter().cloned().collect();
        let is_selected = |c: &crate::model::Card| sel.iter().any(|s| s.id == c.id);
        let whole = |same: &dyn Fn(&crate::model::Card) -> bool| {
            here.iter().filter(|c| same(c)).all(is_selected)
        };
        let mut keys: Vec<String> = vec![];
        let mut pad: Vec<f64> = vec![];
        let unit: Vec<usize> = sel
            .iter()
            .map(|c| {
                let (key, p) = match (&c.group_id, &c.soft_group_id) {
                    (Some(g), _) if whole(&|o| o.group_id.as_ref() == Some(g)) => {
                        (format!("g:{g}"), m.group_pad())
                    }
                    (None, Some(s)) if whole(&|o| o.soft_group_id.as_ref() == Some(s)) => {
                        (format!("s:{s}"), 0.)
                    }
                    _ => (format!("c:{}", c.id), 0.),
                };
                match keys.iter().position(|k| *k == key) {
                    Some(u) => u,
                    None => {
                        keys.push(key);
                        pad.push(p);
                        keys.len() - 1
                    }
                }
            })
            .collect();
        // What the block must keep clear of: the cards that are not
        // selected, and the frames of groups none of whose cards are.
        let mut fixed: Vec<crate::grid::Rect> = here
            .iter()
            .filter(|c| !is_selected(c))
            .map(|c| c.rect)
            .collect();
        if let Some(ws) = m.active_workspace.clone() {
            for g in &m.groups {
                if sel
                    .iter()
                    .any(|c| c.group_id.as_deref() == Some(g.id.as_str()))
                {
                    continue;
                }
                if let Some(frame) = m.group_frame(&g.id, &ws) {
                    fixed.push(frame);
                }
            }
        }
        let rects: Vec<_> = sel.iter().map(|c| c.rect).collect();
        let grid = (
            Point {
                x: crate::grid::HALF_CELL,
                y: crate::grid::HALF_CELL,
            },
            m.default_size(),
        );
        let placed = crate::layout::tidy_units_clear(&rects, &unit, &pad, m.gap(), grid, &fixed);
        if placed == rects {
            m.notify("already tidy");
            return;
        }
        m.remember_layout();
        let ids: Vec<String> = sel.iter().map(|c| c.id.clone()).collect();
        m.mark_swap(&ids);
        for (c, rect) in sel.iter().zip(&placed) {
            if let Some(card) = m.card_mut(&c.id) {
                card.rect = *rect;
            }
        }
        m.dirty_layout = true;
        if let Some(bounds) = bounding_rect(&placed) {
            let next = m.fit_viewport(bounds);
            m.apply_viewport(next);
        }
    }
}

pub fn register(r: &mut crate::commands::CommandRegistry<Model>) {
    for (id, label, dx, dy) in [
        ("canvas.pan.left", "Canvas: pan left", -1., 0.),
        ("canvas.pan.right", "Canvas: pan right", 1., 0.),
        ("canvas.pan.up", "Canvas: pan up", 0., -1.),
        ("canvas.pan.down", "Canvas: pan down", 0., 1.),
    ] {
        r.register(id, label, move |m| {
            let step = m.config.ui.pan_step;
            m.pan_canvas(dx * step, dy * step)
        });
    }
    // Centre on the active card if there is one, otherwise hold the point
    // you are already looking at; never reset to the origin.
    r.register("canvas.zoom.actual", "Canvas: actual size (100%)", |m| {
        let point = match m.focused() {
            Some(c) => Point {
                x: c.rect.x + c.rect.w / 2.,
                y: c.rect.y + c.rect.h / 2.,
            },
            None => viewport_centre(m.viewport, m.view_size),
        };
        let next = centre_on(point, 1., m.view_size);
        m.apply_viewport(next);
    });
    r.register("canvas.zoom.in", "Canvas: zoom in", |m| m.zoom_by(1.2));
    r.register("canvas.zoom.out", "Canvas: zoom out", |m| {
        m.zoom_by(1. / 1.2)
    });
    // The selection's SLOT: for one card the card, and for a card that has
    // been split the whole space those halves share. Framing half a slot
    // put the other half off screen, and a split is not somewhere else.
    r.register("canvas.zoom.fitCard", "Canvas: fit the selection", |m| {
        // Cmd+1 on the terminal card the view already frames: reading mode
        // (#313). Pressed again, or Cmd+2, it leaves, through the fit below.
        if m.reading.is_none()
            && m.config.ui.card_zoom > 0.
            && m.framing
            && m.selected().len() == 1
            && m.framed_card.is_some()
            && m.framed_card.as_deref() == m.selection.focused_id.as_deref()
            && m.focused().is_some_and(|c| c.kind == CardKind::Terminal)
        {
            m.read_card();
            return;
        }
        let selected = m.selected();
        let rects: Vec<_> = selected.iter().map(|c| c.rect).collect();
        let groups: Vec<_> = selected.iter().map(|c| c.soft_group_id.clone()).collect();
        if let Some(bounds) = m.slot_bounds(&rects, &groups) {
            m.frame_card(bounds);
        }
    });
    // The cards on THIS canvas: fitting every workspace's cards framed the
    // union of canvases you could not see.
    r.register("canvas.zoom.fitAll", "Canvas: fit all cards", |m| {
        let rects: Vec<_> = m.here().iter().map(|c| c.rect).collect();
        if let Some(bounds) = bounding_rect(&rects) {
            let next = m.fit_viewport(bounds);
            m.apply_viewport(next);
        }
    });
    // Cards dragged about by hand, back into the block new cards fill, in
    // the order you read them now, each keeping its size; then fit all so
    // you see the result. Cmd+Z puts them back.
    // Groups and split clusters move as units, their inside arrangement
    // kept (`layout::tidy_units`); loose cards each on their own.
    // With two or more cards selected it tidies only those (`tidy_selection`).
    r.register("canvas.tidy", "Canvas: tidy the cards into a block", |m| {
        if m.selected().len() >= 2 {
            return Model::tidy_selection(m);
        }
        let here: Vec<crate::model::Card> = m.here().into_iter().cloned().collect();
        if here.len() < 2 {
            return;
        }
        // A card's unit: its group, else its split cluster, else itself.
        let mut keys: Vec<String> = vec![];
        let mut pad: Vec<f64> = vec![];
        let unit: Vec<usize> = here
            .iter()
            .map(|c| {
                let (key, p) = match (&c.group_id, &c.soft_group_id) {
                    (Some(g), _) => (format!("g:{g}"), m.group_pad()),
                    (None, Some(s)) => (format!("s:{s}"), 0.),
                    _ => (format!("c:{}", c.id), 0.),
                };
                match keys.iter().position(|k| *k == key) {
                    Some(u) => u,
                    None => {
                        keys.push(key);
                        pad.push(p);
                        keys.len() - 1
                    }
                }
            })
            .collect();
        let rects: Vec<_> = here.iter().map(|c| c.rect).collect();
        let grid = (
            Point {
                x: crate::grid::HALF_CELL,
                y: crate::grid::HALF_CELL,
            },
            m.default_size(),
        );
        let placed = crate::layout::tidy_units(&rects, &unit, &pad, m.gap(), grid);
        m.remember_layout();
        let ids: Vec<String> = here.iter().map(|c| c.id.clone()).collect();
        m.mark_swap(&ids);
        for (c, rect) in here.iter().zip(placed) {
            if let Some(card) = m.card_mut(&c.id) {
                card.rect = rect;
            }
        }
        m.dirty_layout = true;
        let all: Vec<_> = m.here().iter().map(|c| c.rect).collect();
        if let Some(bounds) = bounding_rect(&all) {
            let next = m.fit_viewport(bounds);
            m.apply_viewport(next);
        }
    });
    // Debug: the cards of this workspace thrown about at random, to have a
    // mess to tidy (`layout::scatter`). They stay near where the top-left of
    // the cards was, sizes kept; Cmd+Z puts them back.
    r.register(
        "canvas.scatter",
        "Debug: scatter the cards over the canvas",
        |m| {
            let here: Vec<crate::model::Card> = m.here().into_iter().cloned().collect();
            if here.len() < 2 {
                return;
            }
            let rects: Vec<_> = here.iter().map(|c| c.rect).collect();
            let Some(bounds) = bounding_rect(&rects) else {
                return;
            };
            let sizes: Vec<_> = rects
                .iter()
                .map(|r| crate::grid::Size { w: r.w, h: r.h })
                .collect();
            // A different mess on every run.
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64);
            let origin = Point {
                x: bounds.x,
                y: bounds.y,
            };
            let placed = crate::layout::scatter(&sizes, origin, m.gap(), seed);
            m.remember_layout();
            let ids: Vec<String> = here.iter().map(|c| c.id.clone()).collect();
            m.mark_swap(&ids);
            for (c, rect) in here.iter().zip(&placed) {
                if let Some(card) = m.card_mut(&c.id) {
                    card.rect = *rect;
                }
            }
            m.dirty_layout = true;
            if let Some(bounds) = bounding_rect(&placed) {
                let next = m.fit_viewport(bounds);
                m.apply_viewport(next);
            }
        },
    );
    // Toggle: the key that opened it is the obvious one to press to dismiss it.
    r.register("app.palette", "Run a command…", |m| {
        if m.palette_open() {
            m.close_palette(false);
        } else {
            m.open_palette(Source::Commands);
        }
    });
    // Our own chord for the emoji panel, through the same physical-key
    // path as every other binding. macOS handles Cmd+Ctrl+Space system-wide
    // too, and a gpui action bound to it as well, and which of the three
    // won depended on the focus state of the moment: it worked sometimes.
    // One owner now.
    r.register("app.emoji", "App: emoji & symbols", |m| {
        m.effects.push(Effect::ShowCharacterPalette);
    });
    r.register("app.about", "App: about infiniterm", |m| {
        m.prompt.about(super::Pending::About);
    });
    r.register("app.shortcuts", "App: keyboard shortcuts", |m| {
        m.shortcuts_open = !m.shortcuts_open
    });
    r.register("ui.scale.up", "App: interface bigger", |m| {
        let v = m.ui_scale + UI_SCALE_STEP;
        m.set_ui_scale(v);
    });
    r.register("ui.scale.down", "App: interface smaller", |m| {
        let v = m.ui_scale - UI_SCALE_STEP;
        m.set_ui_scale(v);
    });
    r.register("ui.scale.reset", "App: interface at 100%", |m| {
        m.set_ui_scale(1.)
    });
    // With `ui.settings` on (the default since #885), Cmd+, opens the
    // settings window (#745). A joined window keeps the files: its settings
    // are the host's, and the window is out of scope for viewers.
    r.register("app.settings", "App: open settings", |m| {
        if m.config.ui.settings {
            m.open_settings_window();
        } else {
            m.open_config_pair(false);
        }
    });
    // The window stays one command away with `ui.settings` off, as the file
    // does with it on (#885).
    r.register("app.settings.window", "App: open settings window", |m| {
        m.open_settings_window()
    });
    // The file stays one command away whichever way Cmd+, goes, so the
    // window never hides it (and nothing is mouse-only).
    r.register(
        "app.settings.file",
        "App: open settings.json, beside the defaults",
        |m| m.open_config_pair(false),
    );
    r.register(
        "uitheme.file",
        "UI theme: open the file, beside the defaults",
        |m| m.open_ui_theme_file(),
    );
    r.register("help.docs", "Help: open the docs", |m| {
        let from = m.focused().map(|c| c.id.clone());
        if let Some(id) = m.open_docs(from.as_deref()) {
            m.set_focus(Some(&id));
        }
    });
    r.register("help.welcome", "Help: open the welcome card", |m| {
        let from = m.focused().map(|c| c.id.clone());
        if let Some(id) = m.open_welcome(from.as_deref()) {
            m.set_focus(Some(&id));
        }
    });
    // The overlay the first launch after an update shows, reachable any time
    // (#402). Esc or its X closes it; a key typed into it flashes it.
    r.register("help.whatsNew", "Help: show what's new", |m| {
        m.open_whats_new()
    });
    r.register("help.changelog", "Help: open the changelog", |m| {
        let from = m.focused().map(|c| c.id.clone());
        if let Some(id) = m.open_changelog(from.as_deref()) {
            m.set_focus(Some(&id));
        }
    });
    r.register(
        "app.keybindings",
        "App: open keybindings, beside the defaults",
        |m| m.open_config_pair(true),
    );
    // The theme picker: the reason the palette exists. The theme in force is
    // captured HERE, before any preview runs, so cancel can put it back.
    r.register("theme.pick", "Theme: switch…", |m| {
        m.theme_before_preview = m.theme_current.clone();
        m.effects.push(Effect::RefreshThemes);
        m.open_palette(Source::Themes);
    });
    // The ui themes (#511): how the app looks, not the terminal colours.
    r.register("uitheme.pick", "UI theme: switch…", |m| {
        m.ui_theme_before_preview = Some(m.ui_theme_name.clone());
        m.effects.push(Effect::RefreshUiThemes);
        m.open_palette(Source::UiThemes);
    });
    r.register("theme.next", "Theme: next", |m| m.cycle_theme(1));
    r.register("theme.prev", "Theme: previous", |m| m.cycle_theme(-1));
    // Updates (update.rs, updater.rs): a check now, reported either way,
    // and the install, which is a restart through the swap. A restart
    // installs a staged update too; this is the name to find it by.
    r.register("app.update.check", "App: check for updates", |m| {
        m.effects.push(Effect::CheckForUpdate)
    });
    r.register(
        "app.update.install",
        "App: install the downloaded update and restart",
        |m| m.effects.push(Effect::InstallUpdate),
    );
    // The label says "keycast" because that is the word typed into the
    // palette to find it; "show pressed shortcuts" alone matched nothing
    // Ekin tried.
    r.register("app.fullscreen", "App: toggle full screen", |m| {
        m.effects.push(Effect::ToggleFullScreen)
    });
    r.register(
        "app.keycast",
        "App: keycast, show pressed shortcuts on screen",
        |m| m.effects.push(Effect::ToggleKeycast),
    );
    // A reload kills every shell and its chord is a reflex from browsers; it
    // Deliberately a four-key chord. It ends every process in every card,
    // and a restart you did not mean to ask for is expensive in a way that
    // no other binding here is.
    r.register("app.restart", "App: restart", |m| {
        // Under the daemon backend quitting DETACHES, so the shells and
        // anything running in them are still there afterwards and the cards
        // adopt them again. Under a local pty the same keystroke means
        // "kill everything I have open", which is not a thing to do on a
        // chord: say so instead of doing it.
        // What the shells ACTUALLY do, not what the setting names: on
        // Windows the daemon falls back to local shells, so asking for it
        // there must not unlock a restart. See `backend::detaches_on_quit`.
        if !crate::backend::detaches_on_quit(m.config.terminal.backend) {
            m.notify("restart needs terminal.backend \"daemon\"; on pty it would kill every shell");
            return;
        }
        m.effects.push(Effect::Restart);
    });

    // exists only while the app is being developed.
    r.register(
        "app.reload",
        "App: reload the interface (development builds only)",
        |m| {
            if !m.dev_build {
                m.notify("reload is a development command; quit and reopen instead");
                return;
            }
            m.effects.push(Effect::KillAllPanes);
            m.effects.push(Effect::Reload);
        },
    );
}
