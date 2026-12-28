//! gpui events into model calls. Port of the input halves of `Canvas.svelte`
//! and `CardFrame.svelte` and the key handler of `App.svelte`.
//!
//! The rules, unchanged: Cmd owns every app binding and every canvas
//! gesture (Cmd+scroll zooms, Cmd+Alt+scroll moves the focus, Cmd+Shift and a
//! sideways scroll switches workspace, Cmd+drag or middle-drag pans); a bare scroll
//! and a bare drag belong to the card under the cursor. A Cmd+left press is
//! PENDING and becomes a pan only after `DRAG_SLOP`, so a Cmd+click still
//! reaches the card as a click. A card's TOP edge moves it, every other edge
//! and corner resizes it, the body belongs to the card. Shift+click extends
//! the selection and never reaches the body. A press that misses every card
//! deselects. A bare key reaches the app only through `handle_bare_key`.
use crate::{now_ms, AppView, Gesture, GestureKind, Pan, DRAG_SLOP, EDGE_HIT};
use gpui::{
    KeyDownEvent, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ScrollDelta, ScrollWheelEvent, TouchPhase,
};
use infiniterm_core::grid::{snap, Point, Rect};
use infiniterm_core::keymap::{chord_for, KeyPress};
use infiniterm_core::model::focus_cmd::BareKey;
use infiniterm_core::model::register::{handle_chord, resolve_chord};
use infiniterm_core::momentum::{velocity_from, Sample, VELOCITY_SAMPLE_MS};
use infiniterm_core::pan_mode::{starts_card_gesture, starts_pan};
use infiniterm_core::resize::{apply_resize, Edge};
use infiniterm_core::viewport::{anchored_viewport, world_pos_of, MAX_SCALE, MIN_SCALE};

/// What is under a screen point, in hit order: handles before bodies,
/// corners before edges.
pub enum Hit {
    CardEdge {
        id: String,
        edge: Option<Edge>,
    },
    /// `local` is under the card header, if the card wears one.
    CardBody {
        id: String,
        local: Point,
    },
    /// A button of the card header (`card.header`).
    HeaderButton {
        id: String,
        button: infiniterm_core::card_header::HeaderButton,
    },
    GroupTab(String),
    Nothing,
}

impl AppView {
    /// Screen coordinates are the content area's: the title bar is above.
    pub(crate) fn to_content(&self, position: gpui::Point<gpui::Pixels>) -> Point {
        Point {
            x: f32::from(position.x) as f64,
            y: f32::from(position.y) as f64 - self.titlebar_h() as f64,
        }
    }

    /// World units the card header takes from the top of this card.
    fn header_inset_of(&self, id: &str) -> f64 {
        self.model.card(id).map_or(0., |c| {
            infiniterm_core::card_header::inset(self.model.ui_theme.card.header_on(), c.kind)
        })
    }

    /// The header button under a card-local point, if the card has a header.
    fn header_button_at(
        &self,
        card: &infiniterm_core::model::Card,
        local: Point,
    ) -> Option<infiniterm_core::card_header::HeaderButton> {
        let inset =
            infiniterm_core::card_header::inset(self.model.ui_theme.card.header_on(), card.kind);
        if inset <= 0. {
            return None;
        }
        infiniterm_core::card_header::button_at(
            card.rect.w,
            self.model
                .ui_theme
                .card
                .buttons_for(self.model.selection.focused_id.as_deref() == Some(&card.id)),
            local.x,
            local.y,
        )
    }

    /// A card-local point as the header and the body see it: in the header it
    /// moves the card (its buttons are `Hit::HeaderButton`, found first), below
    /// it the point is the body's, shifted up by the header's height.
    fn under_header(&self, id: String, local: Point, width: f64) -> Hit {
        let inset = self.header_inset_of(&id);
        if infiniterm_core::card_header::in_header(inset, local.y) {
            let focused = self.model.selection.focused_id.as_deref() == Some(id.as_str());
            let button = self.model.card(&id).and_then(|_| {
                infiniterm_core::card_header::button_at(
                    width,
                    self.model.ui_theme.card.buttons_for(focused),
                    local.x,
                    local.y,
                )
            });
            return match button {
                Some(button) => Hit::HeaderButton { id, button },
                None => Hit::CardEdge { id, edge: None },
            };
        }
        Hit::CardBody {
            id,
            local: Point {
                x: local.x,
                y: local.y - inset,
            },
        }
    }

    pub fn hit(&self, screen: Point) -> Hit {
        // A maximised card is painted over the whole content area at scale
        // 1 (paint.rs), so every point is its body in screen coordinates.
        // Without this a click "missed every card", cleared the focus and
        // took the maximise with it.
        if let Some(id) = self.maximized_id() {
            return self.under_header(id, screen, self.model.view_size.w);
        }
        // The label chip first, as the frame it is: painted over the body,
        // last painted wins.
        if let Some((id, _)) = self.label_hits.iter().rev().find(|(_, r)| {
            screen.x >= r.x && screen.x <= r.x + r.w && screen.y >= r.y && screen.y <= r.y + r.h
        }) {
            return Hit::CardEdge {
                id: id.clone(),
                edge: None,
            };
        }
        let vp = self.model.viewport;
        let world = world_pos_of(screen, vp);
        let band = EDGE_HIT / vp.scale;
        let ws = self.model.active_workspace.clone().unwrap_or_default();
        // Later cards paint over earlier ones, so the last hit wins.
        for c in self
            .model
            .cards
            .iter()
            .rev()
            .filter(|c| c.workspace_id == ws)
        {
            let r = c.rect;
            let inside = |pad: f64| {
                world.x >= r.x - pad
                    && world.x < r.x + r.w + pad
                    && world.y >= r.y - pad
                    && world.y < r.y + r.h + pad
            };
            if !inside(band / 2.) {
                continue;
            }
            if std::env::var_os("INFINITERM_KEYLOG").is_some() {
                eprintln!("[hit] screen={screen:?} world={world:?} r={r:?} band={band} vp={vp:?}");
            }
            // A header button wins over the frame band it overlaps at the
            // card's top edge.
            let local = Point {
                x: world.x - r.x,
                y: world.y - r.y,
            };
            if let Some(button) = self.header_button_at(c, local) {
                return Hit::HeaderButton {
                    id: c.id.clone(),
                    button,
                };
            }
            let n = world.y < r.y + band;
            let s = world.y > r.y + r.h - band;
            let w = world.x < r.x + band;
            let e = world.x > r.x + r.w - band;
            let edge = match (n, s, w, e) {
                (true, _, true, _) => Some(Edge::Nw),
                (true, _, _, true) => Some(Edge::Ne),
                (_, true, true, _) => Some(Edge::Sw),
                (_, true, _, true) => Some(Edge::Se),
                (true, ..) => None, // the top edge moves
                (_, true, ..) => Some(Edge::S),
                (_, _, true, _) => Some(Edge::W),
                (_, _, _, true) => Some(Edge::E),
                _ => return self.under_header(c.id.clone(), local, r.w),
            };
            return Hit::CardEdge {
                id: c.id.clone(),
                edge,
            };
        }
        // A group's name tab, above its frame's top-left corner.
        let tab_h = self.model.config.ui.group_label_size * 1.6 / vp.scale;
        for g in &self.model.groups {
            if let Some(f) = self.model.group_frame(&g.id, &ws) {
                if world.x >= f.x
                    && world.x < f.x + f.w.min(300. / vp.scale)
                    && world.y < f.y
                    && world.y >= f.y - tab_h
                {
                    return Hit::GroupTab(g.id.clone());
                }
            }
        }
        Hit::Nothing
    }

    /// `Model::sync_platform_keys`, saying once what the new keymap could
    /// not map. Before keys are read and before chords are drawn.
    pub fn sync_platform_keys(&mut self) {
        if !self.model.uses_platform_keys() {
            return;
        }
        let problems = self.model.sync_platform_keys();
        if !problems.is_empty() {
            self.model
                .notify(format!("keybindings: {}", problems.join("; ")));
        }
    }

    /// `keycode::roles` with this instance's setting, for the four MOUSE
    /// entry points below. Keys go through `platform_keystroke`.
    pub fn modifier_roles(&self, m: gpui::Modifiers) -> gpui::Modifiers {
        crate::keycode::roles(m, self.model.config.keyboard.command_modifier)
    }

    /// A key-down off the Mac, as the Mac chord it stands for
    /// (`platform_keys.rs`): the physical chord, built the way the keymap
    /// builds every chord (physical key, real Shift), looked up in the
    /// two-way table for the active keymap; an event the table does not
    /// name (a plain Ctrl+letter on its way to a terminal) is left as it
    /// is. When the Mac chord's Shift or key differs from what was pressed,
    /// the physical record is dropped for this event so the chord is built
    /// from the rewritten keystroke. The Mac and `super` are untouched.
    pub fn platform_keystroke(&mut self, k: &Keystroke) -> Keystroke {
        use infiniterm_core::platform_keys::KeyContext;
        let ctx = match self.model.focused() {
            Some(c)
                if c.locked
                    && matches!(
                        c.kind,
                        infiniterm_core::saved_layout::CardKind::Editor
                            | infiniterm_core::saved_layout::CardKind::Browser
                    ) =>
            {
                KeyContext::CardOwnsKeys
            }
            _ => KeyContext::Canvas,
        };
        self.platform_keystroke_in(k, ctx)
    }

    /// `platform_keystroke` with the context given: a card in a window of
    /// its own (`own_window.rs`) is a terminal whatever the canvas has
    /// focused.
    pub fn platform_keystroke_in(
        &mut self,
        k: &Keystroke,
        ctx: infiniterm_core::platform_keys::KeyContext,
    ) -> Keystroke {
        // AltGr typing (Windows) arrives as Ctrl+Alt: take that off before a
        // chord is built or a key reaches a terminal, so `@` typed with
        // AltGr+Q is a plain key and no Ctrl+Alt row can fire on it.
        let k = &crate::keycode::without_altgr(k);
        if !self.model.uses_platform_keys() {
            return k.clone();
        }
        // The table follows the keymap: rebuilt when it changed, and what
        // it could not map is said once.
        self.sync_platform_keys();
        let m = &k.modifiers;
        let code = crate::keycode::last_code();
        let physical = chord_for(&KeyPress {
            key: &k.key,
            code,
            cmd: m.platform,
            ctrl: m.control,
            alt: m.alt,
            shift: if code.is_some() {
                crate::keycode::last_shift()
            } else {
                m.shift
            },
        });
        let Some(mac) = self.model.platform_keys.mac(&physical, ctx) else {
            return k.clone();
        };
        if std::env::var_os("INFINITERM_KEYLOG").is_some() {
            eprintln!("[platform] {physical} -> {mac}");
        }
        let parts: Vec<&str> = mac.split('+').collect();
        let mods = &parts[..parts.len() - 1];
        let has = |name: &str| mods.contains(&name);
        // Shift or the key changed: the physical record would put them back,
        // and so would gpui's key (see `rewritten_key`). Both go.
        let new_key = infiniterm_core::platform_keys::rewritten_key(&physical, &mac);
        if new_key.is_some() {
            crate::keycode::forget_last();
        }
        Keystroke {
            modifiers: gpui::Modifiers {
                platform: has("cmd"),
                control: has("ctrl"),
                alt: has("alt"),
                shift: has("shift"),
                function: m.function,
            },
            key: new_key.map_or_else(|| k.key.clone(), str::to_string),
            // A chord the app takes types nothing.
            key_char: None,
        }
    }

    pub fn mouse_down(&mut self, e: &MouseDownEvent) {
        // The roles, not the raw keys: see `keycode::roles`. Done at each
        // of this file's five entry points, which is every way a modifier
        // reaches the app, so nothing downstream needs to know.
        let e = &MouseDownEvent {
            modifiers: self.modifier_roles(e.modifiers),
            ..e.clone()
        };
        let p = self.to_content(e.position);
        self.mouse = p;
        let button = match e.button {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            // Never pans (`starts_pan` only fires for 0 and 1): a right
            // click still needs the hit test below, to reach the browser
            // card and let the web view's menu open.
            MouseButton::Right => 2,
            _ => return,
        };
        if infiniterm_core::pan_mode::chord_fits_all(button, self.left_on_canvas) {
            self.note_use("mouse.fitAll.chord");
            self.run_command("canvas.zoom.fitAll");
            self.perform_effects();
            return;
        }
        if starts_pan(button, e.modifiers.platform) {
            // Grabbing the canvas mid-glide must stop it dead.
            self.animator.cancel();
            self.pan = Some(if button == 1 {
                Pan::Dragging(p)
            } else {
                Pan::Pending(p)
            });
            if button == 1 {
                self.middle_press = Some(p);
                self.begin_pan(p);
            }
            return;
        }
        // A right-click on one of several selected cards keeps the selection:
        // the menu opens over it and acts on all of it (#346).
        if button == 2 {
            if let Hit::CardBody { id, .. } | Hit::CardEdge { id, .. } = self.hit(p) {
                if self.model.in_multi_selection(&id) {
                    return;
                }
            }
        }
        match self.hit(p) {
            Hit::Nothing => {
                // A double-click on bare canvas fits everything, Cmd+2 for
                // the mouse, the way a double-click on a frame is Cmd+1.
                if e.click_count >= 2 {
                    self.note_use("mouse.fitAll.doubleclick");
                    self.run_command("canvas.zoom.fitAll");
                    self.perform_effects();
                    return;
                }
                // A left press that missed every card deselects, and a drag
                // from it draws the selection rectangle. With Shift the
                // rectangle is a new terminal card instead (2026-12-29; it
                // used to add to the selection, which Cmd+click still does).
                // It does not pan: Cmd+drag and the middle button do.
                if button == 0 {
                    self.left_on_canvas = true;
                    let at = world_pos_of(p, self.model.viewport);
                    self.marquee = Some(crate::Marquee {
                        start: p,
                        from: at,
                        to: at,
                        kept: None,
                        create: e.modifiers.shift,
                        before: (
                            self.model.selection.focused_id.clone(),
                            self.model.selection.extra.clone(),
                        ),
                        active: false,
                    });
                }
                if !(button == 0 && e.modifiers.shift) {
                    self.model.set_focus(None);
                }
                self.model.selection.phantom = None;
                self.animator.cancel();
            }
            Hit::GroupTab(group) => {
                let first = self
                    .model
                    .cards
                    .iter()
                    .find(|c| c.group_id.as_deref() == Some(&group))
                    .map(|c| c.id.clone());
                let Some(first) = first else { return };
                self.model.set_focus(Some(&first));
                if !starts_card_gesture(button) {
                    return;
                }
                let start_rects = self
                    .model
                    .cards
                    .iter()
                    .filter(|c| c.group_id.as_deref() == Some(&group))
                    .map(|c| (c.id.clone(), c.rect))
                    .collect();
                let start_rect = self.model.card(&first).map(|c| c.rect).unwrap_or_default();
                self.gesture = Some(Gesture {
                    card: first,
                    kind: GestureKind::MoveGroup(group),
                    start_px: p,
                    start_rect,
                    start_rects,
                    ghost: None,
                });
            }
            Hit::HeaderButton { id, button: which } => {
                // A left click only; the button acts on the card it sits on,
                // so that card is focused first, the way the frame's click
                // does, and the command is the registered one the palette
                // and the keymap reach too.
                if button == 0 {
                    self.model.set_focus(Some(&id));
                    self.note_use("mouse.cardHeader");
                    self.run_command(which.command());
                    self.perform_effects();
                }
            }
            Hit::CardEdge { id, edge } => {
                // Shift+click on the frame or the label chip, the parts of a
                // card that are always ours: the body's rule, and before
                // 2026-09-28 a plain focus here, so a Shift+click aimed at
                // the label (the obvious place zoomed out) selected nothing.
                if e.modifiers.shift && button == 0 {
                    self.model.extend_to(&id);
                    self.perform_effects();
                    return;
                }
                // A press on the frame or label of a card in a selection of
                // several moves them all; focusing it here would have
                // dropped the selection before the drag began (Ekin: a
                // rectangle selection could not be moved).
                let selected = self.model.selected_ids();
                if edge.is_none()
                    && button == 0
                    && e.click_count < 2
                    && selected.len() > 1
                    && selected.contains(&id)
                {
                    let start_rects: Vec<(String, Rect)> = selected
                        .iter()
                        .filter_map(|s| self.model.card(s).map(|c| (s.clone(), c.rect)))
                        .collect();
                    let start_rect = self.model.card(&id).map(|c| c.rect).unwrap_or_default();
                    self.gesture = Some(Gesture {
                        card: id,
                        kind: GestureKind::MoveSelection,
                        start_px: p,
                        start_rect,
                        start_rects,
                        ghost: None,
                    });
                    return;
                }
                self.model.set_focus(Some(&id));
                // A right press only focuses: its menu takes the mouse-up, so a
                // gesture started here would never end (#412).
                if !starts_card_gesture(button) {
                    return;
                }
                // A double-click on the frame fits the card, which is Cmd+1
                // for the mouse. The frame and not the body: a double-click
                // in the body belongs to the program (a word selection in a
                // terminal), and the frame is the one part of a card that
                // is ours and never the program's.
                if e.click_count >= 2 {
                    self.note_use("mouse.fitCard.doubleclick");
                    self.run_command("canvas.zoom.fitCard");
                    self.perform_effects();
                    return;
                }
                let start_rect = self.model.card(&id).map(|c| c.rect).unwrap_or_default();
                let kind = match edge {
                    None => GestureKind::Move,
                    Some(edge) => GestureKind::Resize(edge),
                };
                if std::env::var_os("INFINITERM_KEYLOG").is_some() {
                    eprintln!("[gesture] down edge={edge:?} start_rect={start_rect:?}");
                }
                self.gesture = Some(Gesture {
                    card: id,
                    kind,
                    start_px: p,
                    start_rect,
                    start_rects: vec![],
                    ghost: None,
                });
            }
            Hit::CardBody { id, local } => {
                let already = self.model.selection.focused_id.as_deref() == Some(&id);
                // Shift+click on ANOTHER card adds it to the card selection
                // (the text-field rule). On the focused card it reaches the
                // body, where Shift+click extends the TEXT selection, the
                // same rule one level down; a text selection can only live
                // in the focused card, so the two never compete.
                if e.modifiers.shift && !already {
                    self.model.extend_to(&id);
                } else {
                    if !already {
                        self.model.set_focus(Some(&id));
                        // Revealed on the RELEASE, if the press turns out to
                        // have been a click: a card clipped by the window's
                        // edge came into focus and stayed clipped, and Cmd+1
                        // was the only way to see all of it. Not on the
                        // press, or a drag to select text would have the
                        // card slide under the pointer as it went.
                        self.reveal_on_release = Some(p);
                    }
                    // As bars there is no word to select: the double-click
                    // zooms in on the card, not into the program.
                    if infiniterm_core::pan_mode::double_click_fits(
                        e.click_count,
                        self.live_body(&id).is_some_and(|b| b.draws_bars()),
                    ) {
                        self.note_use("mouse.fitCard.barsdoubleclick");
                        self.model.set_focus(Some(&id));
                        self.run_command("canvas.zoom.fitCard");
                        self.perform_effects();
                        return;
                    }
                    let (action, captures) = match self.live_body(&id) {
                        Some(body) => (
                            body.mouse_down(local, e.button, &e.modifiers, e.click_count),
                            body.captures_drag(),
                        ),
                        None => (crate::body::BodyAction::None, false),
                    };
                    if captures {
                        self.body_drag = Some(id.clone());
                    }
                    self.body_action(&id, action);
                }
            }
        }
        self.perform_effects();
    }

    fn begin_pan(&mut self, p: Point) {
        self.pan = Some(Pan::Dragging(p));
        self.samples = vec![Sample {
            x: p.x,
            y: p.y,
            t: now_ms(),
        }];
        self.model.stop_framing();
    }

    pub fn mouse_move(&mut self, e: &MouseMoveEvent) {
        let e = &MouseMoveEvent {
            modifiers: self.modifier_roles(e.modifiers),
            ..e.clone()
        };
        let p = self.to_content(e.position);
        self.mouse = p;
        if let Some(mq) = self.marquee.as_mut() {
            // The button came up outside the window: nothing to finish.
            if e.pressed_button != Some(MouseButton::Left) {
                self.marquee = None;
                return;
            }
            if !mq.active && (p.x - mq.start.x).hypot(p.y - mq.start.y) >= DRAG_SLOP {
                mq.active = true;
            }
            if mq.active {
                mq.to = world_pos_of(p, self.model.viewport);
                if !mq.create {
                    let (rect, from, kept) = (mq.rect(), mq.from, mq.kept.clone());
                    self.model.marquee_select(rect, from, kept.as_deref());
                }
                self.redraw = true;
            }
            return;
        }
        match self.pan {
            Some(Pan::Pending(start)) => {
                if (p.x - start.x).hypot(p.y - start.y) >= DRAG_SLOP {
                    self.begin_pan(start);
                    self.drag_pan(p);
                }
                return;
            }
            Some(Pan::Dragging(_)) => {
                self.drag_pan(p);
                return;
            }
            None => {}
        }
        if let Some(g) = &self.gesture {
            if std::env::var_os("INFINITERM_KEYLOG").is_some() {
                eprintln!(
                    "[gesture] move p={:?} start={:?} scale={}",
                    p, g.start_px, self.model.viewport.scale
                );
            }
            // A card drag over a workspace tab is a drop target (#667); a
            // resize never is. Lit by the title bar, and the ghost goes away
            // while it is: this is not a canvas drop.
            let over = if matches!(g.kind, GestureKind::Resize(_)) {
                None
            } else {
                crate::tab_drop::tab_under(
                    &self.tab_bounds.borrow(),
                    e.position,
                    self.model.active_workspace.as_deref(),
                )
            };
            if over != self.drop_tab {
                self.drop_tab = over;
                self.redraw = true;
            }
            // Screen delta / scale = world delta, snapped so the card steps
            // from grid line to grid line while you drag.
            let scale = self.model.viewport.scale;
            let dx = snap((p.x - g.start_px.x) / scale);
            let dy = snap((p.y - g.start_px.y) / scale);
            let card = g.card.clone();
            match &g.kind {
                // The ghost follows, snapped to the slots around it; the
                // card waits for the drop.
                GestureKind::Move => {
                    let free = Rect {
                        x: g.start_rect.x + dx,
                        y: g.start_rect.y + dy,
                        ..g.start_rect
                    };
                    let r = self.model.snap_ghost(&card, free);
                    if std::env::var_os("INFINITERM_KEYLOG").is_some() {
                        eprintln!("[gesture] ghost now {r:?} (dx {dx} dy {dy})");
                    }
                    if let Some(g) = self.gesture.as_mut() {
                        g.ghost = Some(r);
                    }
                    self.redraw = true;
                }
                GestureKind::Resize(edge) => {
                    let r = apply_resize(g.start_rect, *edge, dx, dy);
                    if let Some(c) = self.model.card_mut(&card) {
                        c.rect = r;
                    }
                }
                GestureKind::MoveGroup(_) | GestureKind::MoveSelection => {
                    let moves: Vec<(String, Rect)> = g
                        .start_rects
                        .iter()
                        .map(|(id, r)| {
                            (
                                id.clone(),
                                Rect {
                                    x: r.x + dx,
                                    y: r.y + dy,
                                    ..*r
                                },
                            )
                        })
                        .collect();
                    for (id, r) in moves {
                        if let Some(c) = self.model.card_mut(&id) {
                            c.rect = r;
                        }
                    }
                }
            }
            self.model.dirty_layout = true;
            return;
        }
        // A selection or a program's drag follows the pointer past the card.
        if let Some(id) = self.body_drag.clone() {
            if let Some(local) = self.local_in(&id, p) {
                if let Some(body) = self.live_body(&id) {
                    body.mouse_move(local, &e.modifiers);
                }
            }
            return;
        }
        // The frame band under the pointer, for the cursor and the
        // highlight. Only while nothing is being dragged.
        let edge = match self.hit(p) {
            Hit::CardEdge { id, edge } => Some((id, edge)),
            _ => None,
        };
        if self.hover_edge != edge {
            self.hover_edge = edge;
            self.redraw = true;
        }
        let hit_id = if let Hit::CardBody { id, local } = self.hit(p) {
            if let Some(body) = self.live_body(&id) {
                body.mouse_move(local, &e.modifiers);
            }
            Some(id)
        } else {
            None
        };
        // A body that cares about hover (the browser) needs telling when the
        // pointer moves off it, the way a real mouseout would.
        if self.hover_body != hit_id {
            if let Some(left) = self.hover_body.take().and_then(|id| self.live_body(&id)) {
                left.mouse_leave();
            }
            self.hover_body = hit_id;
        }
    }

    /// `screen` as card pixels of `id`, wherever the pointer is.
    /// The focused card while `card.maximize.toggle` is on.
    fn maximized_id(&self) -> Option<String> {
        self.model
            .selection
            .maximized
            .then(|| self.model.selection.focused_id.clone())
            .flatten()
    }

    /// A screen point in the card's BODY: under the header, if it has one.
    fn local_in(&self, id: &str, screen: Point) -> Option<Point> {
        let inset = self.header_inset_of(id);
        if self.maximized_id().as_deref() == Some(id) {
            return Some(Point {
                x: screen.x,
                y: screen.y - inset,
            });
        }
        let r = self.model.card(id)?.rect;
        let world = world_pos_of(screen, self.model.viewport);
        Some(Point {
            x: world.x - r.x,
            y: world.y - r.y - inset,
        })
    }

    fn drag_pan(&mut self, p: Point) {
        let Some(Pan::Dragging(last)) = self.pan else {
            return;
        };
        let scale = self.model.viewport.scale;
        // Divide by scale so the content tracks the cursor exactly at any zoom.
        self.model.viewport.x -= (p.x - last.x) / scale;
        self.model.viewport.y -= (p.y - last.y) / scale;
        self.model.stop_framing();
        self.model.dirty_layout = true;
        self.pan = Some(Pan::Dragging(p));
        let t = now_ms();
        self.samples.push(Sample { x: p.x, y: p.y, t });
        // A little more than the measurement window, so the filter has
        // something to discard without the list growing for the drag.
        let cutoff = t - VELOCITY_SAMPLE_MS * 3.;
        while self.samples.len() > 2 && self.samples[0].t < cutoff {
            self.samples.remove(0);
        }
    }

    /// A whole click, press and release, delivered to a page.
    fn click_page(&mut self, id: &str, local: Point, e: &MouseUpEvent) {
        let Some(body) = self.live_body(id) else {
            return;
        };
        let action = body.mouse_down(local, e.button, &e.modifiers, 1);
        body.mouse_up(local, e.button, &e.modifiers);
        self.body_action(id, action);
        self.perform_effects();
    }

    pub fn mouse_up(&mut self, e: &MouseUpEvent) {
        let e = &MouseUpEvent {
            modifiers: self.modifier_roles(e.modifiers),
            ..e.clone()
        };
        if e.button == MouseButton::Left {
            self.left_on_canvas = false;
        }
        let p = self.to_content(e.position);
        // A press that focused a card and did not travel was a click on
        // it: bring the whole card into view, as a keyboard focus move
        // already does. A drag (text selection) leaves the view alone.
        if let Some(start) = self.reveal_on_release.take() {
            if (p.x - start.x).hypot(p.y - start.y) < crate::DRAG_SLOP {
                self.model.reveal_focused();
                self.perform_effects();
            }
        }
        if let Some(mq) = self.marquee.take() {
            if mq.active && mq.create {
                self.note_use("mouse.drawCard");
                self.model.new_terminal_in(mq.rect());
                self.redraw = true;
                self.perform_effects();
                return;
            }
            if mq.active {
                self.note_use("mouse.marquee");
                self.model.marquee_done();
                self.redraw = true;
                self.perform_effects();
                return;
            }
        }
        let was_dragging = matches!(self.pan, Some(Pan::Dragging(_)));
        // A Cmd+press that never moved far enough to pan was a CLICK, and the
        // body never saw the press: `starts_pan` claims every Cmd+left press
        // before the hit test, because a Cmd+drag over a card has to pan the
        // canvas. So the press is delivered here instead, which is what makes
        // Cmd+click open a link. Cmd must still be down: releasing it first
        // means a plain click, which would start a text selection.
        let was_click = matches!(self.pan, Some(Pan::Pending(_))) && e.modifiers.platform;
        // A middle press that never travelled is a click too, and on a page it
        // is how a link opens in a new tab; the pan took the press first.
        let middle_click = e.button == MouseButton::Middle
            && self
                .middle_press
                .take()
                .is_some_and(|s| (p.x - s.x).hypot(p.y - s.y) < crate::DRAG_SLOP);
        self.pan = None;
        if middle_click {
            if std::env::var_os("INFINITERM_KEYLOG").is_some() {
                eprintln!("[mouse] middle click without travel");
            }
            if let Hit::CardBody { id, local } = self.hit(p) {
                if self.model.card(&id).is_some_and(|c| {
                    use infiniterm_core::saved_layout::CardKind;
                    matches!(c.kind, CardKind::Browser | CardKind::Editor)
                }) {
                    self.click_page(&id, local, e);
                }
            }
            return;
        }
        if was_click {
            // Cmd+click adds a card to the selection or takes it out
            // (`toggle_selected`); on the card you are alone in, it is the
            // body's click, which is how a link opens.
            let hit = self.hit(p);
            if let Hit::CardBody { id, .. } | Hit::CardEdge { id, .. } = &hit {
                if self.model.toggle_selected(id) {
                    self.note_use("mouse.card.cmdclick");
                    self.redraw = true;
                    self.perform_effects();
                    return;
                }
            }
            if let Hit::CardBody { id, local } = hit {
                let action = match self.live_body(&id) {
                    Some(body) => body.mouse_down(local, e.button, &e.modifiers, e.click_count),
                    None => crate::body::BodyAction::None,
                };
                self.body_action(&id, action);
                // A page opens a link on the release, not the press.
                if self
                    .model
                    .card(&id)
                    .is_some_and(|c| c.kind == infiniterm_core::saved_layout::CardKind::Browser)
                {
                    if let Some(body) = self.live_body(&id) {
                        body.mouse_up(local, e.button, &e.modifiers);
                    }
                }
                self.perform_effects();
            }
            return;
        }
        if was_dragging {
            self.note_use("mouse.canvas.pan");
            let v = velocity_from(&self.samples, now_ms());
            self.samples.clear();
            if self.model.config.canvas.momentum {
                self.animator.glide(v, now_ms());
            }
            return;
        }
        if let Some(g) = self.gesture.take() {
            // Dropped on a workspace tab (#667): the same move the palette's
            // "Card: move to workspace…" does, not a canvas drop.
            if let Some(to) = self.drop_tab.take() {
                let (group, start) = match &g.kind {
                    GestureKind::MoveGroup(_) => (true, g.start_rects.clone()),
                    GestureKind::MoveSelection => (false, g.start_rects.clone()),
                    _ => (false, vec![(g.card.clone(), g.start_rect)]),
                };
                self.note_use("mouse.card.dropOnTab");
                self.model.drop_on_workspace(&g.card, &start, group, &to);
                self.perform_effects();
                self.redraw = true;
                return;
            }
            // A single card's drop: to the ghost, or a swap with the card
            // under it.
            if let (GestureKind::Move, Some(ghost)) = (&g.kind, g.ghost) {
                self.note_use("mouse.card.drag");
                self.model.drop_card(&g.card, ghost);
                self.perform_effects();
                return;
            }
            // The drop: snapped, or put back if it landed on another card.
            // Remembered from the start rects, so Cmd+Z has the "before".
            self.note_use(match &g.kind {
                GestureKind::MoveGroup(_) => "mouse.group.drag",
                GestureKind::MoveSelection => "mouse.selection.drag",
                GestureKind::Resize(_) => "mouse.card.resize",
                GestureKind::Move => "mouse.card.drag",
            });
            let (ids, start): (Vec<String>, Vec<(String, Rect)>) = match &g.kind {
                GestureKind::MoveGroup(_) | GestureKind::MoveSelection => (
                    g.start_rects.iter().map(|(id, _)| id.clone()).collect(),
                    g.start_rects.clone(),
                ),
                _ => (vec![g.card.clone()], vec![(g.card.clone(), g.start_rect)]),
            };
            if self.model.end_gesture(&ids, &start) {
                self.model.remember_layout_from(&start);
            }
            return;
        }
        if let Some(id) = self.body_drag.take() {
            if let Some(local) = self.local_in(&id, p) {
                if let Some(body) = self.live_body(&id) {
                    body.mouse_up(local, e.button, &e.modifiers);
                }
            }
            return;
        }
        if let Hit::CardBody { id, local } = self.hit(p) {
            if let Some(body) = self.live_body(&id) {
                body.mouse_up(local, e.button, &e.modifiers);
            }
        }
    }

    /// One finished mouse gesture, for `ift usage` (usage_log.rs).
    pub fn note_use(&mut self, gesture: &str) {
        let _ = infiniterm_core::usage_log::record(
            &infiniterm_core::paths::usage_log_path(),
            gesture,
            now_ms() as u64,
        );
    }

    /// Cmd+scroll (and a trackpad pinch, which arrives as ctrl) zooms about
    /// the cursor: the world point under the pointer must not move.
    /// Two fingers with Cmd and Alt move the focus like Cmd+Alt+arrows, and
    /// two fingers sideways with Cmd and Shift switch workspace (`scroll_nav`,
    /// 2026-10-20); a plain scroll goes to the card under the pointer and over
    /// empty canvas does nothing.
    pub fn wheel(&mut self, e: &ScrollWheelEvent) {
        let e = &ScrollWheelEvent {
            modifiers: self.modifier_roles(e.modifiers),
            ..e.clone()
        };
        let keylog = std::env::var_os("INFINITERM_KEYLOG").is_some();
        // An overlay's list scrolls itself, but the event still arrives at the
        // canvas under it: a scroll in the shortcuts panel also scrolled the
        // terminal the pointer happened to be over. Nothing behind a modal
        // moves, zoom included.
        if self.model.overlay_open() || self.context_menu.is_some() {
            if keylog {
                eprintln!("[wheel] {:?} dropped: overlay open", e.delta);
            }
            return;
        }
        let p = self.to_content(e.position);
        let (dx, dy) = match e.delta {
            ScrollDelta::Pixels(d) => (f32::from(d.x) as f64, f32::from(d.y) as f64),
            ScrollDelta::Lines(l) => (l.x as f64 * 20., l.y as f64 * 20.),
        };
        if keylog {
            // Where a wheel event goes is a chain of four decisions and a
            // mouse could not scroll a terminal once with nothing to say
            // which link failed. The delta's KIND is the first thing to
            // know: a trackpad sends pixels, a mouse wheel sends lines.
            eprintln!(
                "[wheel] {:?} -> dy {dy:.2} at {p:?} hit {:?}",
                e.delta,
                match self.hit(p) {
                    Hit::CardBody { id, .. } => format!("body {}", &id[..8.min(id.len())]),
                    Hit::CardEdge { .. } => "card edge".to_string(),
                    _ => "not a card".to_string(),
                }
            );
        }
        // Cmd+Alt + scroll moves the focus, Cmd+Shift + a sideways scroll
        // switches workspace (`scroll_nav`). Both come BEFORE the zoom below,
        // which Cmd+Alt must not reach; a vertical Cmd+Shift scroll is not
        // claimed and zooms as it always did, and so does Cmd+Shift+Alt.
        let m = &e.modifiers;
        let focus = m.platform && m.alt && !m.shift && !m.control;
        let workspace = m.platform && m.shift && !m.alt && !m.control;
        if focus || workspace {
            // It runs registered commands, so a locked card's own chord
            // tables do not apply: the gesture keeps moving the focus over a
            // locked editor or browser, which is what it is for.
            let (raw_dx, raw_dy, lines) = match e.delta {
                ScrollDelta::Pixels(d) => (f32::from(d.x) as f64, f32::from(d.y) as f64, false),
                ScrollDelta::Lines(l) => (l.x as f64, l.y as f64, true),
            };
            if focus || infiniterm_core::scroll_nav::claims_workspace(raw_dx, raw_dy) {
                let phase = match e.touch_phase {
                    TouchPhase::Started => infiniterm_core::scroll_nav::Phase::Started,
                    TouchPhase::Moved => infiniterm_core::scroll_nav::Phase::Moved,
                    TouchPhase::Ended => infiniterm_core::scroll_nav::Phase::Ended,
                };
                let outs = self.scroll_nav.step(infiniterm_core::scroll_nav::ScrollEv {
                    dx: raw_dx,
                    dy: raw_dy,
                    lines,
                    phase,
                    shift: workspace,
                    now_ms: now_ms(),
                });
                for out in outs {
                    // One usage line per gesture, not per step.
                    if out.first_of_gesture {
                        self.note_use(out.action.gesture_id());
                    }
                    self.run_command(out.action.command_id());
                }
                return;
            }
        }
        // Cmd+Ctrl + two fingers pans the canvas (#823): the content follows
        // the fingers, over any card (a card's own scroll is plain scroll),
        // before the zoom below, which Cmd+Ctrl used to fall into.
        if infiniterm_core::scroll_nav::claims_pan(m.platform, m.control, m.alt, m.shift) {
            self.animator.cancel();
            // One usage line per pan gesture, not per wheel event.
            static LAST_PAN_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let now = now_ms() as u64;
            let last = LAST_PAN_MS.swap(now, std::sync::atomic::Ordering::Relaxed);
            if now.saturating_sub(last) > infiniterm_core::usage_log::ZOOM_GESTURE_GAP_MS {
                self.note_use("mouse.canvas.pan.scroll");
            }
            let (vx, vy) =
                infiniterm_core::scroll_nav::pan_viewport_delta(dx, dy, self.model.viewport.scale);
            self.model.viewport.x += vx;
            self.model.viewport.y += vy;
            self.model.stop_framing();
            self.model.dirty_layout = true;
            return;
        }
        if e.modifiers.platform || e.modifiers.control {
            self.animator.cancel();
            // One usage line per zoom gesture, not per wheel event.
            static LAST_ZOOM_MS: std::sync::atomic::AtomicU64 =
                std::sync::atomic::AtomicU64::new(0);
            let now = now_ms() as u64;
            let last = LAST_ZOOM_MS.swap(now, std::sync::atomic::Ordering::Relaxed);
            if now.saturating_sub(last) > infiniterm_core::usage_log::ZOOM_GESTURE_GAP_MS {
                self.note_use("mouse.canvas.zoom");
            }
            let sensitivity = self.model.config.canvas.zoom_sensitivity;
            // gpui's delta is positive when scrolling up, the DOM's negative.
            let factor = (dy * 0.002 * sensitivity).exp();
            let vp = self.model.viewport;
            let next = (vp.scale * factor).clamp(MIN_SCALE, MAX_SCALE);
            self.model.viewport = anchored_viewport(world_pos_of(p, vp), p, next);
            self.model.stop_framing();
            self.model.dirty_layout = true;
            return;
        }
        if let Hit::CardBody { id, local } = self.hit(p) {
            let scale = self.model.viewport.scale;
            if let Some(body) = self.live_body(&id) {
                body.wheel(local, dx / scale, dy / scale, &e.modifiers);
            }
            self.flush_writes();
        }
    }

    /// A key: a bare key to a mode that owns one, else a chord to the keymap,
    /// else the palette or prompt if open, else the focused card's body.
    /// Returns whether the key was taken by a chord. macOS delivers a Cmd
    /// key twice, first as a key equivalent and then as a key down if the
    /// first was not marked handled; gpui drops the second only when the
    /// two parse identically, which Cmd+= on a non-US layout does not, so
    /// the caller must stop propagation on a handled chord.
    /// Writes the focused editor's popup, find panel and selection into the
    /// model, where a keybinding's `when` can see them.
    pub(crate) fn sync_ui_context(&mut self) {
        let id = self.model.selection.focused_id.clone();
        let mut flags = id
            .as_ref()
            .and_then(|id| self.editor_tabs_for(id).map(|t| t.context_flags()))
            .unwrap_or_default();
        flags.terminal_has_selection = id
            .as_ref()
            .and_then(|id| self.terminal_body(id).map(|b| b.grid.has_selection()))
            .unwrap_or(false);
        if let Some(id) = &id {
            (flags.can_go_back, flags.can_go_forward) = self.browser_history_state(id);
        }
        self.model.ui_context = flags;
    }

    pub fn key_down(&mut self, e: &KeyDownEvent, cx: &mut gpui::App) -> bool {
        // Linux reads this key's physical code now; elsewhere it is already
        // recorded (`keycode::note_key_down`).
        crate::keycode::note_key_down();
        let mut owned = e.clone();
        // Off the Mac: the physical chord into the Mac chord it stands for
        // (Ctrl+Shift+T is Cmd+T), once, here, so nothing downstream needs
        // to know (`platform_keystroke`).
        owned.keystroke = self.platform_keystroke(&owned.keystroke);
        let e = &owned;
        let k: &Keystroke = &e.keystroke;
        let m = &k.modifiers;
        if std::env::var_os("INFINITERM_KEYLOG").is_some() {
            eprintln!("[key] {k:?} dead={}", crate::keycode::last_dead());
        }
        // A drawn right-click menu (off macOS) takes every key first, before
        // Escape's own rules and every chord: `menus.rs::menu_key`.
        if self.model.menu.is_some() {
            self.menu_key(&k.key);
            return true;
        }
        // What a `when` in keybindings.json can ask that only a body knows.
        self.sync_ui_context();
        // A dead key (Option+E on a US layout, waiting for its vowel) is
        // nobody's to take: taking it tells macOS it was handled and the
        // composition never happens. gpui reports it as the standalone
        // accent, which every body and field would happily type, so the
        // NSEvent's own word is used and the key is left for the input
        // context. The composed letter comes back through ime.rs.
        if crate::keycode::last_dead() && !m.platform && !m.control {
            return false;
        }
        // #356 spike: Cmd+Shift+O takes the focused card into its own window.
        // A key for a card that is out (on the canvas, a placeholder) goes to
        // its window, not to its shell from here.
        if m.platform && m.shift && !m.alt && !m.control && k.key == "o" {
            if let Some(id) = self.model.selection.focused_id.clone() {
                self.extract_request = Some(id);
            }
            return true;
        }
        if self
            .model
            .selection
            .focused_id
            .as_ref()
            .is_some_and(|id| self.extracted.contains_key(id))
            && !m.platform
        {
            return true;
        }
        // The card switcher is up (Ctrl held): Tab steps through the chord
        // path below, Enter goes now, Escape puts it back, and nothing
        // else reaches a card while it is open.
        if self.model.switcher.is_some() && !(m.control && k.key == "tab") {
            match k.key.as_str() {
                "escape" => self.model.switcher_cancel(),
                "enter" => {
                    self.model.switcher_commit();
                    self.perform_effects();
                }
                // Cmd+Tab's arrows, down the list the panel draws.
                "down" => self.model.switcher_step(1),
                "up" => self.model.switcher_step(-1),
                _ => {}
            }
            self.redraw = true;
            return true;
        }
        // Cmd+F is in `browser_override`'s always-on list, so it opens the
        // app's find bar over a LOCKED browser card too (lock only gates
        // the tab-strip chords, `browser_keys::lock_override`'s list).
        // Without this guard a double-Escape meant for the find bar would
        // be claimed here first and unlock the card instead, leaving the
        // bar open and unresponsive. `find.open` is checked on its own
        // because it deliberately does not join `overlay_open()` (see
        // `overlays.rs::render_find_bar`).
        // A user's `when` binding on a key without cmd (#269): it runs before
        // the built-in Escape and bare-key rules below, so it can replace
        // them; `command: null` in a context switches the built-in Escape off
        // there. The file's reader only accepts such a binding when its `when`
        // is false for a focused terminal, so no terminal input is taken.
        let mut escape_unbound = false;
        if !m.platform && !m.control && !self.model.overlay_open() {
            let chord = bare_chord(k);
            match self.model.conditional_for(&chord) {
                Some(Some(id)) => {
                    infiniterm_core::model::register::run_with_effects(
                        &mut self.model,
                        &self.registry,
                        &id,
                    );
                    self.perform_effects();
                    return true;
                }
                Some(None) => escape_unbound = chord == "escape",
                None => {}
            }
        }
        if k.key == "escape"
            && !escape_unbound
            && !m.platform
            && !m.control
            && !m.alt
            && !self.model.overlay_open()
            && !self.model.find.open
        {
            if let Some(id) = self.model.selection.focused_id.clone() {
                if self.model.card(&id).is_some_and(|c| c.locked) {
                    let now = now_ms();
                    let step = |last: &mut Option<f64>| {
                        let (was, next) = infiniterm_core::browser_keys::escape_step(*last, now);
                        *last = next;
                        was
                    };
                    // A browser needs two Escapes (a page uses a single one
                    // itself). A locked editor unlocks on an Escape that has
                    // nothing else to do: while a popup, the find panel,
                    // extra cursors or a selection is there, Escape closes
                    // that and the card stays locked, so the next one leaves
                    // (#265, Ekin: "you close find with Esc, you close
                    // autocomplete with Esc").
                    let double = match self.browser_for(&id) {
                        Some(b) => step(&mut b.last_escape_ms),
                        None => self
                            .editor_tabs_for(&id)
                            .is_some_and(|t| !t.escape_has_work()),
                    };
                    if double {
                        if let Some(body) = self.browser_for(&id) {
                            body.set_focus(false);
                        }
                        if let Some(t) = self.editor_tabs_for(&id) {
                            t.locked = false;
                            t.mark_dirty();
                        }
                        if let Some(c) = self.model.card_mut(&id) {
                            c.locked = false;
                        }
                        return true;
                    }
                    // A single Escape while locked reaches the page, same
                    // as real Chrome (closes an autocomplete, exits
                    // fullscreen). Falls through to the normal body.key()
                    // dispatch below by NOT returning here.
                }
            }
        }
        if !m.platform && !m.control && !m.alt {
            let bare = match k.key.as_str() {
                "enter" => BareKey::Enter,
                "escape" => BareKey::Escape,
                _ => match k
                    .key_char
                    .as_deref()
                    .and_then(|s| s.chars().next())
                    .filter(|c| !c.is_control())
                {
                    Some(c)
                        if k.key_char
                            .as_deref()
                            .is_some_and(|s| s.chars().count() == 1) =>
                    {
                        BareKey::Char(c)
                    }
                    _ => BareKey::Other,
                },
            };
            if self.model.handle_bare_key(bare) {
                self.perform_effects();
                // Taken, so it must stop here: a key left unmarked goes on
                // to the input system as text (ime.rs, since 2026-09-18),
                // and a hint letter was typed into the terminal it jumped
                // to (2026-09-26). The `false` was from before that path,
                // when this only meant "not a chord".
                return true;
            }
        }
        // The physical key and the real Shift state from the NSEvent (or the
        // Windows keyboard hook), so the keymap is layout-proof; gpui's
        // keystroke has neither.
        let code = crate::keycode::last_code();
        let press = KeyPress {
            key: &k.key,
            code,
            cmd: m.platform,
            ctrl: m.control,
            alt: m.alt,
            shift: if code.is_some() {
                crate::keycode::last_shift()
            } else {
                m.shift
            },
        };
        let chord = chord_for(&press);
        if std::env::var_os("INFINITERM_KEYLOG").is_some() {
            eprintln!("[chord] {chord} (key {:?}, code {:?})", k.key, code);
        }
        // Escape mid-rectangle: the selection from before the press.
        if k.key == "escape" && self.marquee.is_some() {
            if let Some(mq) = self.marquee.take() {
                self.model.selection.focused_id = mq.before.0;
                self.model.selection.extra = mq.before.1;
            }
            self.redraw = true;
            return true;
        }
        // Escape mid-drag: the ghost goes, the card never moved; a group
        // drag or a resize goes back to where it started.
        if k.key == "escape" && !m.platform && !m.control && !m.alt {
            if let Some(g) = self.gesture.take() {
                for (id, r) in &g.start_rects {
                    if let Some(c) = self.model.card_mut(id) {
                        c.rect = *r;
                    }
                }
                if matches!(g.kind, GestureKind::Resize(_)) {
                    if let Some(c) = self.model.card_mut(&g.card) {
                        c.rect = g.start_rect;
                    }
                }
                // A drag over a workspace tab (#667) is cancelled too.
                self.drop_tab = None;
                self.redraw = true;
                return true;
            }
        }
        // Cmd+Alt+Arrow on a LOCKED editor card first tries to move between
        // the text and the tree; only at the card's edge does it go on to
        // the next card. Unlocked, the card is a card like any other and
        // the arrows walk the canvas.
        let locked_editor = self
            .model
            .focused()
            .is_some_and(|c| c.locked && c.kind.has_editor_body());
        if locked_editor && m.platform && m.alt && !m.control && !m.shift {
            let dir = match k.key.as_str() {
                "left" => Some(infiniterm_core::navigate::Direction::Left),
                "right" => Some(infiniterm_core::navigate::Direction::Right),
                "up" => Some(infiniterm_core::navigate::Direction::Up),
                "down" => Some(infiniterm_core::navigate::Direction::Down),
                _ => None,
            };
            if let (Some(dir), Some(id)) = (dir, self.model.selection.focused_id.clone()) {
                if self
                    .editor_for(&id)
                    .is_some_and(|b| b.move_focus_within(dir))
                {
                    self.redraw = true;
                    return true;
                }
            }
        }
        // The label is resolved BEFORE the chord runs: a command that
        // unlocks or refocuses would change what the chord resolves to.
        let cast = (self.keycast_on && (m.platform || m.control))
            .then(|| resolve_chord(&self.model, &chord))
            .flatten()
            .and_then(|id| self.registry.get(&id))
            .map(|c| c.label.clone());
        // The find bar's Cmd+G / Cmd+Shift+G step, as in every Mac app;
        // with the bar closed they stay group / ungroup.
        if self.model.find.open && (chord == "cmd+g" || chord == "cmd+shift+g") {
            self.model.find_step(chord == "cmd+g");
            self.perform_effects();
            return true;
        }
        // Cmd+C with the bar open copies the match you are on, unless text
        // in the search field itself is selected.
        if self.model.find.open && chord == "cmd+c" && !self.find_field.selected() {
            let id = self.model.find.card_id.clone().unwrap_or_default();
            if let Some(text) = self
                .terminal_body(&id)
                .and_then(|b| b.grid.find_current_text())
            {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                self.model.notify("copied");
                return true;
            }
        }
        // A confirm takes its own chords before the canvas: Cmd+D is Don't
        // Save, not a split of the card behind the dialog.
        if let Some(kind) = self.model.prompt.chord(&chord) {
            self.prompt_press(kind);
            return true;
        }
        // Alt+T is the terminal's (a word swap, a composed character) except
        // while a closed card's agent waits for you: then it reopens that
        // card, the key the status bar names (lifecycle.rs, parked).
        if chord == "alt+t" && !self.model.modal_open() && self.model.reopen_waiting() {
            self.perform_effects();
            return true;
        }
        // A dialog, the palette, the address bar or the shortcuts panel is
        // modal: a chord goes to it (a field's Cmd+Arrow, Alt+Backspace,
        // Cmd+V) and one it does not take goes nowhere. Before 2026-09-28
        // the canvas had every chord first: Cmd+Alt+Arrow in the group-name
        // dialog walked the cards behind it, and Cmd+Shift+[ switched
        // workspace with the dialog still up (Ekin).
        if (m.platform || m.control) && self.model.modal_open() {
            if self.model.palette_open() {
                self.palette_key(k, cx);
            } else if self.model.omni.open {
                self.omni_key(k, cx);
            } else if self.model.prompt.is_open() {
                self.prompt_key(k, cx);
            } else if self.model.shortcuts_open {
                self.shortcuts_key(k, cx);
            } else if self.model.whats_new_open {
                self.whats_new_key(k, cx);
            }
            return true;
        }
        // Alt+Z is the one Alt-only chord with a command (#798); every other
        // Alt key is the body's (a character, a line move).
        let alt_claimed = m.alt && infiniterm_core::editor_keys::is_alt_override(&chord);
        if (m.platform || m.control || alt_claimed)
            && handle_chord(&mut self.model, &self.registry, &chord)
        {
            if self.keycast_on {
                self.note_chord(&chord, &cast.unwrap_or_default(), now_ms());
            }
            self.perform_effects();
            return true;
        }
        // The slim menu takes no chord of its own: Escape dismisses it,
        // everything else is swallowed so it cannot reach the page under it
        // while the menu is up.
        if self.context_menu.is_some() {
            if k.key == "escape" {
                self.context_menu = None;
            }
            return true;
        }
        if self.model.palette_open() {
            return self.palette_key(k, cx);
        }
        if self.model.omni.open {
            return self.omni_key(k, cx);
        }
        if self.model.find.open {
            return self.find_key(k, cx);
        }
        if self.model.prompt.is_open() {
            return self.prompt_key(k, cx);
        }
        if self.model.shortcuts_open {
            return self.shortcuts_key(k, cx);
        }
        if self.model.whats_new_open {
            return self.whats_new_key(k, cx);
        }
        if let Some(id) = self.model.selection.focused_id.clone() {
            // A masked card takes no keys: Enter or Escape lifts the mask,
            // anything else is swallowed so it reaches neither the decoy
            // nor the shell under it. The chords above still work.
            if self.model.card(&id).is_some_and(|c| c.masked) {
                if matches!(k.key.as_str(), "enter" | "escape") {
                    self.model.set_mask(&id, false);
                    self.redraw = true;
                }
                return true;
            }
            // A joined card whose connection is down refuses the key in the
            // open: the banner is on the card, and what was typed went
            // nowhere (#442).
            if self.viewer && self.model.card(&id).is_some_and(|c| c.displaced) {
                self.model.notify(
                    "not sent: this card lost its connection to the host and is joining again",
                );
                self.redraw = true;
                return true;
            }
            // Asked before the key: Escape out of visual mode is the focused
            // card's alone, and after it the card is no longer in that mode.
            let along = if self.live_terminal(&id).is_some_and(|t| t.shares_key(k)) {
                self.model.typing_along()
            } else {
                vec![]
            };
            let action = match self.live_body(&id) {
                Some(body) => body.key(k, now_ms(), cx),
                None => crate::body::BodyAction::None,
            };
            // A key the body took is HANDLED, so macOS does not also hand
            // it to the input context, which would type it a second time
            // through `replace_text_in_range` now that there is an input
            // handler. A key the body ignored (a dead key on its own) is
            // not, so the input context gets it and a composition begins.
            let taken = !matches!(action, crate::body::BodyAction::Ignored);
            // A key into a card is what makes a walked-into visit count
            // for the switcher (`switcher::earns_trail`).
            if taken {
                self.model.note_input();
            }
            self.body_action(&id, action);
            // The same key into every other selected terminal, each encoding
            // it for its own program (cursor mode, kitty keys, bracketed
            // paste). A key the focused card left to the input context comes
            // back as text, and ime.rs shares that.
            if taken {
                for other in along {
                    let action = match self.live_terminal(&other) {
                        Some(t) if t.shares_key(k) => {
                            crate::body::CardBody::key(t, k, now_ms(), cx)
                        }
                        _ => continue,
                    };
                    self.body_action(&other, action);
                }
            }
            self.flush_writes();
            self.perform_effects();
            return taken;
        }
        false
    }

    /// The body input may reach: none while the card is masked, so a click,
    /// a wheel, a paste or a composed character cannot get under the decoy
    /// (`decoys.rs`). Everything in this file and ime.rs goes through here.
    pub fn live_body(&mut self, id: &str) -> Option<&mut Box<dyn crate::body::CardBody>> {
        if self.model.card(id).is_some_and(|c| c.masked) {
            return None;
        }
        // A card in its own window takes its input there, not on the canvas
        // (#356 spike).
        if self.extracted.contains_key(id) {
            return None;
        }
        self.bodies.get_mut(id)
    }

    /// `live_body`, when the card is a terminal.
    pub fn live_terminal(&mut self, id: &str) -> Option<&mut crate::terminal_body::TerminalBody> {
        self.live_body(id)?.as_any_mut().downcast_mut()
    }

    /// What a body asked for from a click: a card beside it, or the system.
    fn body_action(&mut self, id: &str, action: crate::body::BodyAction) {
        match action {
            crate::body::BodyAction::None | crate::body::BodyAction::Ignored => {}
            crate::body::BodyAction::Retry => {
                // Clearing the error is what makes the reconcile spawn again.
                if let Some(t) = self.bodies.get_mut(id).and_then(|b| {
                    b.as_any_mut()
                        .downcast_mut::<crate::terminal_body::TerminalBody>()
                }) {
                    t.error = None;
                    t.mark_dirty();
                }
                if let Some(c) = self.model.card_mut(id) {
                    c.error = None;
                }
            }
            crate::body::BodyAction::Open(plan) => {
                self.model.open_in_card(plan, Some(id));
            }
            crate::body::BodyAction::OpenLink { url, cwd, shift } => {
                let reverse = self.model.config.terminal.reverse_link_click;
                // An app link the person listed in `terminal.linkPrefixes`
                // (#871): no browser card shows it, so it goes to its app,
                // and the list was the yes the #668 prompt would ask for.
                if !infiniterm_core::links::is_web(&url) {
                    if let Err(e) = infiniterm_core::links_fs::open_app_link(&url) {
                        let scheme = infiniterm_core::app_link::scheme(&url).unwrap_or_default();
                        self.model
                            .notify(format!("no app on this Mac opens {scheme} links"));
                        eprintln!("[infiniterm] {url}: {e}");
                    }
                } else if infiniterm_core::ift::link_in_card(shift, reverse) {
                    self.model
                        .open_in_card(infiniterm_core::ift::url_plan(&url, &cwd), Some(id));
                } else if let Err(e) = infiniterm_core::links_fs::open_url(&url) {
                    self.model.notify(format!("could not open: {e}"));
                }
            }
            crate::body::BodyAction::OpenOnHost { path, line } => {
                self.send_open_request(id, path, line);
            }
            crate::body::BodyAction::PasteImage { ext, bytes } => {
                self.send_to_host(id, vec![crate::runtime::HostItem::Image { ext, bytes }]);
            }
            crate::body::BodyAction::Reveal(path) => {
                if let Err(e) = infiniterm_core::links_fs::reveal_in_finder(&path) {
                    self.model
                        .notify(format!("could not show it in Finder: {e}"));
                }
            }
            crate::body::BodyAction::OpenExternal { url, path } => {
                let result = match (url, path) {
                    (Some(url), _) => infiniterm_core::links_fs::open_url(url.as_str()),
                    (_, Some((cwd, path))) => infiniterm_core::links_fs::open_path(&cwd, &path),
                    _ => Ok(()),
                };
                if let Err(e) = result {
                    self.model.notify(format!("could not open: {e}"));
                }
            }
            // Routed through the model, not the body: `Card.tabs` is the
            // authority `browsers.rs::reconcile_browsers` syncs the body
            // from, the same commands a keyboard shortcut already calls.
            crate::body::BodyAction::BrowserTab(hit) => match hit {
                crate::body::TabClick::Switch(index) => {
                    self.model.browser_tab_jump(id, index);
                }
                crate::body::TabClick::New => {
                    self.model.tab_open_blank(id);
                }
                crate::body::TabClick::Close(index) => {
                    // Closes the CLICKED tab without moving the active one,
                    // matching Chrome: closing a background tab's `x` must
                    // not first jump you onto it. `browser_tab_close` (the
                    // keyboard `Cmd+W` path) stays jump-then-close-active
                    // on purpose, since Cmd+W has no index of its own.
                    self.model.browser_tab_close_at(id, index);
                }
            },
        }
    }
}

impl AppView {
    /// A file dragged from the Finder. What happens is the card's to decide
    /// (`infiniterm_core::drop::drop_plan`); this finds which card was under
    /// the pointer, asks the filesystem what each path is, and carries the
    /// answer out.
    pub fn file_drop(&mut self, paths: &[std::path::PathBuf], at: Point) {
        use infiniterm_core::drop::{drop_plan, DropAction};
        use infiniterm_core::ift::PathKind;
        let items: Vec<(String, PathKind)> = paths
            .iter()
            .filter_map(|p| {
                // Only what still exists: a path from a drag that has gone
                // stale would open an empty card or type a lie.
                let meta = std::fs::metadata(p).ok()?;
                Some((
                    p.to_string_lossy().into_owned(),
                    if meta.is_dir() {
                        PathKind::Directory
                    } else {
                        PathKind::File
                    },
                ))
            })
            .collect();
        let hit = self.hit(at);
        let card = match &hit {
            Hit::CardBody { id, .. } | Hit::CardEdge { id, .. } => self.model.card(id).cloned(),
            _ => None,
        };
        // A terminal of a joined window runs on the host: a path on this Mac
        // would be one its program cannot read, so the files go to the host
        // first and the card gets THEIR path (#556).
        if self.viewer {
            if let Some(c) = card
                .as_ref()
                .filter(|c| c.kind == infiniterm_core::saved_layout::CardKind::Terminal)
            {
                let sent = items
                    .iter()
                    .map(|(p, _)| crate::runtime::HostItem::Path(p.into()))
                    .collect();
                self.send_to_host(&c.id.clone(), sent);
                return;
            }
        }
        // The card's own shell, not this platform's idea of one: quoting a
        // dropped path is the whole security story of the drop, and POSIX
        // quoting does not survive PowerShell. `terminal.shell` when it is
        // set, else whatever a new card would start.
        let shell = infiniterm_core::shell_cmd::kind_of(
            Some(self.model.config.terminal.shell.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(infiniterm_core::shell_cmd::default_shell)
                .as_str(),
        );
        match drop_plan(&items, card.as_ref().map(|c| c.kind), shell) {
            DropAction::Type(text) => {
                let Some(card) = card else { return };
                // The drop focuses the card it landed on: the text has gone
                // into that shell and the keyboard should follow it.
                self.model.set_focus(Some(&card.id));
                if let Some(body) = self.live_body(&card.id).and_then(|b| {
                    b.as_any_mut()
                        .downcast_mut::<crate::terminal_body::TerminalBody>()
                }) {
                    body.paste_text(&text);
                }
                self.flush_writes();
            }
            DropAction::Navigate(url) => {
                let Some(card) = card else { return };
                if let Some(c) = self.model.card_mut(&card.id) {
                    c.url = Some(url);
                    self.model.dirty_layout = true;
                }
                self.model.set_focus(Some(&card.id));
            }
            DropAction::Open(plans) => {
                let from = card.as_ref().map(|c| c.id.clone());
                for plan in plans {
                    self.model.open_in_card(plan, from.as_deref());
                }
            }
            DropAction::None => {}
        }
        self.perform_effects();
    }
}

/// The chord a key without cmd or ctrl spells, as `keymap::chord_for` spells
/// one: modifiers in its order (alt, shift), then the key's name.
fn bare_chord(k: &Keystroke) -> String {
    let mut parts: Vec<&str> = vec![];
    if k.modifiers.alt {
        parts.push("alt");
    }
    if k.modifiers.shift {
        parts.push("shift");
    }
    parts.push(k.key.as_str());
    parts.join("+")
}
