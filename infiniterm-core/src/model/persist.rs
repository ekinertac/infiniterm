//! Loading the canvas at startup and saving it as it changes. Port of
//! `persistence.svelte.ts`.
//!
//! Nothing is saved until the load has finished: the model starts empty,
//! which is indistinguishable from a first run, and a save that fires first
//! writes that emptiness over the real canvas. `loaded` is set even when
//! there was nothing to load, because a genuine first run must still save.
//! A file from a NEWER build is never written back (`read_only`). Saving is
//! debounced by the ui (500 ms: a drag is one write, not sixty), which
//! calls `save_text` when `dirty_layout` has been set and the window passed.
use super::{Model, NewCard, Placement, UNCONFIRMED_MS};

/// How many published canvases the host remembers, for working out what a
/// viewer's edit changed. A viewer that edits a canvas older than this many
/// publishes ago is resynced instead.
const PUBLISHED_KEPT: usize = 32;

/// How long a viewer waits for the card its host was asked to open (#565).
/// A slow link and a host that is busy both fit; after it a card the host's
/// own user opens must not pull the viewer's focus.
const OPEN_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// What `Model::apply_remote_layout` did with a viewer's edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteApply {
    /// Made so; the app publishes the new canvas.
    Applied,
    /// Made on a canvas the host no longer remembers: dropped, and the host
    /// resyncs the viewer.
    Stale,
}
use crate::palette_usage::Usage;
use crate::saved_layout::{
    is_newer_than_this_build, layout_text, parse_layout, parse_layout_allowing_empty,
    parse_saved_usage, serialise_layout, SavedCard, SavedGroup,
};

impl Model {
    /// Puts a saved canvas back. Restores in dependency order (workspaces,
    /// groups, cards) so no card ever points at something that does not
    /// exist yet. Only ever valid onto an empty canvas.
    pub fn load_layout(&mut self, text: Option<&str>) {
        if let Some(text) = text {
            if is_newer_than_this_build(text) {
                self.read_only = true;
                self.effects.push(super::Effect::Warn("workspace.json was written by a newer infiniterm; this build will not touch it".into()));
                self.notify("this build is older than your saved canvas: nothing will be saved");
                self.loaded = true;
                self.ensure_workspace();
                return;
            }
            // Read on its own: a file with no cards still has a palette
            // history worth keeping and parse_layout refuses such a file.
            self.usage = parse_saved_usage(text);
            if let (Some(saved), true) = (parse_layout(text), self.cards.is_empty()) {
                self.workspaces = saved.workspaces;
                self.active_workspace = saved.active_workspace_id;
                self.groups = saved
                    .groups
                    .into_iter()
                    .map(|g| super::Group {
                        id: g.id,
                        name: g.name,
                    })
                    .collect();
                for c in saved.cards {
                    let id = self.add_card(
                        &c.cwd,
                        NewCard {
                            id: Some(c.id),
                            rect: Some(c.rect),
                            group_id: c.group_id,
                            workspace_id: Some(c.workspace_id),
                            soft_group_id: c.soft_group_id,
                            split_from: c.split_from,
                            kind: c.kind,
                            path: c.path,
                            root: c.root,
                            explorer: c.explorer,
                            url: c.url,
                            sidebar: c.sidebar,
                            sidebar_top: c.sidebar_top,
                            zoom: c.zoom,
                            ..Default::default()
                        },
                    );
                    if let Some(card) = self.card_mut(&id) {
                        card.title = c.title;
                        card.z = c.z;
                        // Zero from a file before numbers; given below,
                        // above every number the file does have.
                        card.number = c.number;
                        card.protected = c.protected;
                        // The session this card's shell was in. The ui checks
                        // whether the backend still has it: if so the card is
                        // adopted, and if not it spawns as any card does.
                        card.session = c.session;
                        // Restored so an adopted card's program is still
                        // known to speak the kitty keyboard protocol: it
                        // announced that once, at a startup that has long
                        // fallen out of the ring we replay.
                        card.kitty_keys = c.kitty_keys;
                        card.agent_session = c.agent_session.clone();
                        card.agent_kind = c.agent_kind.clone();
                        card.osc_title = c.agent_title.clone();
                        card.tabs = c.tabs;
                        card.active_tab = c.active_tab;
                    }
                }
                // Cards the file gave no number (before the field existed)
                // get the lowest free ones, in file order.
                for i in 0..self.cards.len() {
                    if self.cards[i].number == 0 {
                        self.cards[i].number = self.take_number();
                    }
                }
                self.viewport = saved.viewport;
                self.ui_scale = saved.ui_scale;
                self.selection.focused_id = saved.focused_id;
            }
        }
        // Always, including on a first run: every card needs a canvas to be
        // on, and a file written before workspaces existed has none.
        self.ensure_workspace();
        self.loaded = true;
        self.first_run = text.is_none();
        self.dirty_layout = false;
        // Each workspace opens at "fit all" (#659), not at the view it was
        // saved with.
        self.mark_open_fit();
    }

    /// A viewer takes the host's canvas (#423, `ift join`): the same JSON the
    /// host saves, applied IN PLACE. Cards keep their ids when nothing about
    /// them changed, because the ui keeps a body (a terminal's grid) per card
    /// id; rebuilding the cards on every snapshot would drop every grid.
    ///
    /// What is the host's follows the snapshot: which cards, groups and
    /// workspaces exist, and their rects, titles, groups and sessions. What is
    /// this viewer's stays: its viewport and zoom, its focus, its active
    /// workspace, and each workspace's own viewport and focused card. A viewer
    /// never saves (`read_only`), so nothing here can write the host's canvas
    /// into a data dir of the viewer's.
    ///
    /// Refused, with a sentence, when the host's build is newer than this one.
    pub fn apply_snapshot(&mut self, text: &str) -> Result<(), String> {
        if is_newer_than_this_build(text) {
            return Err(
                "the host's infiniterm is newer than this one; update infiniterm on this Mac"
                    .into(),
            );
        }
        let saved = parse_layout_allowing_empty(text)
            .ok_or_else(|| "the host's canvas could not be read".to_string())?;
        self.read_only = true;
        self.loaded = true;
        // The first canvas a viewer ever gets also sets where it looks; after
        // that the viewport, zoom, focus and workspace are the viewer's own.
        let first = !self.snapshot_seen;
        self.snapshot_seen = true;
        // The host's canvas is the answer to what was sent: the closes it
        // carried are done (or were not the host's to do), unless the card is
        // still listed: see `unconfirmed_closed` below.
        let just_closed = std::mem::take(&mut self.closed_by_viewer);
        let (host_viewport, host_scale, host_focus, host_active) = (
            saved.viewport,
            saved.ui_scale,
            saved.focused_id.clone(),
            saved.active_workspace_id.clone(),
        );
        // Every kind is a card here, so a slot (an editor on the host, say)
        // moves, closes and groups like any card and goes back up whole; the
        // ui builds no body for it (no path on this Mac is read).
        let cards = saved.cards;

        let mine = std::mem::take(&mut self.workspaces);
        self.workspaces = saved
            .workspaces
            .into_iter()
            .map(|mut w| {
                if let Some(own) = mine.iter().find(|o| o.id == w.id) {
                    w.viewport = own.viewport;
                    w.focused = own.focused.clone();
                }
                w
            })
            .collect();
        self.groups = saved
            .groups
            .into_iter()
            .map(|g| super::Group {
                id: g.id,
                name: g.name,
            })
            .collect();

        // The host's in-place editors, so a viewer treats them as the host
        // does: laid over their terminal, never saved, never closed by a
        // merge (#566).
        self.covers = cards
            .iter()
            .filter_map(|c| Some((c.id.clone(), c.cover_of.clone()?)))
            .collect();
        let host_ids: Vec<String> = cards.iter().map(|c| c.id.clone()).collect();
        // What this viewer did and the host has not confirmed yet (#609): a
        // canvas older than the upload lacks a card made or reopened here
        // (it vanished, and the focus with it) and still lists a card
        // closed here (it came back, and the second Cmd+W had to close it
        // again). Both are left as the viewer has them until the host's
        // canvas agrees or `UNCONFIRMED_MS` is up.
        let now = self.now_ms;
        self.unconfirmed_closed.extend(
            just_closed
                .iter()
                .map(|id| (id.clone(), now + UNCONFIRMED_MS)),
        );
        self.unconfirmed_closed
            .retain(|(id, until)| host_ids.contains(id) && *until > now);
        self.unconfirmed_new
            .retain(|(id, until)| !host_ids.contains(id) && *until > now);
        let hidden: Vec<String> = self
            .unconfirmed_closed
            .iter()
            .map(|(id, _)| id.clone())
            .collect();
        let waiting: Vec<String> = self
            .unconfirmed_new
            .iter()
            .map(|(id, _)| id.clone())
            .collect();
        let gone: Vec<String> = self
            .cards
            .iter()
            .filter(|c| !host_ids.contains(&c.id) && !waiting.contains(&c.id))
            .map(|c| c.id.clone())
            .collect();
        for id in gone {
            self.remove_card(&id);
        }
        // A cover that appears over the terminal this viewer is on is the
        // editor of an `ift <file>` typed there: it takes the keys, as on the
        // host, so Cmd+W closes it (#570).
        let mut cover_to_focus: Option<String> = None;
        // Cards whose rect the HOST changed (not the echo of the viewer's own
        // edit, which already matches): see `prune_undo_to_canvas`.
        let mut host_moved: Vec<String> = Vec::new();
        for c in cards {
            if hidden.contains(&c.id) {
                continue;
            }
            let cover_base = c.cover_of.clone();
            let hold = self.hold_placement(&c.id, &c, now);
            if let Some(card) = self.card_mut(&c.id) {
                // A canvas older than the viewer's own change would put the
                // card back and the next one move it again (#721): the
                // viewer's placement stays until the host's canvas has it.
                if !hold {
                    if card.rect != c.rect {
                        host_moved.push(c.id.clone());
                    }
                    card.workspace_id = c.workspace_id;
                    card.rect = c.rect;
                    card.z = c.z;
                    card.group_id = c.group_id;
                    card.soft_group_id = c.soft_group_id;
                }
                card.title = c.title;
                card.cwd = c.cwd;
                card.split_from = c.split_from;
                card.number = c.number;
                card.protected = c.protected;
                card.session = c.session;
                card.agent_session = c.agent_session;
                card.agent_kind = c.agent_kind;
                card.osc_title = c.agent_title;
                continue;
            }
            let id = self.add_card(
                &c.cwd,
                NewCard {
                    id: Some(c.id),
                    rect: Some(c.rect),
                    group_id: c.group_id,
                    workspace_id: Some(c.workspace_id),
                    soft_group_id: c.soft_group_id,
                    split_from: c.split_from,
                    kind: c.kind,
                    path: c.path,
                    root: c.root,
                    explorer: c.explorer,
                    url: c.url,
                    sidebar: c.sidebar,
                    sidebar_top: c.sidebar_top,
                    zoom: c.zoom,
                    ..Default::default()
                },
            );
            if cover_base.is_some() && cover_base == self.selection.focused_id {
                cover_to_focus = Some(id.clone());
            }
            if let Some(card) = self.card_mut(&id) {
                card.title = c.title;
                card.z = c.z;
                card.number = c.number;
                card.protected = c.protected;
                card.session = c.session;
                card.kitty_keys = c.kitty_keys;
                card.agent_session = c.agent_session;
                card.agent_kind = c.agent_kind;
                card.osc_title = c.agent_title;
                card.tabs = c.tabs;
                card.active_tab = c.active_tab;
            }
        }
        // The host's own cards just added above are not waiting for anything.
        self.unconfirmed_new
            .retain(|(id, _)| !host_ids.contains(id));
        self.host_placed.retain(|id, _| host_ids.contains(id));
        self.unconfirmed_placed
            .retain(|id, _| host_ids.contains(id));
        if first {
            self.active_workspace = host_active;
            self.viewport = host_viewport;
            self.ui_scale = host_scale;
            self.selection.focused_id = host_focus;
            // The host's view is the host's: each workspace opens at "fit
            // all" in this window (#659).
            self.mark_open_fit();
        }
        // The viewer's own focus survives unless its card went.
        if let Some(id) = self.selection.focused_id.clone() {
            if self.card(&id).is_none() {
                self.selection.focused_id = None;
            }
        }
        if let Some(id) = cover_to_focus {
            self.set_focus(Some(&id));
        }
        self.ensure_workspace();
        self.dirty_layout = false;
        // The host's answer to an edit is also the echo of the viewer's own
        // last edit, so clearing the trail here made Cmd+Z find nothing as
        // soon as the host replied (#605). Only steps the new canvas made
        // wrong are dropped; the rest keeps working, and what undo does
        // goes up to the host like any other edit.
        self.prune_undo_to_canvas(&host_moved);
        self.follow_host_open();
        Ok(())
    }

    /// Keeps the undo and redo trails through a host canvas, dropping only
    /// what would do harm now: a `Rects` step loses the cards the host
    /// removed (a step left with none goes), and a `Closed` step goes when
    /// its card is on the canvas again (a twin on one id). The reopen ring
    /// gets the same second rule. A `Rects` step also loses the cards the
    /// host moved (`host_moved`): a step snapshots the whole workspace, so
    /// undoing it would put the host's work back where it was. Pruning beats
    /// clearing because the host answers every viewer edit, so a cleared
    /// trail was empty in practice.
    fn prune_undo_to_canvas(&mut self, host_moved: &[String]) {
        let present: std::collections::HashSet<&str> =
            self.cards.iter().map(|c| c.id.as_str()).collect();
        let keep = |step: &mut super::UndoStep| match step {
            super::UndoStep::Rects(snap) => {
                snap.rects
                    .retain(|(id, _)| present.contains(id.as_str()) && !host_moved.contains(id));
                !snap.rects.is_empty()
            }
            super::UndoStep::Closed(card) => !present.contains(card.id.as_str()),
        };
        self.layout_undo.retain_mut(keep);
        self.layout_redo.retain_mut(keep);
        self.closed.retain(|c| !present.contains(c.id.as_str()));
    }

    /// Asks to be taken to the card the host is about to open (#565).
    pub fn await_host_open(&mut self) {
        let known = self.cards.iter().map(|c| c.id.clone()).collect();
        self.awaiting_open = Some((known, std::time::Instant::now()));
    }

    /// The host opened the card a viewer asked for: focus it and pan to it.
    /// The host does this in its own viewport; the viewer's is its own, so
    /// it has to do it here.
    fn follow_host_open(&mut self) {
        let Some((known, since)) = self.awaiting_open.take() else {
            return;
        };
        if since.elapsed() > OPEN_WAIT {
            return;
        }
        let new = self
            .cards
            .iter()
            .find(|c| !known.contains(&c.id))
            .map(|c| c.id.clone());
        match new {
            Some(id) => {
                self.set_focus(Some(&id));
                self.reveal_focused();
            }
            // Not here yet: keep waiting for the next snapshot.
            None => self.awaiting_open = Some((known, since)),
        }
    }

    /// The host's live agent states, for a viewer (#423): `{"<card id>":
    /// "working", ...}`. The layout leaves them out on purpose, so they come
    /// on their own. A card the host did not mention has no state; a state
    /// word this build does not know is no state either.
    pub fn apply_agent_states(&mut self, text: &str) {
        let Ok(map) = serde_json::from_str::<std::collections::HashMap<String, String>>(text)
        else {
            return;
        };
        for card in &mut self.cards {
            card.agent = map
                .get(&card.id)
                .map_or(crate::agent_state::AgentState::None, |n| {
                    crate::agent_state::AgentState::from_name(n)
                });
        }
    }

    /// The states a viewer is sent, as `apply_agent_states` reads them. Only
    /// cards with a state, so a quiet canvas is `{}`.
    pub fn agent_states_text(&self) -> String {
        let map: std::collections::BTreeMap<&str, &str> = self
            .cards
            .iter()
            .filter(|c| c.agent != crate::agent_state::AgentState::None)
            .map(|c| (c.id.as_str(), c.agent.name()))
            .collect();
        serde_json::to_string(&map).unwrap_or_else(|_| "{}".into())
    }

    /// Compares the card states with the last look and queues one
    /// `Effect::PushNotify` for the cards that changed to waiting, failed or
    /// done (#616). Every source of a state change (hooks, program marks, the
    /// stale sweep) ends in `card.agent`, so this sees them all. The last
    /// look is kept even when nothing is sent, so a switch turned on later or
    /// the window coming to the back does not replay old states. A joined
    /// viewer must not call it: its states are the host's.
    ///
    /// The same pass feeds the phone relay (#649): one `Effect::PushRelay`
    /// per alert, each with the whole coloured list. `now` is wall-clock
    /// seconds (the caller's clock, so tests control it).
    pub fn push_tick(&mut self, now: f64) {
        use crate::agent_state::AgentState;
        use crate::push_notify as pn;
        // A done or waiting that is new since the last look is held back for
        // its `pn::hold_secs` and counted as working meanwhile: the turn that
        // ended may be followed by another one (#674, 20 s), and a permission
        // prompt may be answered at once (#858, 6 s). The first look holds
        // nothing, or a card already done or waiting at startup would push
        // once the hold ran out. A hold belongs to one state: waiting then
        // done starts the done hold afresh.
        self.held_since
            .retain(|id, (state, _)| self.cards.iter().any(|c| c.id == *id && c.agent == *state));
        let current: std::collections::BTreeMap<String, AgentState> = self
            .cards
            .iter()
            .filter(|c| c.agent != AgentState::None)
            .map(|c| {
                let already = self
                    .push_prev
                    .as_ref()
                    .is_none_or(|p| p.get(&c.id) == Some(&c.agent));
                let Some(hold) = pn::hold_secs(c.agent).filter(|_| !already) else {
                    return (c.id.clone(), c.agent);
                };
                let since = self
                    .held_since
                    .entry(c.id.clone())
                    .or_insert((c.agent, now))
                    .1;
                // A clock that steps back must not hold a state for ever.
                let held = since <= now && now - since < hold;
                (
                    c.id.clone(),
                    if held { AgentState::Working } else { c.agent },
                )
            })
            .collect();
        // The states the phone lists (#655): the ones whose `notify.*` switch
        // is on, so turning `notify.done` off keeps done cards off the phone's
        // widget too, as well as off its banners. `skipWhenFocused` is about
        // banner noise, not about what leaves the Mac, so it does not touch
        // the list.
        let notify = self.config.notify.clone();
        let listed = |state: crate::agent_state::AgentState| match state {
            crate::agent_state::AgentState::Waiting => notify.waiting,
            crate::agent_state::AgentState::Failed => notify.failed,
            crate::agent_state::AgentState::Done => notify.done,
            _ => false,
        };
        let changed = pn::changes(self.push_prev.as_ref(), &current);
        let left = pn::dropped(self.push_prev.as_ref(), &current, listed);
        for (id, state) in &current {
            let was = self.push_prev.as_ref().and_then(|p| p.get(id));
            if listed(*state) && was != Some(state) {
                self.push_since.insert(id.clone(), now);
            }
        }
        // Forget cards that stopped being listed so the map stays small.
        self.push_since
            .retain(|id, _| current.get(id).copied().is_some_and(listed));
        self.push_prev = Some(current);
        let n = &self.config.notify;
        let send = pn::should_send(n.skip_when_focused, self.app_active);
        let passing: Vec<_> = if send {
            changed
                .iter()
                .filter(|c| match c.state {
                    crate::agent_state::AgentState::Waiting => n.waiting,
                    crate::agent_state::AgentState::Failed => n.failed,
                    _ => n.done,
                })
                .cloned()
                .collect()
        } else {
            vec![]
        };
        let ws_name = |id: &str| {
            self.workspaces
                .iter()
                .find(|w| w.id == id)
                .map(|w| w.name.clone())
                .unwrap_or_default()
        };
        let pushes: Vec<_> = passing
            .iter()
            .filter_map(|c| {
                let card = self.cards.iter().find(|k| k.id == c.card_id)?;
                Some(pn::message(card.number, &self.push_label_of(card), c.state))
            })
            .collect();
        let alerts: Vec<_> = passing
            .iter()
            .filter_map(|c| {
                let card = self.cards.iter().find(|k| k.id == c.card_id)?;
                Some(pn::RelayAlert {
                    number: card.number,
                    card: self.push_label_of(card),
                    workspace: ws_name(&card.workspace_id),
                    state: c.state,
                })
            })
            .collect();
        let cards: Vec<_> = self
            .cards
            .iter()
            .filter(|c| listed(c.agent))
            .map(|c| pn::ColouredCard {
                id: c.id.clone(),
                number: c.number,
                card: self.push_label_of(c),
                workspace: ws_name(&c.workspace_id),
                state: c.agent,
                // For a card already coloured at startup this is the first tick
                // that saw it, not the true change time.
                since: self.push_since.get(&c.id).copied().unwrap_or(now).max(0.0) as u64,
            })
            .collect();
        let host = self.host_label.clone();
        let server = n.ntfy_server.clone();
        if !pushes.is_empty() {
            self.effects
                .push(super::Effect::PushNotify { server, pushes });
        }
        if !alerts.is_empty() {
            self.relay_drop_due = None;
            for alert in alerts {
                self.effects.push(super::Effect::PushRelay {
                    host: host.clone(),
                    alert: Some(alert),
                    cards: cards.clone(),
                });
            }
        } else if (changed.iter().any(|c| listed(c.state)) || left) && self.relay_drop_due.is_none()
        {
            // Debounced: a card that flips away and back within a moment
            // should not cost the phone a refresh.
            self.relay_drop_due = Some(now + 1.5);
        }
        // The wall clock can step back; never hold a drop further out than
        // the debounce.
        if let Some(due) = self.relay_drop_due {
            self.relay_drop_due = Some(due.min(now + 1.5));
        }
        if self.relay_drop_due.is_some_and(|due| due <= now) {
            self.relay_drop_due = None;
            self.effects.push(super::Effect::PushRelay {
                host,
                alert: None,
                cards,
            });
        }
    }

    /// The file's text, or nothing while saving is not allowed.
    pub fn save_text(&mut self) -> Option<String> {
        if !self.loaded || self.read_only {
            return None;
        }
        Some(self.snapshot(false))
    }

    /// The canvas a host sends its viewers (#566): the saved text plus the
    /// in-place editors, each marked with the terminal it covers. Without
    /// them a viewer would not see the editor `ift <file>` opens until the
    /// terminal closed.
    pub fn publish_text(&mut self) -> Option<String> {
        if !self.loaded || self.read_only {
            return None;
        }
        Some(self.snapshot(true))
    }

    /// The canvas as the layout text, whatever the model may save. A viewer
    /// (`read_only`, so it never writes a file) sends this up to its host.
    /// Covers stay in it, so the host sees them unchanged, not closed.
    pub fn layout_snapshot(&mut self) -> String {
        self.snapshot(true)
    }

    /// `with_covers` false is the file's text: an in-place editor lives as
    /// long as the `ift` waiting on it, which a relaunch ends (cover.rs).
    fn snapshot(&mut self, with_covers: bool) -> String {
        self.sync_workspace_viewport();
        self.dirty_layout = false;
        let cards = self.saved_cards(with_covers);
        let groups = self.saved_groups();
        let usage: &Usage = &self.usage;
        // A cover is not saved, so the focus it holds is saved as the
        // terminal under it.
        let under = |f: &str| match with_covers {
            true => None,
            false => self.covers.get(f).map(String::as_str),
        };
        let focused = self
            .selection
            .focused_id
            .as_deref()
            .map(|f| under(f).unwrap_or(f));
        let mut workspaces = self.workspaces.clone();
        for w in &mut workspaces {
            if let Some(base) = w.focused.as_deref().and_then(under) {
                w.focused = Some(base.to_string());
            }
        }
        layout_text(&serialise_layout(
            &cards,
            &groups,
            &self.viewport,
            focused,
            self.ui_scale,
            usage,
            &workspaces,
            self.active_workspace.as_deref(),
        ))
    }

    /// The live cards as the file holds them, which is where runtime state
    /// is left behind. `with_covers` as in `snapshot`.
    fn saved_cards(&self, with_covers: bool) -> Vec<SavedCard> {
        self.cards
            .iter()
            .filter(|c| with_covers || !self.covers.contains_key(&c.id))
            .map(|c| SavedCard {
                cover_of: self.covers.get(&c.id).cloned().filter(|_| with_covers),
                id: c.id.clone(),
                workspace_id: c.workspace_id.clone(),
                rect: c.rect,
                z: c.z,
                title: c.title.clone(),
                cwd: c.cwd.clone(),
                group_id: c.group_id.clone(),
                soft_group_id: c.soft_group_id.clone(),
                split_from: c.split_from.clone(),
                kind: c.kind,
                path: c.path.clone(),
                root: c.root.clone(),
                explorer: c.explorer,
                url: c.url.clone(),
                sidebar: c.sidebar,
                sidebar_top: c.sidebar_top,
                zoom: c.zoom,
                tabs: c.tabs.clone(),
                active_tab: c.active_tab,
                session: c.session.clone(),
                kitty_keys: c.kitty_keys,
                agent_session: c.agent_session.clone(),
                agent_kind: c.agent_kind.clone(),
                agent_title: c.osc_title.clone().filter(|_| c.runs_agent()),
                number: c.number,
                protected: c.protected,
            })
            .collect()
    }

    fn saved_groups(&self) -> Vec<SavedGroup> {
        self.groups
            .iter()
            .map(|g| SavedGroup {
                id: g.id.clone(),
                name: g.name.clone(),
            })
            .collect()
    }

    /// Workspace `id` as the text `workspace.saveAs` writes under `name`
    /// (#715, `saved_workspace.rs`), or `None` when there is no such
    /// workspace. An in-place editor is left out, as the save file leaves it
    /// out, and the focus it holds is saved as the terminal under it. The
    /// agent sessions stay when the setting
    /// `cards.savedWorkspaceKeepsAgentSessions` is on (#852).
    pub fn workspace_snapshot_text(&mut self, id: &str, name: &str) -> Option<String> {
        let keep_agents = self.config.cards.saved_workspace_keeps_agent_sessions;
        self.sync_workspace_viewport();
        let mut workspace = self.workspaces.iter().find(|w| w.id == id)?.clone();
        // A workspace records its focus when it is left; the one on screen
        // has it in the selection.
        if self.active_workspace.as_deref() == Some(id) {
            workspace.focused = self.selection.focused_id.clone();
        }
        if let Some(base) = workspace.focused.as_ref().and_then(|f| self.covers.get(f)) {
            workspace.focused = Some(base.clone());
        }
        Some(layout_text(&crate::saved_workspace::snapshot_value(
            name,
            &workspace,
            &self.saved_cards(false),
            &self.saved_groups(),
            keep_agents,
        )))
    }

    /// Opens a saved workspace (#715) as a NEW workspace named `name`, from
    /// the text of its file (`None`: there is no such file). Every card,
    /// group and the workspace itself gets a fresh id, so the same one can be
    /// opened twice and a card never shares an id with one already on the
    /// canvas. A terminal is a fresh shell in its saved directory. The
    /// workspace is shown, fitted like any workspace that opens (#659), with
    /// the card that was focused when it was saved focused again.
    pub fn open_saved_workspace(&mut self, name: &str, text: Option<&str>) {
        if let Err(why) = self.try_open_saved_workspace(name, text) {
            self.notify(why);
        }
    }

    /// `open_saved_workspace`, answering with the new workspace's id or why
    /// nothing opened, for `ift workspace open` (#790) to print.
    pub(super) fn try_open_saved_workspace(
        &mut self,
        name: &str,
        text: Option<&str>,
    ) -> Result<String, String> {
        let Some(text) = text else {
            return Err(format!("no saved workspace \"{name}\""));
        };
        if is_newer_than_this_build(text) {
            return Err(format!(
                "\"{name}\" was saved by a newer infiniterm: update to open it"
            ));
        }
        let saved = parse_layout_allowing_empty(text);
        let Some((saved, from)) = saved.and_then(|s| {
            let from = s.workspaces.first()?.clone();
            Some((s, from))
        }) else {
            return Err(format!("\"{name}\" could not be read"));
        };
        let ws = self.add_workspace(Some(name));
        let groups: std::collections::HashMap<String, String> = saved
            .groups
            .iter()
            .map(|g| (g.id.clone(), self.add_group(&g.name)))
            .collect();
        // Back to front, so the stacking the cards were saved in is the
        // stacking they are made in.
        let mut cards: Vec<SavedCard> = saved
            .cards
            .into_iter()
            .filter(|c| c.workspace_id == from.id)
            .collect();
        cards.sort_by(|a, b| a.z.total_cmp(&b.z));
        // Every id first: a card may name one made after it (`split_from`).
        let ids: std::collections::HashMap<String, String> = cards
            .iter()
            .map(|c| (c.id.clone(), super::new_id()))
            .collect();
        // A soft group has no record of its own, only the id its cards share.
        let mut soft: std::collections::HashMap<String, String> = Default::default();
        for c in cards {
            let soft_group_id = c
                .soft_group_id
                .map(|s| soft.entry(s).or_insert_with(super::new_id).clone());
            let id = self.add_card(
                &c.cwd,
                NewCard {
                    id: ids.get(&c.id).cloned(),
                    rect: Some(c.rect),
                    group_id: c.group_id.and_then(|g| groups.get(&g).cloned()),
                    workspace_id: Some(ws.clone()),
                    soft_group_id,
                    split_from: c.split_from.and_then(|s| ids.get(&s).cloned()),
                    kind: c.kind,
                    path: c.path,
                    root: c.root,
                    explorer: c.explorer,
                    url: c.url,
                    sidebar: c.sidebar,
                    sidebar_top: c.sidebar_top,
                    zoom: c.zoom,
                    ..Default::default()
                },
            );
            if let Some(card) = self.card_mut(&id) {
                card.title = c.title;
                card.protected = c.protected;
                card.tabs = c.tabs;
                card.active_tab = c.active_tab;
                // Only in a snapshot saved with its agents (#852). The new
                // shell offers the resume command; the agent does not start
                // by itself, so opening a workspace never starts several.
                card.offer_resume = c.agent_session.is_some();
                card.agent_session = c.agent_session;
                card.agent_kind = c.agent_kind;
                card.osc_title = c.agent_title;
            }
        }
        self.prune_empty_groups();
        let focused = from.focused.and_then(|f| ids.get(&f).cloned());
        if let Some(w) = self.workspaces.iter_mut().find(|w| w.id == ws) {
            w.focused = focused;
        }
        self.fit_pending.push(ws.clone());
        self.show_workspace(&ws);
        self.notify(format!("opened \"{name}\""));
        self.dirty_layout = true;
        Ok(ws)
    }

    /// Whether the host's canvas must not move card `c.id` yet (#721). Always
    /// records where the host put it. The card is HELD when its placement
    /// here differs from where the host's previous canvas put it (the viewer
    /// changed it) and from this canvas (the host has not echoed it): such a
    /// canvas is older than the viewer's upload, and applying it would show
    /// the card going back and then moving again. The hold ends when a canvas
    /// agrees, or `UNCONFIRMED_MS` after the viewer's last change to it (the
    /// host may have refused). A card the viewer did not touch follows the
    /// host, as before.
    fn hold_placement(&mut self, id: &str, c: &SavedCard, now: f64) -> bool {
        let theirs = Placement {
            rect: c.rect,
            z: c.z,
            workspace_id: c.workspace_id.clone(),
            group_id: c.group_id.clone(),
            soft_group_id: c.soft_group_id.clone(),
        };
        let previous = self.host_placed.insert(id.to_string(), theirs.clone());
        let Some(card) = self.card(id) else {
            return false;
        };
        let mine = Placement {
            rect: card.rect,
            z: card.z,
            workspace_id: card.workspace_id.clone(),
            group_id: card.group_id.clone(),
            soft_group_id: card.soft_group_id.clone(),
        };
        if mine == theirs || previous.is_none_or(|p| p == mine) {
            self.unconfirmed_placed.remove(id);
            return false;
        }
        match self.unconfirmed_placed.get(id) {
            Some((held, until)) if *held == mine => {
                if *until > now {
                    return true;
                }
                self.unconfirmed_placed.remove(id);
                false
            }
            // First seen, or changed again since: the hold starts over.
            _ => {
                self.unconfirmed_placed
                    .insert(id.to_string(), (mine, now + UNCONFIRMED_MS));
                true
            }
        }
    }

    /// The ids this viewer closed since the host's last canvas: what an upload
    /// names as closed (#588).
    pub fn closed_ids(&self) -> Vec<String> {
        self.closed_by_viewer.clone()
    }

    /// The host said its canvas is at revision `rev`. When that is another
    /// RUN of the host app than the viewer's last revision (the host was
    /// restarted), a change the viewer had not sent yet was made on a canvas
    /// that no longer exists: it is dropped, not sent, and a notice says so.
    /// True when the host is a new run.
    pub fn note_host_revision(&mut self, rev: u64) -> bool {
        let restarted = self.layout_rev != 0
            && super::revision_epoch(self.layout_rev) != super::revision_epoch(rev);
        self.layout_rev = rev;
        if restarted {
            let pending = !self.closed_by_viewer.is_empty() || self.dirty_layout;
            self.closed_by_viewer.clear();
            self.dirty_layout = false;
            if pending {
                self.notify("the host was restarted; your last change was not applied");
            }
        }
        restarted
    }

    /// Records a canvas the host is about to publish and returns its revision
    /// (#423). The host keeps the last few, so it can tell what a viewer
    /// changed: the viewer names the revision it edited, and its edit is
    /// compared with that canvas.
    pub fn record_published(&mut self, text: &str) -> u64 {
        self.layout_rev += 1;
        if let Some(layout) = parse_layout_allowing_empty(text) {
            self.published.push_back((self.layout_rev, layout));
            while self.published.len() > PUBLISHED_KEPT {
                self.published.pop_front();
            }
        }
        self.layout_rev
    }

    /// A viewer's edit, merged into this canvas (#423, `ift join`). The viewer
    /// edited its own copy with the app's usual commands and sent the result
    /// with the revision it started from. What it CHANGED is what is applied:
    /// the edit is compared with the canvas the host published at that
    /// revision, and only the differences are made, on top of the host's
    /// CURRENT state, through the host's own paths:
    ///
    /// - a card the viewer closed is closed by the host's normal close (a
    ///   terminal parks and ends as it always does);
    /// - a terminal the viewer made becomes a normal new card (the host's
    ///   reconcile starts its shell, here, with this Mac's login);
    /// - a field the viewer changed (rect, title, group, workspace, ...) is set;
    ///   the same for groups and workspaces (made, removed, renamed, ordered).
    ///
    /// A field the viewer did not touch is left as the host has it, so a busy
    /// host (agents renaming cards, a user moving things) is never reverted by
    /// a viewer's unrelated edit, and an edit is never refused for arriving
    /// while the host has an unpublished change. Where both changed the same
    /// field, the viewer's, the later writer, wins.
    ///
    /// What stays this host's: its viewport, zoom, focus, active workspace,
    /// each workspace's own viewport, and every card's session, agent state and
    /// number (a number the viewer picked can collide with a host's). The only
    /// edit refused is one made on a revision the host no longer remembers:
    /// `Stale`, and the app republishes its canvas so the viewer resyncs.
    ///
    /// CLOSES are explicit (#588): `closed` is the ids the viewer closed, and
    /// the host closes exactly those, through its normal close (so the reopen
    /// ring and a terminal's parking apply). A card the host has that is
    /// missing from the viewer's layout is NOT closed: the viewer's copy can
    /// lack it for reasons that are not a close (a card it could not parse, a
    /// copy from before a restart, one still rejoining), and a host that read
    /// absence as a close lost a whole workspace of shells that way. An id the
    /// host does not know, or that is protected, is left alone.
    pub fn apply_remote_layout(
        &mut self,
        text: &str,
        base: u64,
        closed: &[String],
    ) -> Result<RemoteApply, String> {
        let Some(was) = self
            .published
            .iter()
            .find(|(rev, _)| *rev == base)
            .map(|(_, layout)| layout.clone())
        else {
            return Ok(RemoteApply::Stale);
        };
        let now = parse_layout_allowing_empty(text)
            .ok_or_else(|| "the viewer's canvas could not be read".to_string())?;

        let was_card = |id: &str| was.cards.iter().find(|c| c.id == id);

        // Closed in the viewer, closed here, by name. That includes an
        // in-place editor (a cover): published to viewers since #566, so a
        // viewer can close it, and the host's close ends the `ift` waiting in
        // the terminal. The list is what the viewer closed, so a card the
        // viewer reopened and closed again before the host answered (its
        // base canvas has no such card) is closed too (#607); an id the host
        // does not have is no card of this host's to close.
        for id in closed {
            if self.card(id).is_some() {
                self.close_card(id, false);
            }
        }

        for c in &now.cards {
            match was_card(&c.id) {
                // A card the viewer had and still has: only what it changed.
                Some(b) => {
                    if let Some(card) = self.card_mut(&c.id) {
                        if c.rect != b.rect {
                            card.rect = c.rect;
                        }
                        if c.z != b.z {
                            card.z = c.z;
                        }
                        if c.title != b.title {
                            card.title = c.title.clone();
                        }
                        if c.workspace_id != b.workspace_id {
                            card.workspace_id = c.workspace_id.clone();
                        }
                        if c.group_id != b.group_id {
                            card.group_id = c.group_id.clone();
                        }
                        if c.soft_group_id != b.soft_group_id {
                            card.soft_group_id = c.soft_group_id.clone();
                        }
                        if c.split_from != b.split_from {
                            card.split_from = c.split_from.clone();
                        }
                        if c.protected != b.protected {
                            card.protected = c.protected;
                        }
                    }
                }
                // A card the viewer made. A terminal can be made from a
                // viewer; an editor, diff or browser card would name a file or
                // page on the viewer's Mac, with ONE exception: the host's own
                // settings and keybindings files, which "open settings" in a
                // joined window opens on the host's paths (#559). Refusing
                // those made the cards vanish at the next snapshot (#580).
                None => {
                    // A card the HOST closed and still holds in its reopen
                    // ring comes back as that card (#643), not as a new one:
                    // a terminal takes its parked session back, and an editor
                    // or any card that is not a terminal is not refused.
                    if self.card(&c.id).is_none() && self.reopen_for_viewer(c) {
                        continue;
                    }
                    use crate::saved_layout::CardKind;
                    let settings_file = c.kind == CardKind::Editor
                        && c.path
                            .as_deref()
                            .is_some_and(crate::config_files::is_config_file_path);
                    if self.card(&c.id).is_some()
                        || !(c.kind == CardKind::Terminal || settings_file)
                    {
                        continue;
                    }
                    // A viewer's undo of a close sends the card back up: it
                    // is out of the reopen ring now, or Cmd+Shift+T here
                    // would bring a twin (#605).
                    self.closed.retain(|k| k.id != c.id);
                    if settings_file {
                        let path = c.path.clone().unwrap_or_default();
                        let id = self.add_card(
                            &crate::paths::parent_dir(&path),
                            NewCard {
                                id: Some(c.id.clone()),
                                rect: Some(c.rect),
                                group_id: c.group_id.clone(),
                                workspace_id: Some(c.workspace_id.clone()),
                                soft_group_id: c.soft_group_id.clone(),
                                kind: c.kind,
                                path: Some(path),
                                ..Default::default()
                            },
                        );
                        let number = self.take_number();
                        if let Some(card) = self.card_mut(&id) {
                            card.title = c.title.clone();
                            card.z = c.z;
                            card.number = number;
                        }
                        continue;
                    }
                    // `~` and an empty folder are this host's own start
                    // directory; a folder the viewer named is tried as it is.
                    let cwd = if c.cwd.is_empty() || c.cwd.starts_with('~') {
                        self.start_dir.clone()
                    } else {
                        c.cwd.clone()
                    };
                    let id = self.add_card(
                        &cwd,
                        NewCard {
                            id: Some(c.id.clone()),
                            rect: Some(c.rect),
                            group_id: c.group_id.clone(),
                            workspace_id: Some(c.workspace_id.clone()),
                            soft_group_id: c.soft_group_id.clone(),
                            split_from: c.split_from.clone(),
                            kind: c.kind,
                            ..Default::default()
                        },
                    );
                    let number = self.take_number();
                    if let Some(card) = self.card_mut(&id) {
                        card.title = c.title.clone();
                        card.z = c.z;
                        card.protected = c.protected;
                        card.number = number;
                    }
                }
            }
        }

        // Groups: made, removed, renamed.
        for g in &was.groups {
            if !now.groups.iter().any(|n| n.id == g.id) {
                self.groups.retain(|h| h.id != g.id);
            }
        }
        for g in &now.groups {
            match was.groups.iter().find(|b| b.id == g.id) {
                Some(b) if b.name != g.name => {
                    if let Some(h) = self.groups.iter_mut().find(|h| h.id == g.id) {
                        h.name = g.name.clone();
                    }
                }
                Some(_) => {}
                None => {
                    if !self.groups.iter().any(|h| h.id == g.id) {
                        self.groups.push(super::Group {
                            id: g.id.clone(),
                            name: g.name.clone(),
                        });
                    }
                }
            }
        }

        // Workspaces: made, removed (unless a card of the host's is still in
        // it), renamed, and put in the order the viewer put them.
        for w in &was.workspaces {
            if !now.workspaces.iter().any(|n| n.id == w.id) {
                let occupied = self.cards.iter().any(|c| c.workspace_id == w.id);
                if !occupied {
                    self.workspaces.retain(|h| h.id != w.id);
                }
            }
        }
        for w in &now.workspaces {
            match was.workspaces.iter().find(|b| b.id == w.id) {
                Some(b) if b.name != w.name => {
                    if let Some(h) = self.workspaces.iter_mut().find(|h| h.id == w.id) {
                        h.name = w.name.clone();
                    }
                }
                Some(_) => {}
                None => {
                    if !self.workspaces.iter().any(|h| h.id == w.id) {
                        self.workspaces.push(w.clone());
                    }
                }
            }
        }
        let order_of = |ws: &[crate::workspaces::Workspace],
                        keep: &[crate::workspaces::Workspace]|
         -> Vec<String> {
            ws.iter()
                .filter(|w| keep.iter().any(|k| k.id == w.id))
                .map(|w| w.id.clone())
                .collect()
        };
        if order_of(&was.workspaces, &now.workspaces) != order_of(&now.workspaces, &was.workspaces)
        {
            let want: Vec<String> = now.workspaces.iter().map(|w| w.id.clone()).collect();
            let mut mine = std::mem::take(&mut self.workspaces);
            let mut ordered = Vec::with_capacity(mine.len());
            for id in &want {
                if let Some(at) = mine.iter().position(|w| &w.id == id) {
                    ordered.push(mine.remove(at));
                }
            }
            ordered.extend(mine);
            self.workspaces = ordered;
        }

        self.ensure_workspace();
        // Changed: the app publishes the new canvas with a new revision, to
        // every viewer, the sender included.
        self.dirty_layout = true;
        Ok(RemoteApply::Applied)
    }

    /// A viewer's undo of a close sends the card back up (#643). When the
    /// host closed that card itself and still holds it in its reopen ring, it
    /// comes back as the host's own card: a terminal adopts its parked session
    /// (the program still mid-work), an editor or any non-terminal card is
    /// not refused as a viewer-made file. It lands where the viewer put it.
    /// The host's own focus is not moved: the reopen is the viewer's.
    fn reopen_for_viewer(&mut self, c: &SavedCard) -> bool {
        let Some(i) = self.closed.iter().position(|k| k.id == c.id) else {
            return false;
        };
        let mut card = self.closed.remove(i);
        card.workspace_id = c.workspace_id.clone();
        card.rect = c.rect;
        card.group_id = c.group_id.clone();
        card.soft_group_id = c.soft_group_id.clone();
        if card.number == 0 || self.cards.iter().any(|k| k.number == card.number) {
            card.number = self.take_number();
        }
        self.unpark(&mut card);
        self.cards.push(card);
        self.dirty_layout = true;
        true
    }

    /// Opens the first card, once, when the layout has been read, the canvas
    /// measured and the home directory known. Without the once-flag this
    /// re-fired the moment the canvas emptied, so closing your last card
    /// silently opened a replacement.
    pub fn seed_first_card(&mut self, seeded: &mut bool) {
        if *seeded
            || !self.loaded
            || !self.cards.is_empty()
            || self.view_size.w <= 0.
            || self.home.is_empty()
        {
            return;
        }
        *seeded = true;
        // A first launch opens the "Start here" card ALONE, centred: the newcomer
        // makes the first terminal with Cmd+T and comes back with
        // Cmd+Alt+Left, which teaches the canvas by using it (Ekin,
        // 2026-10-04). A terminal beside it took the focus and the eye, and
        // the card went unread.
        if self.first_run {
            // Centred and framed from the first frame: set, not animated, so
            // a first launch does not open with the canvas sliding. The pan
            // `open_in_card` asked for is dropped, or it would glide off the
            // centre. Framing on, so Cmd+T and the arrows frame the next card
            // the same way.
            if let Some(rect) = self
                .open_welcome(None)
                .and_then(|id| self.card(&id))
                .map(|c| c.rect)
            {
                self.effects.retain(|e| {
                    !matches!(
                        e,
                        super::Effect::AnimatePan { .. } | super::Effect::AnimateFit(_)
                    )
                });
                self.viewport = self.fit_viewport(rect);
                self.framing = true;
            }
        } else {
            let start = self.start_dir.clone();
            let ws = self.active_workspace.clone();
            let id = self.add_card(
                &start,
                NewCard {
                    workspace_id: ws,
                    ..Default::default()
                },
            );
            self.set_focus(Some(&id));
        }
        // The seed is the canvas's floor, not something to undo.
        self.layout_undo.clear();
    }

    /// Opens the in-app docs (`help_docs.rs`, written by the ui at launch):
    /// the first page, with the folder's tree beside it as the contents.
    /// Focuses the docs card instead when one is already open.
    pub fn open_docs(&mut self, after: Option<&str>) -> Option<String> {
        let dir = crate::help_docs::docs_dir().to_string_lossy().into_owned();
        let existing = self
            .here()
            .into_iter()
            .find(|c| {
                c.kind == crate::saved_layout::CardKind::Editor
                    && c.root.as_deref() == Some(dir.as_str())
            })
            .map(|c| c.id.clone());
        existing.or_else(|| {
            let first = crate::help_docs::docs_dir().join(crate::help_docs::FIRST_PAGE);
            self.open_in_card(
                crate::ift::OpenPlan::Editor {
                    cwd: dir.clone(),
                    path: Some(first.to_string_lossy().into_owned()),
                    root: Some(dir.clone()),
                    line: None,
                },
                after,
            )
        })
    }

    /// Opens the welcome card (`welcome::welcome_path`, written by the ui at
    /// launch) beside `after`, or focuses it when one is already open.
    pub fn open_welcome(&mut self, after: Option<&str>) -> Option<String> {
        self.open_page(crate::welcome::welcome_path(), after)
    }

    /// Opens the changelog card (`changelog::changelog_path`, written by the
    /// ui at launch) beside `after`, or focuses it when one is already open.
    pub fn open_changelog(&mut self, after: Option<&str>) -> Option<String> {
        self.open_page(crate::changelog::changelog_path(), after)
    }

    /// A Page card on `path` beside `after`, or the one already open on it.
    fn open_page(&mut self, path: std::path::PathBuf, after: Option<&str>) -> Option<String> {
        let path = path.to_string_lossy().into_owned();
        let existing = self
            .here()
            .into_iter()
            .find(|c| {
                c.kind == crate::saved_layout::CardKind::Page
                    && c.path.as_deref() == Some(path.as_str())
            })
            .map(|c| c.id.clone());
        existing.or_else(|| {
            // A Page, not a read-only editor: it never takes the keyboard,
            // which a newcomer clicking it needs, while the docs keep an
            // editor's keys (#41, #42).
            let cwd = self.start_dir.clone();
            self.open_in_card(crate::ift::OpenPlan::Page { cwd, path }, after)
        })
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;
    use crate::grid::{Rect, Size};

    pub(super) fn host_model() -> Model {
        let mut m = Model::new();
        m.view_size = Size { w: 1600., h: 1000. };
        m.home = "/Users/me".into();
        m.start_dir = "/Users/me".into();
        m.load_layout(None);
        m.first_run = false;
        m
    }

    pub(super) fn add(m: &mut Model, rect: Rect) -> String {
        let ws = m.active_workspace.clone();
        m.add_card(
            "/Users/me",
            NewCard {
                rect: Some(rect),
                workspace_id: ws,
                ..Default::default()
            },
        )
    }

    pub(super) fn rect(x: f64, y: f64) -> Rect {
        Rect {
            x,
            y,
            w: 800.,
            h: 600.,
        }
    }

    #[test]
    fn the_first_snapshot_makes_the_hosts_cards_and_never_saves() {
        let mut host = host_model();
        let a = add(&mut host, rect(0., 0.));
        let b = add(&mut host, rect(900., 0.));
        let text = host.save_text().unwrap();

        let mut viewer = Model::new();
        viewer.apply_snapshot(&text).unwrap();
        let ids: Vec<&str> = viewer.cards.iter().map(|c| c.id.as_str()).collect();
        assert!(ids.contains(&a.as_str()) && ids.contains(&b.as_str()));
        assert!(viewer.read_only);
        assert!(
            viewer.save_text().is_none(),
            "a viewer never writes a canvas"
        );
    }

    #[test]
    fn a_later_snapshot_keeps_ids_and_follows_the_host() {
        let mut host = host_model();
        let a = add(&mut host, rect(0., 0.));
        let b = add(&mut host, rect(900., 0.));
        let mut viewer = Model::new();
        viewer.apply_snapshot(&host.save_text().unwrap()).unwrap();

        // The host moves a, closes b and opens c.
        host.card_mut(&a).unwrap().rect = rect(50., 60.);
        host.card_mut(&a).unwrap().title = "renamed".into();
        host.remove_card(&b);
        let c = add(&mut host, rect(900., 700.));
        viewer.apply_snapshot(&host.save_text().unwrap()).unwrap();

        assert_eq!(viewer.card(&a).unwrap().rect, rect(50., 60.));
        assert_eq!(viewer.card(&a).unwrap().title, "renamed");
        assert!(viewer.card(&b).is_none(), "a card the host closed goes");
        assert!(viewer.card(&c).is_some(), "a card the host opened comes");
    }

    #[test]
    fn the_viewer_keeps_its_own_viewport_and_focus() {
        let mut host = host_model();
        let a = add(&mut host, rect(0., 0.));
        let b = add(&mut host, rect(900., 0.));
        let mut viewer = Model::new();
        viewer.apply_snapshot(&host.save_text().unwrap()).unwrap();
        viewer.selection.focused_id = Some(b.clone());
        let own = viewer.viewport;
        viewer.workspaces[0].viewport.x = 123.;

        host.viewport.x = 5000.;
        host.card_mut(&a).unwrap().rect = rect(10., 10.);
        viewer.apply_snapshot(&host.save_text().unwrap()).unwrap();

        assert_eq!(
            viewer.viewport, own,
            "the host's pan does not move the viewer"
        );
        assert_eq!(viewer.workspaces[0].viewport.x, 123.);
        assert_eq!(viewer.selection.focused_id, Some(b));
    }

    #[test]
    fn the_hosts_agent_colours_reach_the_viewer_and_unknown_words_are_no_state() {
        use crate::agent_state::AgentState;
        let mut host = host_model();
        let a = add(&mut host, rect(0., 0.));
        let b = add(&mut host, rect(900., 0.));
        host.card_mut(&a).unwrap().agent = AgentState::Waiting;
        host.card_mut(&b).unwrap().agent = AgentState::Done;
        let mut viewer = Model::new();
        viewer.apply_snapshot(&host.save_text().unwrap()).unwrap();

        viewer.apply_agent_states(&host.agent_states_text());
        assert_eq!(viewer.card(&a).unwrap().agent, AgentState::Waiting);
        assert_eq!(viewer.card(&b).unwrap().agent, AgentState::Done);

        // A newer host's new word, and a card it stopped mentioning.
        viewer.apply_agent_states(&format!("{{\"{a}\":\"brand-new\"}}"));
        assert_eq!(viewer.card(&a).unwrap().agent, AgentState::None);
        assert_eq!(viewer.card(&b).unwrap().agent, AgentState::None);
        // Garbage changes nothing.
        viewer.card_mut(&a).unwrap().agent = AgentState::Working;
        viewer.apply_agent_states("not json");
        assert_eq!(viewer.card(&a).unwrap().agent, AgentState::Working);
    }

    pub(super) fn editor_card(m: &mut Model, rect: Rect) -> String {
        use crate::saved_layout::CardKind;
        let ws = m.active_workspace.clone();
        m.add_card(
            "/Users/me",
            NewCard {
                rect: Some(rect),
                workspace_id: ws,
                kind: CardKind::Editor,
                path: Some("/Users/me/notes.rs".into()),
                ..Default::default()
            },
        )
    }

    /// A host with two terminals and an editor, and a viewer that has applied
    /// its canvas. Returns (host, viewer, term a, term b, editor).
    pub(super) fn host_and_viewer() -> (Model, Model, String, String, String) {
        let mut host = host_model();
        let a = add(&mut host, rect(0., 0.));
        let b = add(&mut host, rect(900., 0.));
        let e = editor_card(&mut host, rect(0., 700.));
        let mut viewer = Model::new();
        let text = host.save_text().unwrap();
        // The host publishes it, and the viewer applies it: its edits name
        // this revision.
        let rev = host.record_published(&text);
        viewer.apply_snapshot(&text).unwrap();
        viewer.layout_rev = rev;
        (host, viewer, a, b, e)
    }

    #[test]
    fn a_card_that_is_not_a_terminal_is_a_real_card_in_a_viewer_and_goes_back_up_whole() {
        use crate::saved_layout::CardKind;
        let (mut host, mut viewer, _a, _b, e) = host_and_viewer();
        // It is a card here: it moves like one.
        let card = viewer
            .card(&e)
            .expect("an editor slot is a card in a viewer");
        assert_eq!(card.kind, CardKind::Editor);
        viewer.card_mut(&e).unwrap().rect = rect(50., 760.);
        // And it goes up with its path intact; the host moves it and keeps it.
        let up = viewer.layout_snapshot();
        assert_eq!(
            host.apply_remote_layout(&up, viewer.layout_rev, &viewer.closed_ids()),
            Ok(RemoteApply::Applied)
        );
        let on_host = host.card(&e).expect("the editor is still on the host");
        assert_eq!(on_host.rect, rect(50., 760.));
        assert_eq!(on_host.path.as_deref(), Some("/Users/me/notes.rs"));
    }

    #[test]
    fn closed_in_the_viewer_is_closed_on_the_host() {
        let (mut host, mut viewer, a, b, e) = host_and_viewer();
        viewer.close_card(&b, false);
        viewer.close_card(&e, false);
        let up = viewer.layout_snapshot();
        assert_eq!(
            host.apply_remote_layout(&up, viewer.layout_rev, &viewer.closed_ids()),
            Ok(RemoteApply::Applied)
        );
        assert!(host.card(&a).is_some());
        assert!(
            host.card(&b).is_none(),
            "the host closed it by its own close"
        );
        assert!(host.card(&e).is_none(), "a slot closes too");
    }

    #[test]
    fn made_in_the_viewer_is_a_new_terminal_on_the_host_and_never_an_editor() {
        use crate::saved_layout::CardKind;
        let (mut host, mut viewer, _a, _b, _e) = host_and_viewer();
        let made = add(&mut viewer, rect(1800., 0.));
        // A viewer cannot name a file on the host: an editor it makes is dropped.
        let ws = viewer.active_workspace.clone();
        let phantom = viewer.add_card(
            "/Users/me",
            NewCard {
                rect: Some(rect(1800., 700.)),
                workspace_id: ws,
                kind: CardKind::Editor,
                path: Some("/Users/viewer/only.rs".into()),
                ..Default::default()
            },
        );
        let up = viewer.layout_snapshot();
        assert_eq!(
            host.apply_remote_layout(&up, viewer.layout_rev, &viewer.closed_ids()),
            Ok(RemoteApply::Applied)
        );
        let new = host.card(&made).expect("a normal new card on the host");
        assert_eq!(new.kind, CardKind::Terminal);
        assert_eq!(new.rect, rect(1800., 0.));
        assert!(
            new.session.is_none(),
            "the host's reconcile starts its shell"
        );
        assert!(host.card(&phantom).is_none());
        // Its number is the host's: nobody else on the host has it.
        let same = host.cards.iter().filter(|c| c.number == new.number).count();
        assert_eq!(same, 1, "number {} is unique on the host", new.number);
    }

    #[test]
    fn a_host_with_no_cards_is_a_canvas_a_viewer_can_join_and_make_its_first_card_on() {
        // A fresh Linux server: no shells, so no cards; the canvas is real.
        let mut host = host_model();
        let text = host.save_text().expect("an empty canvas still saves");
        let rev = host.record_published(&text);
        let mut viewer = Model::new();
        viewer
            .apply_snapshot(&text)
            .expect("a viewer reads a canvas with no cards");
        viewer.layout_rev = rev;
        assert!(viewer.cards.is_empty());
        // Cmd+T in the empty viewer, sent up: the host makes the first card.
        let first = add(&mut viewer, rect(25., 25.));
        let up = viewer.layout_snapshot();
        assert_eq!(
            host.apply_remote_layout(&up, viewer.layout_rev, &viewer.closed_ids()),
            Ok(RemoteApply::Applied),
            "an edit on an empty canvas is not stale"
        );
        assert!(host.card(&first).is_some(), "the host has the card");
        // And closing the last card sends a canvas with none, which is read.
        let text = host.save_text().unwrap();
        let rev = host.record_published(&text);
        viewer.apply_snapshot(&text).unwrap();
        viewer.layout_rev = rev;
        viewer.close_card(&first, false);
        let up = viewer.layout_snapshot();
        assert_eq!(
            host.apply_remote_layout(&up, viewer.layout_rev, &viewer.closed_ids()),
            Ok(RemoteApply::Applied)
        );
        assert!(
            host.card(&first).is_none(),
            "the last card closed on the host"
        );
    }

    #[test]
    fn a_card_made_in_the_viewer_can_be_closed_there_afterwards() {
        let (mut host, mut viewer, _a, _b, _e) = host_and_viewer();
        // Made in the viewer (Cmd+D) and sent up on the revision it had.
        let made = add(&mut viewer, rect(1800., 0.));
        let up = viewer.layout_snapshot();
        assert_eq!(
            host.apply_remote_layout(&up, viewer.layout_rev, &viewer.closed_ids()),
            Ok(RemoteApply::Applied)
        );
        // The host publishes its canvas; the viewer applies it and takes the
        // revision, as `drain_canvas` does.
        let text = host.save_text().unwrap();
        let rev = host.record_published(&text);
        viewer.apply_snapshot(&text).unwrap();
        viewer.layout_rev = rev;
        assert!(
            viewer.card(&made).is_some(),
            "the card is still the viewer's"
        );
        // Closed in the viewer (Cmd+W), sent up.
        viewer.close_card(&made, false);
        let up = viewer.layout_snapshot();
        assert_eq!(
            host.apply_remote_layout(&up, viewer.layout_rev, &viewer.closed_ids()),
            Ok(RemoteApply::Applied)
        );
        assert!(host.card(&made).is_none(), "the host closed it too");
    }

    #[test]
    fn an_edit_sent_before_a_snapshot_lands_survives_that_snapshot() {
        let (mut host, mut viewer, a, b, _e) = host_and_viewer();
        let base = viewer.layout_rev;
        // The viewer closes a card and moves another; the 500 ms debounce has
        // not fired when the host's next canvas (made before it heard of
        // this) arrives. The app sends first, on the revision it edited.
        viewer.close_card(&b, false);
        viewer.card_mut(&a).unwrap().rect = rect(60., 70.);
        let up = viewer.layout_snapshot();
        // What was sent names the close; it is fixed at send time.
        let sent_closed = viewer.closed_ids();
        // The host changed something else meanwhile and published it.
        host.card_mut(&_e).unwrap().title = "agent".into();
        let text = host.save_text().unwrap();
        let rev = host.record_published(&text);
        // The snapshot lands on the viewer: the close and the move stay
        // (#609: the card does not flash back, the second Cmd+W is not
        // needed)...
        viewer.apply_snapshot(&text).unwrap();
        viewer.layout_rev = rev;
        assert!(viewer.card(&b).is_none());
        // ...but the sent copy reaches the host, which applies it, and the
        // canvas it publishes next has the edit.
        assert_eq!(
            host.apply_remote_layout(&up, base, &sent_closed),
            Ok(RemoteApply::Applied)
        );
        let text = host.save_text().unwrap();
        let rev = host.record_published(&text);
        viewer.apply_snapshot(&text).unwrap();
        viewer.layout_rev = rev;
        assert!(viewer.card(&b).is_none(), "closed, on both");
        assert_eq!(viewer.card(&a).unwrap().rect, rect(60., 70.));
        assert_eq!(
            host.card(&_e).unwrap().title,
            "agent",
            "the host's change stands"
        );
    }

    #[test]
    fn moved_renamed_and_grouped_in_the_viewer_is_so_on_the_host() {
        let (mut host, mut viewer, a, b, _e) = host_and_viewer();
        viewer.card_mut(&a).unwrap().rect = rect(25., 40.);
        viewer.card_mut(&a).unwrap().title = "build".into();
        viewer.groups.push(crate::model::Group {
            id: "g1".into(),
            name: "pair".into(),
        });
        viewer.card_mut(&a).unwrap().group_id = Some("g1".into());
        viewer.card_mut(&b).unwrap().group_id = Some("g1".into());
        let up = viewer.layout_snapshot();
        assert_eq!(
            host.apply_remote_layout(&up, viewer.layout_rev, &viewer.closed_ids()),
            Ok(RemoteApply::Applied)
        );
        assert_eq!(host.card(&a).unwrap().rect, rect(25., 40.));
        assert_eq!(host.card(&a).unwrap().title, "build");
        assert_eq!(host.card(&a).unwrap().group_id.as_deref(), Some("g1"));
        assert_eq!(host.card(&b).unwrap().group_id.as_deref(), Some("g1"));
        assert!(host.groups.iter().any(|g| g.id == "g1"));
    }

    #[test]
    fn a_busy_host_is_never_reverted_by_a_viewers_unrelated_edit() {
        let (mut host, mut viewer, a, b, _e) = host_and_viewer();
        // The host changes things the viewer never saw and has not published:
        // an agent renames a card, the user moves another.
        host.card_mut(&a).unwrap().title = "agent renamed me".into();
        host.card_mut(&b).unwrap().rect = rect(333., 444.);
        host.dirty_layout = true;
        // Meanwhile the viewer only moves a third card.
        let e = viewer
            .cards
            .iter()
            .find(|c| c.kind != crate::saved_layout::CardKind::Terminal)
            .map(|c| c.id.clone());
        let moved = e.unwrap_or_else(|| a.clone());
        viewer.card_mut(&moved).unwrap().rect = rect(70., 80.);
        let up = viewer.layout_snapshot();
        assert_eq!(
            host.apply_remote_layout(&up, viewer.layout_rev, &viewer.closed_ids()),
            Ok(RemoteApply::Applied),
            "an edit is never refused for arriving over a host change"
        );
        assert_eq!(
            host.card(&moved).unwrap().rect,
            rect(70., 80.),
            "the edit landed"
        );
        assert_eq!(
            host.card(&b).unwrap().rect,
            rect(333., 444.),
            "the host's move stands"
        );
        if moved != a {
            assert_eq!(
                host.card(&a).unwrap().title,
                "agent renamed me",
                "so does its rename"
            );
        }
    }

    #[test]
    fn where_both_changed_the_same_field_the_viewer_wins_and_the_rest_is_the_hosts() {
        let (mut host, mut viewer, a, _b, _e) = host_and_viewer();
        host.card_mut(&a).unwrap().rect = rect(1., 1.);
        host.card_mut(&a).unwrap().title = "the host's title".into();
        viewer.card_mut(&a).unwrap().rect = rect(2., 2.);
        let up = viewer.layout_snapshot();
        host.apply_remote_layout(&up, viewer.layout_rev, &viewer.closed_ids())
            .unwrap();
        assert_eq!(
            host.card(&a).unwrap().rect,
            rect(2., 2.),
            "the later writer wins a field"
        );
        assert_eq!(
            host.card(&a).unwrap().title,
            "the host's title",
            "a field it did not touch stays"
        );
    }

    #[test]
    fn an_edit_made_on_a_canvas_the_host_no_longer_remembers_is_resynced() {
        let (mut host, mut viewer, a, b, _e) = host_and_viewer();
        viewer.close_card(&b, false);
        let up = viewer.layout_snapshot();
        assert_eq!(
            host.apply_remote_layout(&up, 9999, &viewer.closed_ids()),
            Ok(RemoteApply::Stale)
        );
        assert!(host.card(&b).is_some(), "nothing was closed");
        assert!(host.card(&a).is_some());
    }

    #[test]
    fn a_viewers_edit_leaves_the_hosts_own_view_alone() {
        let (mut host, mut viewer, a, b, _e) = host_and_viewer();
        host.viewport.x = 321.;
        host.selection.focused_id = Some(b.clone());
        viewer.viewport.x = 999.;
        viewer.selection.focused_id = Some(a.clone());
        viewer.card_mut(&a).unwrap().rect = rect(5., 5.);
        let up = viewer.layout_snapshot();
        host.apply_remote_layout(&up, viewer.layout_rev, &viewer.closed_ids())
            .unwrap();
        assert_eq!(host.viewport.x, 321., "the viewer's pan is not the host's");
        assert_eq!(host.selection.focused_id, Some(b), "nor its focus");
    }

    #[test]
    fn an_applied_edit_makes_the_host_publish_and_a_viewer_never_saves() {
        let (mut host, mut viewer, a, _b, _e) = host_and_viewer();
        viewer.card_mut(&a).unwrap().rect = rect(1., 1.);
        let up = viewer.layout_snapshot();
        assert!(!host.dirty_layout);
        host.apply_remote_layout(&up, viewer.layout_rev, &viewer.closed_ids())
            .unwrap();
        assert!(
            host.dirty_layout,
            "the host's next save is the new revision"
        );
        assert!(
            viewer.save_text().is_none(),
            "a viewer writes nothing of its own"
        );
    }

    #[test]
    fn a_host_with_no_terminals_still_sets_the_first_view_once() {
        use crate::saved_layout::CardKind;
        let mut host = host_model();
        let ws = host.active_workspace.clone();
        host.add_card(
            "/Users/me",
            NewCard {
                rect: Some(rect(0., 0.)),
                workspace_id: ws,
                kind: CardKind::Page,
                path: Some("/Users/me/x.md".into()),
                ..Default::default()
            },
        );
        host.viewport.x = 700.;
        let mut viewer = Model::new();
        viewer.apply_snapshot(&host.save_text().unwrap()).unwrap();
        assert_eq!(
            viewer.viewport.x, 700.,
            "the first snapshot sets where the viewer looks"
        );
        viewer.viewport.x = 5.;
        host.viewport.x = 900.;
        viewer.apply_snapshot(&host.save_text().unwrap()).unwrap();
        assert_eq!(
            viewer.viewport.x, 5.,
            "after that the view is the viewer's own"
        );
    }

    #[test]
    fn a_snapshot_from_a_newer_build_is_refused_with_a_sentence() {
        let mut viewer = Model::new();
        let err = viewer
            .apply_snapshot("{\"version\": 999999, \"cards\": []}")
            .unwrap_err();
        assert!(err.contains("newer than this one"), "{err}");
    }
}

#[cfg(test)]
mod agent_states_text_tests {
    use super::snapshot_tests::{add, editor_card, host_and_viewer, host_model, rect};
    use super::*;
    use crate::agent_state::AgentState;
    use crate::grid::Size;

    fn one_card() -> (Model, String) {
        let mut m = Model::new();
        m.view_size = Size { w: 1600., h: 1000. };
        m.load_layout(None);
        let ws = m.active_workspace.clone();
        let id = m.add_card(
            "/",
            NewCard {
                workspace_id: ws,
                ..Default::default()
            },
        );
        m.effects.clear();
        (m, id)
    }

    fn pushes(m: &mut Model) -> Vec<crate::push_notify::Push> {
        std::mem::take(&mut m.effects)
            .into_iter()
            .flat_map(|e| match e {
                crate::model::Effect::PushNotify { pushes, .. } => pushes,
                _ => vec![],
            })
            .collect()
    }

    #[test]
    fn push_tick_sends_nothing_for_what_was_there_at_the_first_look() {
        let (mut m, id) = one_card();
        m.app_active = false;
        m.card_mut(&id).unwrap().agent = AgentState::Waiting;
        m.push_tick(0.0);
        assert!(pushes(&mut m).is_empty());
        m.push_tick(0.0);
        assert!(
            pushes(&mut m).is_empty(),
            "same state twice is not a change"
        );
    }

    #[test]
    fn push_tick_sends_one_push_when_a_card_changes_to_waiting() {
        let (mut m, id) = one_card();
        m.app_active = false;
        m.push_tick(0.0);
        let number = m.card_mut(&id).unwrap().number;
        m.card_mut(&id).unwrap().agent = AgentState::Waiting;
        m.push_tick(0.0);
        m.push_tick(crate::push_notify::WAITING_HOLD_SECS);
        let got = pushes(&mut m);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].message, "Waiting on you");
        assert!(got[0].title.contains(&number.to_string()));
        m.push_tick(0.0);
        assert!(pushes(&mut m).is_empty());
    }

    #[test]
    fn push_tick_stays_quiet_while_the_window_is_focused_and_does_not_replay() {
        let (mut m, id) = one_card();
        m.app_active = true;
        m.push_tick(0.0);
        m.card_mut(&id).unwrap().agent = AgentState::Failed;
        m.push_tick(0.0);
        assert!(pushes(&mut m).is_empty());
        m.app_active = false;
        m.push_tick(0.0);
        assert!(pushes(&mut m).is_empty(), "the failure was already seen");
        m.config.notify.skip_when_focused = false;
        m.app_active = true;
        m.card_mut(&id).unwrap().agent = AgentState::Done;
        m.push_tick(0.0);
        m.push_tick(crate::push_notify::DONE_HOLD_SECS);
        assert_eq!(pushes(&mut m).len(), 1);
    }

    #[test]
    fn push_tick_holds_a_done_back_and_a_new_turn_cancels_it() {
        let hold = crate::push_notify::DONE_HOLD_SECS;
        let (mut m, id) = one_card();
        m.app_active = false;
        m.card_mut(&id).unwrap().agent = AgentState::Working;
        m.push_tick(0.0);
        // Stop at the end of a turn that waits for subagents, then the next
        // turn starts before the hold is over: no push, no listed card.
        m.card_mut(&id).unwrap().agent = AgentState::Done;
        m.push_tick(1.0);
        m.push_tick(1.0 + hold / 2.0);
        assert!(pushes(&mut m).is_empty());
        m.card_mut(&id).unwrap().agent = AgentState::Working;
        m.push_tick(1.0 + hold - 1.0);
        m.card_mut(&id).unwrap().agent = AgentState::Done;
        m.push_tick(100.0);
        m.push_tick(100.0 + hold - 1.0);
        assert!(pushes(&mut m).is_empty(), "the hold starts again");
        // Stop with nothing after it: one push once the hold is over.
        m.push_tick(100.0 + hold);
        assert_eq!(pushes(&mut m).len(), 1);
        m.push_tick(200.0);
        assert!(pushes(&mut m).is_empty(), "sent once");
    }

    #[test]
    fn push_tick_does_not_hold_a_done_seen_at_the_first_look() {
        let (mut m, id) = one_card();
        m.app_active = false;
        m.card_mut(&id).unwrap().agent = AgentState::Done;
        m.push_tick(0.0);
        m.push_tick(crate::push_notify::DONE_HOLD_SECS * 2.0);
        assert!(pushes(&mut m).is_empty());
        assert!(m.held_since.is_empty());
    }

    // #858: Claude's PermissionRequest turns a card waiting at once, so a
    // waiting is held back for the phone as the 6 s Notification lag used to.
    #[test]
    fn push_tick_sends_nothing_for_a_prompt_answered_within_the_hold() {
        let hold = crate::push_notify::WAITING_HOLD_SECS;
        let (mut m, id) = one_card();
        m.app_active = false;
        m.card_mut(&id).unwrap().agent = AgentState::Working;
        m.push_tick(0.0);
        m.card_mut(&id).unwrap().agent = AgentState::Waiting;
        m.push_tick(1.0);
        m.push_tick(1.0 + hold - 0.5);
        m.card_mut(&id).unwrap().agent = AgentState::Working;
        m.push_tick(1.0 + hold);
        m.push_tick(100.0);
        assert!(pushes(&mut m).is_empty());
        assert!(
            relays(&mut m).iter().all(|(a, _)| a.is_none()),
            "no relay alert either"
        );
    }

    #[test]
    fn push_tick_sends_one_push_for_a_prompt_left_past_the_hold() {
        let hold = crate::push_notify::WAITING_HOLD_SECS;
        let (mut m, id) = one_card();
        m.app_active = false;
        m.card_mut(&id).unwrap().agent = AgentState::Working;
        m.push_tick(0.0);
        m.card_mut(&id).unwrap().agent = AgentState::Waiting;
        m.push_tick(1.0);
        assert!(pushes(&mut m).is_empty());
        m.push_tick(1.0 + hold);
        assert_eq!(pushes(&mut m).len(), 1);
        m.push_tick(60.0);
        assert!(pushes(&mut m).is_empty(), "sent once");
    }

    #[test]
    fn push_tick_a_held_waiting_then_failed_pushes_at_once_and_then_done_is_held() {
        let (mut m, id) = one_card();
        m.app_active = false;
        m.card_mut(&id).unwrap().agent = AgentState::Working;
        m.push_tick(0.0);
        m.card_mut(&id).unwrap().agent = AgentState::Waiting;
        m.push_tick(1.0);
        // Failed has no hold: it goes out at once, as before.
        m.card_mut(&id).unwrap().agent = AgentState::Failed;
        m.push_tick(2.0);
        assert_eq!(pushes(&mut m).len(), 1);
        // Waiting held, then done: the done hold starts from the done.
        m.card_mut(&id).unwrap().agent = AgentState::Working;
        m.push_tick(10.0);
        m.card_mut(&id).unwrap().agent = AgentState::Waiting;
        m.push_tick(11.0);
        m.card_mut(&id).unwrap().agent = AgentState::Done;
        m.push_tick(12.0);
        m.push_tick(11.0 + crate::push_notify::DONE_HOLD_SECS);
        assert!(pushes(&mut m).is_empty(), "the done hold counts from 12 s");
        m.push_tick(12.0 + crate::push_notify::DONE_HOLD_SECS);
        assert_eq!(pushes(&mut m).len(), 1);
    }

    #[test]
    fn push_tick_does_not_hold_a_waiting_seen_at_the_first_look() {
        let (mut m, id) = one_card();
        m.app_active = false;
        m.card_mut(&id).unwrap().agent = AgentState::Waiting;
        m.push_tick(0.0);
        m.push_tick(crate::push_notify::WAITING_HOLD_SECS * 2.0);
        assert!(pushes(&mut m).is_empty());
        assert!(m.held_since.is_empty());
    }

    fn relays(
        m: &mut Model,
    ) -> Vec<(
        Option<crate::push_notify::RelayAlert>,
        Vec<crate::push_notify::ColouredCard>,
    )> {
        std::mem::take(&mut m.effects)
            .into_iter()
            .filter_map(|e| match e {
                crate::model::Effect::PushRelay { alert, cards, .. } => Some((alert, cards)),
                _ => None,
            })
            .collect()
    }

    fn second_card(m: &mut Model) -> String {
        let ws = m.active_workspace.clone();
        let id = m.add_card(
            "/",
            NewCard {
                workspace_id: ws,
                ..Default::default()
            },
        );
        m.effects.clear();
        id
    }

    #[test]
    fn push_tick_emits_a_relay_alert_with_the_full_coloured_list() {
        let (mut m, a) = one_card();
        let b = second_card(&mut m);
        m.app_active = false;
        m.card_mut(&a).unwrap().agent = AgentState::Done;
        m.push_tick(10.0);
        m.card_mut(&b).unwrap().agent = AgentState::Waiting;
        m.push_tick(20.0);
        m.push_tick(20.0 + crate::push_notify::WAITING_HOLD_SECS);
        let got = relays(&mut m);
        assert_eq!(got.len(), 1);
        let (alert, cards) = &got[0];
        let alert = alert.as_ref().expect("an alert");
        assert_eq!(alert.state, AgentState::Waiting);
        assert_eq!(alert.number, m.card_mut(&b).unwrap().number);
        let ws_name = m.workspaces[0].name.clone();
        assert!(!ws_name.is_empty());
        assert_eq!(alert.workspace, ws_name);
        assert_eq!(cards.len(), 2);
        assert!(cards.iter().all(|c| c.workspace == ws_name));
    }

    // An unnamed card goes out under its label, the way the Mac shows it, not
    // as an empty title the phone can only call by number; a directory goes
    // as its last segment.
    #[test]
    fn push_tick_names_an_unnamed_card_by_its_label() {
        let (mut m, a) = one_card();
        m.app_active = false;
        let card = m.card_mut(&a).unwrap();
        card.title.clear();
        card.cwd = "/srv/work/acme".into();
        card.agent = AgentState::Working;
        m.push_tick(0.0);
        m.card_mut(&a).unwrap().agent = AgentState::Failed;
        m.push_tick(1.0);
        let effects = m.effects.clone();
        let number = m.card_mut(&a).unwrap().number;
        assert_eq!(pushes(&mut m)[0].title, format!("#{number} acme"));
        m.effects = effects;
        let got = relays(&mut m);
        assert_eq!(got[0].0.as_ref().expect("an alert").card, "acme");
        assert_eq!(got[0].1[0].card, "acme");
    }

    // #655: the phone's list follows `notify.*`. A state whose switch is off
    // is neither a banner nor a row of the widget, and sends nothing at all.
    #[test]
    fn push_tick_a_state_switched_off_is_not_listed_and_sends_nothing() {
        let (mut m, a) = one_card();
        let b = second_card(&mut m);
        m.app_active = false;
        m.config.notify.done = false;
        m.push_tick(0.0);
        m.card_mut(&a).unwrap().agent = AgentState::Done;
        m.push_tick(10.0);
        m.push_tick(20.0);
        assert!(
            relays(&mut m).is_empty(),
            "a done card with done off: nothing"
        );
        // A waiting card still alerts, and the list holds it but not the done one.
        m.card_mut(&b).unwrap().agent = AgentState::Waiting;
        m.push_tick(30.0);
        m.push_tick(30.0 + crate::push_notify::WAITING_HOLD_SECS);
        let got = relays(&mut m);
        assert_eq!(got.len(), 1);
        let cards = &got[0].1;
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].id, b);
        // The done card going back to working was never listed: no drop.
        m.card_mut(&a).unwrap().agent = AgentState::Working;
        m.push_tick(40.0);
        m.push_tick(50.0);
        assert!(relays(&mut m).is_empty());
    }

    // `skipWhenFocused` holds banners back, not the list: it is about noise,
    // not about what leaves the Mac. The refresh still goes, as a list only.
    #[test]
    fn push_tick_a_focused_window_holds_the_alert_but_not_the_list() {
        let (mut m, a) = one_card();
        m.app_active = true;
        m.config.notify.skip_when_focused = true;
        m.push_tick(0.0);
        m.card_mut(&a).unwrap().agent = AgentState::Waiting;
        let hold = crate::push_notify::WAITING_HOLD_SECS;
        m.push_tick(10.0);
        m.push_tick(10.0 + hold);
        assert!(relays(&mut m).is_empty(), "no alert while focused");
        m.push_tick(12.0 + hold);
        let got = relays(&mut m);
        assert_eq!(got.len(), 1);
        assert!(got[0].0.is_none(), "a list refresh, not an alert");
        assert_eq!(got[0].1.len(), 1);
    }

    // A card going from a listed state to one whose switch is off leaves the
    // list, so the phone does not show it stuck.
    #[test]
    fn push_tick_a_card_moving_to_a_switched_off_state_is_dropped_from_the_list() {
        let (mut m, a) = one_card();
        m.app_active = false;
        m.config.notify.done = false;
        m.card_mut(&a).unwrap().agent = AgentState::Waiting;
        m.push_tick(0.0);
        m.card_mut(&a).unwrap().agent = AgentState::Done;
        m.push_tick(1.0);
        m.push_tick(3.0);
        let got = relays(&mut m);
        assert_eq!(got.len(), 1);
        assert!(got[0].0.is_none());
        assert!(got[0].1.is_empty(), "the done card is not listed");
    }

    #[test]
    fn push_tick_sets_since_when_the_state_changes_and_keeps_it_after() {
        let (mut m, id) = one_card();
        m.app_active = false;
        m.push_tick(5.0);
        m.card_mut(&id).unwrap().agent = AgentState::Waiting;
        // Listed once the waiting hold is over (#858), and kept after.
        let listed_at = 100.0 + crate::push_notify::WAITING_HOLD_SECS;
        m.push_tick(100.0);
        m.push_tick(listed_at);
        m.push_tick(200.0);
        assert_eq!(m.push_since.get(&id), Some(&listed_at));
        m.effects.clear();
        m.card_mut(&id).unwrap().agent = AgentState::Done;
        m.push_tick(300.0);
        m.push_tick(300.0 + crate::push_notify::DONE_HOLD_SECS);
        let got = relays(&mut m);
        assert_eq!(got[0].1[0].since, 320);
        m.card_mut(&id).unwrap().agent = AgentState::Working;
        m.push_tick(400.0);
        assert!(m.push_since.is_empty(), "no longer coloured, forgotten");
    }

    #[test]
    fn push_tick_drop_only_is_debounced() {
        let (mut m, id) = one_card();
        m.app_active = false;
        m.card_mut(&id).unwrap().agent = AgentState::Waiting;
        m.push_tick(0.0);
        m.card_mut(&id).unwrap().agent = AgentState::Working;
        m.push_tick(0.0);
        assert!(relays(&mut m).is_empty());
        m.push_tick(1.0);
        assert!(relays(&mut m).is_empty());
        m.push_tick(1.6);
        let got = relays(&mut m);
        assert_eq!(got.len(), 1);
        assert!(got[0].0.is_none());
        assert!(got[0].1.is_empty());
        m.push_tick(3.0);
        assert!(relays(&mut m).is_empty(), "sent once");
    }

    #[test]
    fn push_tick_an_alert_clears_a_pending_drop() {
        let (mut m, a) = one_card();
        let b = second_card(&mut m);
        m.app_active = false;
        m.card_mut(&a).unwrap().agent = AgentState::Waiting;
        m.push_tick(0.0);
        m.card_mut(&a).unwrap().agent = AgentState::Working;
        m.push_tick(0.0);
        assert!(relays(&mut m).is_empty());
        m.card_mut(&b).unwrap().agent = AgentState::Failed;
        m.push_tick(1.0);
        let got = relays(&mut m);
        assert_eq!(got.len(), 1);
        assert!(got[0].0.is_some());
        m.push_tick(2.0);
        assert!(relays(&mut m).is_empty(), "no drop-only after the alert");
    }

    #[test]
    fn push_tick_a_second_drop_keeps_the_first_due() {
        let (mut m, a) = one_card();
        let b = second_card(&mut m);
        m.app_active = false;
        m.card_mut(&a).unwrap().agent = AgentState::Waiting;
        m.card_mut(&b).unwrap().agent = AgentState::Waiting;
        m.push_tick(0.0);
        m.card_mut(&a).unwrap().agent = AgentState::Working;
        m.push_tick(0.0);
        m.card_mut(&b).unwrap().agent = AgentState::Working;
        m.push_tick(1.0);
        assert!(relays(&mut m).is_empty());
        m.push_tick(1.6);
        let got = relays(&mut m);
        assert_eq!(got.len(), 1);
        assert!(got[0].0.is_none());
    }

    #[test]
    fn push_tick_focused_sends_drop_only_not_alert_and_advances_prev() {
        let (mut m, id) = one_card();
        m.app_active = true;
        m.push_tick(0.0);
        m.card_mut(&id).unwrap().agent = AgentState::Failed;
        m.push_tick(0.0);
        assert!(relays(&mut m).is_empty());
        m.push_tick(2.0);
        let got = relays(&mut m);
        assert_eq!(got.len(), 1);
        assert!(got[0].0.is_none(), "focused: no alert");
        assert_eq!(got[0].1.len(), 1, "the list still has the failed card");
        m.app_active = false;
        m.push_tick(3.0);
        m.push_tick(5.0);
        assert!(relays(&mut m).is_empty(), "the failure was already seen");
    }

    #[test]
    fn push_tick_honours_the_three_switches_for_relay_alerts() {
        let (mut m, id) = one_card();
        m.app_active = false;
        m.config.notify.waiting = false;
        m.config.notify.failed = false;
        m.config.notify.done = false;
        m.push_tick(0.0);
        for s in [AgentState::Waiting, AgentState::Failed, AgentState::Done] {
            m.card_mut(&id).unwrap().agent = s;
            m.push_tick(0.0);
            assert!(
                relays(&mut m).iter().all(|(a, _)| a.is_none()),
                "{s:?} is off"
            );
        }
        m.config.notify.failed = true;
        m.card_mut(&id).unwrap().agent = AgentState::Working;
        m.push_tick(0.0);
        m.card_mut(&id).unwrap().agent = AgentState::Failed;
        m.push_tick(0.0);
        let got = relays(&mut m);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0.as_ref().unwrap().state, AgentState::Failed);
    }

    #[test]
    fn push_tick_done_only_after_working_for_relay() {
        // Same gate as ntfy: a card is a change when its state differs from
        // the last look, so done after working alerts and done twice does not.
        let (mut m, id) = one_card();
        m.app_active = false;
        m.card_mut(&id).unwrap().agent = AgentState::Working;
        m.push_tick(0.0);
        m.card_mut(&id).unwrap().agent = AgentState::Done;
        m.push_tick(1.0);
        assert!(relays(&mut m).is_empty(), "held back (#674)");
        m.push_tick(1.0 + crate::push_notify::DONE_HOLD_SECS);
        let got = relays(&mut m);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0.as_ref().unwrap().state, AgentState::Done);
        m.push_tick(30.0);
        m.push_tick(35.0);
        assert!(relays(&mut m).is_empty());
    }

    #[test]
    fn push_tick_follows_the_three_state_switches() {
        let (mut m, id) = one_card();
        m.app_active = false;
        m.config.notify.done = false;
        m.push_tick(0.0);
        m.card_mut(&id).unwrap().agent = AgentState::Done;
        m.push_tick(0.0);
        assert!(pushes(&mut m).is_empty());
        m.card_mut(&id).unwrap().agent = AgentState::Working;
        m.push_tick(0.0);
        m.card_mut(&id).unwrap().agent = AgentState::Failed;
        m.push_tick(0.0);
        assert_eq!(pushes(&mut m).len(), 1);
    }

    #[test]
    fn only_cards_with_a_state_are_listed_by_name() {
        let mut m = Model::new();
        m.view_size = Size { w: 1600., h: 1000. };
        m.load_layout(None);
        let ws = m.active_workspace.clone();
        let quiet = m.add_card(
            "/",
            NewCard {
                workspace_id: ws.clone(),
                ..Default::default()
            },
        );
        let busy = m.add_card(
            "/",
            NewCard {
                workspace_id: ws.clone(),
                ..Default::default()
            },
        );
        let asking = m.add_card(
            "/",
            NewCard {
                workspace_id: ws,
                ..Default::default()
            },
        );
        m.card_mut(&busy).unwrap().agent = AgentState::Working;
        m.card_mut(&asking).unwrap().agent = AgentState::Waiting;
        let v: serde_json::Value = serde_json::from_str(&m.agent_states_text()).unwrap();
        assert_eq!(v[&busy], "working");
        assert_eq!(v[&asking], "waiting");
        assert!(
            v.get(&quiet).is_none(),
            "a card with no state is not listed"
        );
    }

    /// A host with a terminal and a cover over it (an `ift` waiting on it),
    /// and a viewer that has applied the published canvas.
    fn host_with_cover() -> (Model, Model, String, String, u64) {
        let mut host = host_model();
        let term = add(&mut host, rect(0., 0.));
        let cover = editor_card(&mut host, rect(0., 0.));
        host.covers.insert(cover.clone(), term.clone());
        host.edit_waiters.insert(cover.clone(), 7);
        let text = host.publish_text().unwrap();
        let rev = host.record_published(&text);
        let mut viewer = Model::new();
        viewer.apply_snapshot(&text).unwrap();
        viewer.layout_rev = rev;
        host.take_effects();
        (host, viewer, term, cover, rev)
    }

    fn replied(host: &mut Model) -> bool {
        host.take_effects()
            .iter()
            .any(|e| matches!(e, crate::model::Effect::CliReply { id: 7, .. }))
    }

    // A cover closed in the viewer is closed on the host, which ends the
    // `ift` waiting in its terminal, and it does not come back.
    #[test]
    fn closing_a_cover_in_a_viewer_closes_it_on_the_host_for_good() {
        let (mut host, mut viewer, term, cover, rev) = host_with_cover();
        viewer.close_card(&cover, false);
        assert!(viewer.card(&cover).is_none() && viewer.covers.is_empty());
        let up = viewer.layout_snapshot();
        assert!(host
            .apply_remote_layout(&up, rev, &viewer.closed_ids())
            .is_ok());
        assert!(host.card(&cover).is_none(), "closed on the host");
        assert!(host.covers.is_empty());
        assert!(replied(&mut host), "the waiting ift is answered");

        let text = host.publish_text().unwrap();
        viewer.apply_snapshot(&text).unwrap();
        assert!(viewer.card(&cover).is_none(), "not brought back");
        assert!(viewer.card(&term).is_some());
    }

    // The reverse: closed on the host, gone from the viewer, and the
    // viewer's next canvas does not make it again.
    #[test]
    fn closing_a_cover_on_the_host_removes_it_from_the_viewer_for_good() {
        let (mut host, mut viewer, _term, cover, _rev) = host_with_cover();
        host.close_card(&cover, false);
        assert!(replied(&mut host));
        let text = host.publish_text().unwrap();
        let rev = host.record_published(&text);
        viewer.apply_snapshot(&text).unwrap();
        viewer.layout_rev = rev;
        assert!(viewer.card(&cover).is_none() && viewer.covers.is_empty());

        let up = viewer.layout_snapshot();
        assert!(host
            .apply_remote_layout(&up, rev, &viewer.closed_ids())
            .is_ok());
        assert!(host.card(&cover).is_none());
    }

    // #570: the editor of an `ift <file>` typed in the terminal a viewer is on
    // takes the viewer's focus, so Cmd+W closes it. One over a terminal the
    // viewer is not on leaves its focus alone.
    #[test]
    fn a_cover_over_the_viewers_terminal_takes_its_focus_and_one_elsewhere_does_not() {
        let mut host = host_model();
        let mine = add(&mut host, rect(0., 0.));
        let other = add(&mut host, rect(900., 0.));
        let text = host.publish_text().unwrap();
        let mut viewer = Model::new();
        viewer.apply_snapshot(&text).unwrap();
        viewer.set_focus(Some(&mine));

        let theirs = editor_card(&mut host, rect(900., 0.));
        host.covers.insert(theirs.clone(), other.clone());
        viewer
            .apply_snapshot(&host.publish_text().unwrap())
            .unwrap();
        assert_eq!(viewer.selection.focused_id.as_deref(), Some(mine.as_str()));

        let cover = editor_card(&mut host, rect(0., 0.));
        host.covers.insert(cover.clone(), mine.clone());
        viewer
            .apply_snapshot(&host.publish_text().unwrap())
            .unwrap();
        assert_eq!(viewer.selection.focused_id.as_deref(), Some(cover.as_str()));

        // Closing it hands the focus back to the terminal under it.
        viewer.close_card(&cover, false);
        assert_eq!(viewer.selection.focused_id.as_deref(), Some(mine.as_str()));
    }

    // #559: in a joined window "open settings" is the HOST's files. The
    // viewer does not know where they are, so the app is asked (once); the
    // cards that open are on the host's paths, joined as text, defaults first.
    #[test]
    fn a_viewer_opens_the_hosts_settings_after_asking_where_they_are() {
        let (_host, mut viewer, ..) = host_and_viewer();
        let before = viewer.cards.len();
        viewer.take_effects();
        viewer.open_config_pair(false);
        assert_eq!(
            viewer.cards.len(),
            before,
            "nothing opens before the answer"
        );
        assert!(viewer.take_effects().iter().any(|e| matches!(
            e,
            crate::model::Effect::AskHostConfig { keybindings: false }
        )));

        viewer.host_config_known("/home/ekin/.config/infiniterm", false);
        let paths: Vec<_> = viewer
            .cards
            .iter()
            .skip(before)
            .filter_map(|c| c.path.clone())
            .collect();
        assert_eq!(
            paths,
            vec![
                "/home/ekin/.config/infiniterm/settings.default.json".to_string(),
                "/home/ekin/.config/infiniterm/settings.json".to_string(),
            ]
        );
        assert_eq!(viewer.config_pairs.len(), 1);
        assert!(
            !paths
                .iter()
                .any(|p| p.starts_with(crate::paths::config_dir().to_string_lossy().as_ref())),
            "this Mac's own config folder is never opened"
        );

        // The folder is remembered: the keybindings open without asking.
        viewer.take_effects();
        viewer.open_config_pair(true);
        assert!(!viewer
            .take_effects()
            .iter()
            .any(|e| matches!(e, crate::model::Effect::AskHostConfig { .. })));
        assert!(viewer
            .cards
            .iter()
            .any(|c| c.path.as_deref() == Some("/home/ekin/.config/infiniterm/keybindings.json")));
    }

    // ---- #588: a card missing from a viewer's layout is never a close ----

    // The loss: a viewer's copy without a workspace's cards (stale, partial,
    // still rejoining) was read as "closed them all". It is not a close.
    #[test]
    fn a_viewer_layout_missing_cards_closes_nothing_on_the_host() {
        let (mut host, mut viewer, a, b, e) = host_and_viewer();
        let base = viewer.layout_rev;
        let before = host.cards.len();
        // The viewer's copy loses the host's cards without closing them.
        viewer.cards.retain(|c| c.id == e);
        let up = viewer.layout_snapshot();
        assert!(viewer.closed_ids().is_empty(), "nothing was closed");
        let applied = host.apply_remote_layout(&up, base, &viewer.closed_ids());
        assert_eq!(applied, Ok(RemoteApply::Applied));
        assert_eq!(host.cards.len(), before, "every card is still the host's");
        assert!(host.card(&a).is_some() && host.card(&b).is_some());

        // An update from a viewer that sends no list at all closes nothing.
        assert_eq!(
            host.apply_remote_layout(&up, base, &[]),
            Ok(RemoteApply::Applied)
        );
        assert_eq!(host.cards.len(), before);
    }

    // A viewer that closed one card closes exactly that card, by name, and the
    // host's close is the normal one: it is on the reopen ring and comes back.
    #[test]
    fn a_viewer_close_closes_exactly_that_card_and_can_be_reopened() {
        let (mut host, mut viewer, a, b, e) = host_and_viewer();
        let base = viewer.layout_rev;
        viewer.close_card(&b, false);
        assert_eq!(viewer.closed_ids(), vec![b.clone()]);
        let up = viewer.layout_snapshot();
        // An id the host never had is no card of its to close.
        let mut named = viewer.closed_ids();
        named.push("not-a-card".into());
        assert_eq!(
            host.apply_remote_layout(&up, base, &named),
            Ok(RemoteApply::Applied)
        );
        assert!(host.card(&b).is_none(), "the named card is closed");
        assert!(host.card(&a).is_some() && host.card(&e).is_some());

        // The normal close: Cmd+Shift+T has it.
        assert_eq!(host.closed.last().map(|c| c.id.as_str()), Some(b.as_str()));
        let card = host.closed.pop().unwrap();
        host.reopen_card(card);
        assert!(host.card(&b).is_some(), "reopened");

        // A snapshot from the host answers the close: the list is cleared.
        let text = host.save_text().unwrap();
        viewer.apply_snapshot(&text).unwrap();
        assert!(viewer.closed_ids().is_empty());
    }

    // #605: the host answers every viewer edit with a canvas, and that echo
    // used to empty the viewer's undo trail. These walk each step kind
    // through the echo and a later host layout. (Making a card is no undo
    // step by design, see `UndoStep`.)

    /// Sends the viewer's canvas up and returns the host's answer to the
    /// viewer, as the app does: apply, publish, snapshot back.
    fn round_trip(host: &mut Model, viewer: &mut Model) {
        let up = viewer.layout_snapshot();
        let closed = viewer.closed_ids();
        assert_eq!(
            host.apply_remote_layout(&up, viewer.layout_rev, &closed),
            Ok(RemoteApply::Applied)
        );
        let text = host.save_text().unwrap();
        let rev = host.record_published(&text);
        viewer.apply_snapshot(&text).unwrap();
        viewer.layout_rev = rev;
    }

    fn registry() -> crate::commands::CommandRegistry<Model> {
        let mut r = crate::commands::CommandRegistry::new(|_| {});
        crate::model::register::register_commands(&mut r);
        r
    }

    // #721: a viewer's move showed twice. The host's next canvas is older than
    // the viewer's upload and carries the old rect; applying it put the card
    // back, and the canvas after it moved the card again.
    #[test]
    fn a_canvas_older_than_the_viewers_move_does_not_put_the_card_back() {
        let (mut host, mut viewer, a, _b, _e) = host_and_viewer();
        let moved = rect(300., 300.);
        viewer.card_mut(&a).unwrap().rect = moved;
        let stale = host.save_text().unwrap();
        viewer.apply_snapshot(&stale).unwrap();
        assert_eq!(viewer.card(&a).unwrap().rect, moved, "held, not undone");
        round_trip(&mut host, &mut viewer);
        assert_eq!(host.card(&a).unwrap().rect, moved);
        assert_eq!(viewer.card(&a).unwrap().rect, moved, "and it stayed");
        assert!(viewer.unconfirmed_placed.is_empty(), "confirmed");
    }

    #[test]
    fn a_canvas_with_an_earlier_step_of_a_fast_move_does_not_move_the_card_back() {
        let (mut host, mut viewer, a, _b, _e) = host_and_viewer();
        let (first, last) = (rect(300., 300.), rect(600., 300.));
        viewer.card_mut(&a).unwrap().rect = first;
        let up = viewer.layout_snapshot();
        host.apply_remote_layout(&up, viewer.layout_rev, &[])
            .unwrap();
        let echo = host.save_text().unwrap();
        // The viewer moves on before the host's answer for the first step lands.
        viewer.card_mut(&a).unwrap().rect = last;
        viewer.apply_snapshot(&echo).unwrap();
        assert_eq!(viewer.card(&a).unwrap().rect, last);
        round_trip(&mut host, &mut viewer);
        assert_eq!(host.card(&a).unwrap().rect, last);
        assert_eq!(viewer.card(&a).unwrap().rect, last);
    }

    #[test]
    fn a_card_the_viewer_did_not_touch_follows_the_host() {
        let (mut host, mut viewer, a, b, _e) = host_and_viewer();
        viewer.card_mut(&a).unwrap().rect = rect(300., 300.);
        host.card_mut(&b).unwrap().rect = rect(50., 900.);
        let text = host.save_text().unwrap();
        viewer.apply_snapshot(&text).unwrap();
        assert_eq!(viewer.card(&b).unwrap().rect, rect(50., 900.));
        assert_eq!(viewer.card(&a).unwrap().rect, rect(300., 300.));
    }

    #[test]
    fn the_hold_ends_when_the_host_never_confirms() {
        let (mut host, mut viewer, a, _b, _e) = host_and_viewer();
        let start = host.card(&a).unwrap().rect;
        viewer.card_mut(&a).unwrap().rect = rect(300., 300.);
        let stale = host.save_text().unwrap();
        viewer.apply_snapshot(&stale).unwrap();
        assert_eq!(viewer.card(&a).unwrap().rect, rect(300., 300.));
        // The host refused (a protected card, say): after the hold its canvas wins.
        viewer.now_ms = crate::model::UNCONFIRMED_MS + 1.;
        viewer.apply_snapshot(&stale).unwrap();
        assert_eq!(viewer.card(&a).unwrap().rect, start);
        assert!(viewer.unconfirmed_placed.is_empty());
    }

    #[test]
    fn a_swap_or_a_group_change_in_a_viewer_is_held_like_a_move() {
        let (mut host, mut viewer, a, b, _e) = host_and_viewer();
        let (ra, rb) = (viewer.card(&a).unwrap().rect, viewer.card(&b).unwrap().rect);
        viewer.card_mut(&a).unwrap().rect = rb;
        viewer.card_mut(&b).unwrap().rect = ra;
        viewer.card_mut(&a).unwrap().group_id = Some("g".into());
        let stale = host.save_text().unwrap();
        viewer.apply_snapshot(&stale).unwrap();
        assert_eq!(viewer.card(&a).unwrap().rect, rb);
        assert_eq!(viewer.card(&b).unwrap().rect, ra);
        assert_eq!(viewer.card(&a).unwrap().group_id.as_deref(), Some("g"));
        round_trip(&mut host, &mut viewer);
        assert_eq!(host.card(&a).unwrap().rect, rb);
    }

    #[test]
    fn a_viewer_move_undoes_and_redoes_through_the_hosts_echo_and_a_later_layout() {
        let (mut host, mut viewer, a, _b, e) = host_and_viewer();
        let start = viewer.card(&a).unwrap().rect;
        viewer.remember_layout();
        let moved = rect(300., 300.);
        viewer.card_mut(&a).unwrap().rect = moved;
        round_trip(&mut host, &mut viewer);
        assert_eq!(host.card(&a).unwrap().rect, moved);

        // The host moves another card meanwhile and publishes.
        host.card_mut(&e).unwrap().rect = rect(50., 900.);
        let text = host.save_text().unwrap();
        let rev = host.record_published(&text);
        viewer.apply_snapshot(&text).unwrap();
        viewer.layout_rev = rev;

        viewer.undo_layout(false);
        assert_eq!(viewer.card(&a).unwrap().rect, start);
        round_trip(&mut host, &mut viewer);
        assert_eq!(host.card(&a).unwrap().rect, start, "the undo went up");
        assert_eq!(host.card(&e).unwrap().rect, rect(50., 900.));

        viewer.undo_layout(true);
        assert_eq!(viewer.card(&a).unwrap().rect, moved, "redo survives too");
        round_trip(&mut host, &mut viewer);
        assert_eq!(host.card(&a).unwrap().rect, moved);
    }

    #[test]
    fn a_viewer_resize_undoes_through_the_hosts_echo() {
        let (mut host, mut viewer, a, _b, _e) = host_and_viewer();
        let start = viewer.card(&a).unwrap().rect;
        viewer.remember_layout();
        viewer.card_mut(&a).unwrap().rect.w = 400.;
        round_trip(&mut host, &mut viewer);
        viewer.undo_layout(false);
        assert_eq!(viewer.card(&a).unwrap().rect, start);
        round_trip(&mut host, &mut viewer);
        assert_eq!(host.card(&a).unwrap().rect, start);
    }

    // #607: close, undo, close, undo of the same card, each answered by the
    // host, must work every time (Ekin: the second Cmd+Z said "nothing to undo").
    // #643: Cmd+Z in a joined window after closing a whole workspace (Cmd+A,
    // Cmd+W). The host's own reopen ring has the closed cards; an undo that
    // sends them up as new cards loses an editor (the host refuses a card
    // that is not a terminal) and a terminal's session (it gets a fresh shell).
    #[test]
    fn a_viewer_undo_of_a_close_brings_back_the_hosts_own_card_with_its_session() {
        use crate::saved_layout::CardKind;
        let (mut host, mut viewer, a, b, e) = host_and_viewer();
        host.card_mut(&a).unwrap().session = Some("session-a".into());
        let text = host.save_text().unwrap();
        viewer.layout_rev = host.record_published(&text);
        viewer.apply_snapshot(&text).unwrap();
        for id in [&a, &b, &e] {
            viewer.close_card(id, false);
        }
        round_trip(&mut host, &mut viewer);
        assert!(host.card(&a).is_none() && host.card(&e).is_none());
        for _ in 0..3 {
            viewer.undo_layout(false);
        }
        round_trip(&mut host, &mut viewer);
        for id in [&a, &b, &e] {
            assert!(host.card(id).is_some(), "the host has {id} again");
        }
        assert_eq!(host.card(&e).unwrap().kind, CardKind::Editor);
        assert_eq!(
            host.card(&a).unwrap().session.as_deref(),
            Some("session-a"),
            "the terminal is the host's own card, not a fresh one"
        );
    }

    // #659: a joined window opens each workspace at "fit all" in ITS window,
    // not at the view the host has; its viewport is its own.
    #[test]
    fn a_viewer_opens_its_workspaces_fitted_not_at_the_hosts_view() {
        let (_host, mut viewer, _a, _b, _e) = host_and_viewer();
        let ws = viewer.active_workspace.clone().unwrap();
        assert!(viewer.fit_pending.contains(&ws), "waiting for the window");
        viewer.view_size = crate::grid::Size { w: 1600., h: 1000. };
        viewer.viewport = crate::viewport::Viewport {
            x: 777.,
            y: 777.,
            scale: 3.,
        };
        viewer.tick(0.);
        assert!(!viewer.fit_pending.contains(&ws));
        assert_ne!(viewer.viewport.x, 777., "the host's view is not kept");
    }

    #[test]
    fn a_card_closed_and_undone_twice_comes_back_both_times() {
        let (mut host, mut viewer, _a, b, _e) = host_and_viewer();
        for round in 0..3 {
            viewer.close_card(&b, false);
            round_trip(&mut host, &mut viewer);
            assert!(viewer.card(&b).is_none(), "closed in round {round}");
            viewer.undo_layout(false);
            assert!(viewer.card(&b).is_some(), "undone in round {round}");
            round_trip(&mut host, &mut viewer);
            assert!(host.card(&b).is_some(), "host has it in round {round}");
        }
    }

    // #609: a card made in a joined window must not vanish (and take the
    // focus with it) when a host canvas older than the upload arrives, and a
    // card closed there must not come back.
    #[test]
    fn a_new_card_and_its_focus_survive_a_canvas_older_than_the_upload() {
        let (mut host, mut viewer, _a, _b, _e) = host_and_viewer();
        let old = host.save_text().unwrap();
        let made = add(&mut viewer, rect(2000., 2000.));
        viewer.set_focus(Some(&made));
        viewer.apply_snapshot(&old).unwrap();
        assert!(viewer.card(&made).is_some(), "still there");
        assert_eq!(viewer.selection.focused_id.as_deref(), Some(made.as_str()));
        // The host gets it; its canvas lists it; nothing is waiting any more.
        let up = viewer.layout_snapshot();
        let base = viewer.layout_rev;
        host.apply_remote_layout(&up, base, &viewer.closed_ids())
            .unwrap();
        let text = host.save_text().unwrap();
        viewer.apply_snapshot(&text).unwrap();
        assert!(viewer.card(&made).is_some());
        assert!(viewer.unconfirmed_new.is_empty());
    }

    #[test]
    fn a_card_the_host_never_confirms_goes_after_the_wait() {
        let (mut host, mut viewer, _a, _b, _e) = host_and_viewer();
        let made = add(&mut viewer, rect(2000., 2000.));
        viewer.now_ms = crate::model::UNCONFIRMED_MS + 1.;
        viewer.apply_snapshot(&host.save_text().unwrap()).unwrap();
        assert!(viewer.card(&made).is_none());
    }

    #[test]
    fn a_closed_card_stays_closed_through_every_older_canvas() {
        let (mut host, mut viewer, _a, b, _e) = host_and_viewer();
        let old = host.save_text().unwrap();
        viewer.close_card(&b, false);
        let up = viewer.layout_snapshot();
        let sent = viewer.closed_ids();
        let base = viewer.layout_rev;
        viewer.apply_snapshot(&old).unwrap();
        viewer.apply_snapshot(&old).unwrap();
        assert!(viewer.card(&b).is_none(), "not back after two old canvases");
        host.apply_remote_layout(&up, base, &sent).unwrap();
        viewer.apply_snapshot(&host.save_text().unwrap()).unwrap();
        assert!(viewer.card(&b).is_none());
        assert!(viewer.unconfirmed_closed.is_empty(), "confirmed");
    }

    // The same, with the keys faster than the host: the second close comes
    // before the host's answer to the reopen reaches the viewer.
    #[test]
    fn a_close_right_after_an_undo_survives_the_hosts_late_answer() {
        let (mut host, mut viewer, _a, b, _e) = host_and_viewer();
        viewer.close_card(&b, false);
        round_trip(&mut host, &mut viewer);
        viewer.undo_layout(false);
        // The reopen goes up; the host applies it and answers, but the
        // answer is still on its way.
        let up = viewer.layout_snapshot();
        let closed = viewer.closed_ids();
        host.apply_remote_layout(&up, viewer.layout_rev, &closed)
            .unwrap();
        let late = host.save_text().unwrap();
        let rev = host.record_published(&late);
        viewer.close_card(&b, false);
        // The app sends the close first, then the late canvas lands.
        let up2 = viewer.layout_snapshot();
        let closed2 = viewer.closed_ids();
        let base2 = viewer.layout_rev;
        viewer.apply_snapshot(&late).unwrap();
        viewer.layout_rev = rev;
        // The host applies the close and answers it.
        host.apply_remote_layout(&up2, base2, &closed2).unwrap();
        let answer = host.save_text().unwrap();
        let rev2 = host.record_published(&answer);
        viewer.apply_snapshot(&answer).unwrap();
        viewer.layout_rev = rev2;
        assert!(viewer.card(&b).is_none(), "closed for good");
        viewer.undo_layout(false);
        assert!(viewer.card(&b).is_some(), "the second Cmd+Z reopens it");
    }

    #[test]
    fn a_viewer_close_undoes_through_the_hosts_echo_and_the_reopen_reaches_the_host() {
        let (mut host, mut viewer, a, b, _e) = host_and_viewer();
        viewer.close_card(&b, false);
        round_trip(&mut host, &mut viewer);
        assert!(host.card(&b).is_none() && viewer.card(&b).is_none());

        viewer.undo_layout(false);
        assert!(viewer.card(&b).is_some(), "Cmd+Z reopens it");
        round_trip(&mut host, &mut viewer);
        assert!(host.card(&b).is_some(), "and the host has it again");
        assert!(host.card(&a).is_some());
        assert!(
            host.closed.iter().all(|c| c.id != b),
            "no twin left in the host's reopen ring"
        );
    }

    #[test]
    fn a_step_the_host_made_wrong_is_dropped_not_the_whole_trail() {
        let (mut host, mut viewer, a, b, _e) = host_and_viewer();
        viewer.remember_layout();
        viewer.card_mut(&a).unwrap().rect = rect(300., 300.);
        viewer.close_card(&b, false);
        round_trip(&mut host, &mut viewer);
        // The host reopens b by itself: the Closed step would make a twin.
        let card = host.closed.pop().unwrap();
        host.reopen_card(card);
        let text = host.save_text().unwrap();
        viewer.apply_snapshot(&text).unwrap();
        assert!(viewer
            .layout_undo
            .iter()
            .all(|s| !matches!(s, crate::model::UndoStep::Closed(c) if c.id == b)));
        assert!(
            !viewer.layout_undo.is_empty(),
            "the move step is still there"
        );
    }

    #[test]
    fn twenty_three_cards_closed_at_once_all_come_back_by_card_reopen() {
        let (mut host, mut viewer, _a, _b, _e) = host_and_viewer();
        let ids: Vec<String> = (0..23)
            .map(|i| add(&mut host, rect(i as f64 * 900., 2000.)))
            .collect();
        let text = host.save_text().unwrap();
        viewer.layout_rev = host.record_published(&text);
        viewer.apply_snapshot(&text).unwrap();
        for id in &ids {
            viewer.close_card(id, false);
        }
        round_trip(&mut host, &mut viewer);
        assert!(ids.iter().all(|id| host.card(id).is_none()));
        assert_eq!(host.closed.len(), 23, "the host's ring holds them all");

        let r = registry();
        for _ in 0..23 {
            crate::model::register::run_with_effects(&mut viewer, &r, "card.reopen");
        }
        assert!(ids.iter().all(|id| viewer.card(id).is_some()));
        assert!(viewer.closed.is_empty());
        round_trip(&mut host, &mut viewer);
        assert!(ids.iter().all(|id| host.card(id).is_some()));
    }

    // The restart: revisions carry the host run, so an edit made on the OLD
    // run's canvas applies nothing to the new run's, even when the count has
    // reached the same number, and the viewer drops what it had not sent.
    #[test]
    fn an_edit_from_before_a_host_restart_applies_nothing_and_the_viewer_resyncs() {
        let (mut old_host, mut viewer, _a, b, _e) = host_and_viewer();
        let old_base = viewer.layout_rev;
        // The host app restarts: a new run, the same cards from its save file,
        // and enough publishes that the plain counts would collide.
        let mut new_host = host_model();
        let a2 = add(&mut new_host, rect(0., 0.));
        let b2 = add(&mut new_host, rect(900., 0.));
        let mut rev = 0;
        for _ in 0..(old_base & 0xffff_ffff).max(1) + 2 {
            let text = new_host.save_text().unwrap();
            rev = new_host.record_published(&text);
        }
        assert_ne!(
            crate::model::revision_epoch(old_base),
            crate::model::revision_epoch(rev),
            "two runs never share a revision number"
        );
        let _ = &mut old_host;

        // The viewer closes a card of the OLD canvas and uploads.
        viewer.close_card(&b, false);
        let up = viewer.layout_snapshot();
        let sent = viewer.closed_ids();
        let before = new_host.cards.len();
        assert_eq!(
            new_host.apply_remote_layout(&up, old_base, &sent),
            Ok(RemoteApply::Stale),
            "another run's revision is stale"
        );
        assert_eq!(new_host.cards.len(), before, "nothing was closed");
        assert!(new_host.card(&a2).is_some() && new_host.card(&b2).is_some());

        // The new run's revision reaches the viewer: it drops the unsent close
        // and says so, then takes the host's canvas.
        viewer.take_effects();
        assert!(viewer.note_host_revision(rev), "a new run");
        assert!(viewer.closed_ids().is_empty() && !viewer.dirty_layout);
        let text = new_host.save_text().unwrap();
        viewer.apply_snapshot(&text).unwrap();
        assert!(viewer.card(&a2).is_some() && viewer.card(&b2).is_some());
        // The same run again is not a restart.
        assert!(!viewer.note_host_revision(rev + 1));
    }

    // A card the viewer cannot parse (one with no folder, or a shape a newer
    // build wrote) is not in its copy, so not in its upload; the host keeps
    // it. (An unknown KIND reads as a terminal, so it is not the case; a card
    // `parse_card` refuses is.)
    #[test]
    fn a_card_the_viewer_cannot_parse_is_kept_by_the_host() {
        let (mut host, mut viewer, a, b, _e) = host_and_viewer();
        let base = viewer.layout_rev;
        // The host's published text, with card b unreadable by this build.
        let text = host.publish_text().unwrap();
        let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
        for c in json["cards"].as_array_mut().unwrap() {
            if c["id"] == b.as_str() {
                c["cwd"] = "".into();
            }
        }
        viewer.apply_snapshot(&json.to_string()).unwrap();
        assert!(viewer.card(&b).is_none(), "the viewer could not read it");
        assert!(viewer.card(&a).is_some());

        let up = viewer.layout_snapshot();
        assert!(host
            .apply_remote_layout(&up, base, &viewer.closed_ids())
            .is_ok());
        assert!(host.card(&b).is_some(), "the host's card stays");
    }

    // #580: the settings pair a viewer opens is made by the HOST (its merge
    // accepts exactly the host's own config files from a viewer) and stays;
    // before, the host ignored the cards and the next snapshot removed them.
    // An editor card for any other file, which would name a path on the
    // viewer's Mac, is still refused.
    // Unix only: a join's host is unix and its paths are posix text, which the
    // viewer joins with `/`; this machine's config paths on Windows have `\`.
    #[cfg(unix)]
    #[test]
    fn the_settings_pair_a_viewer_opens_is_made_by_the_host_and_stays() {
        let (mut host, mut viewer, ..) = host_and_viewer();
        let base = viewer.layout_rev;
        let dir = crate::paths::config_dir().to_string_lossy().into_owned();
        viewer.host_config_known(&dir, false);
        let made: Vec<_> = viewer
            .cards
            .iter()
            .filter(|c| c.path.as_deref().is_some_and(|p| p.contains("settings")))
            .map(|c| (c.id.clone(), c.path.clone().unwrap()))
            .collect();
        assert_eq!(made.len(), 2, "defaults and the user's file");
        let stray = editor_card(&mut viewer, rect(3000., 0.));

        let up = viewer.layout_snapshot();
        assert!(host
            .apply_remote_layout(&up, base, &viewer.closed_ids())
            .is_ok());
        for (id, path) in &made {
            let card = host.card(id).expect("the host made the card, same id");
            assert_eq!(card.path.as_deref(), Some(path.as_str()));
            assert_eq!(card.kind, crate::saved_layout::CardKind::Editor);
        }
        assert!(host.card(&stray).is_none(), "another path is still refused");

        // The host publishes; the viewer applies it. The pair is still there.
        // The refused card waited for the host's word (#609) and the wait is
        // over, so it goes.
        let text = host.publish_text().unwrap();
        viewer.now_ms = crate::model::UNCONFIRMED_MS + 1.;
        viewer.apply_snapshot(&text).unwrap();
        for (id, _) in &made {
            assert!(viewer.card(id).is_some(), "the cards stay in the viewer");
        }
        assert!(viewer.card(&stray).is_none(), "the refused one is gone");
    }

    // #566: `ift <file>` in a joined terminal opens an editor laid over it.
    // The file leaves it out, the canvas sent to viewers carries it.
    #[test]
    fn a_cover_reaches_the_viewer_and_stays_when_the_viewer_sends_its_canvas_up() {
        let mut host = host_model();
        let term = add(&mut host, rect(0., 0.));
        let cover = editor_card(&mut host, rect(0., 0.));
        host.covers.insert(cover.clone(), term.clone());

        assert!(
            !host.save_text().unwrap().contains(&cover),
            "the file never has it"
        );
        let text = host.publish_text().unwrap();
        assert!(text.contains(&cover));
        let rev = host.record_published(&text);

        let mut viewer = Model::new();
        viewer.apply_snapshot(&text).unwrap();
        viewer.layout_rev = rev;
        assert!(viewer.card(&cover).is_some());
        assert_eq!(viewer.covers.get(&cover), Some(&term));
        assert_eq!(
            viewer.card(&cover).unwrap().path.as_deref(),
            Some("/Users/me/notes.rs")
        );

        // An unrelated edit in the viewer sends the cover back unchanged, so
        // the host does not close it.
        viewer.card_mut(&term).unwrap().title = "renamed".into();
        let up = viewer.layout_snapshot();
        assert!(host
            .apply_remote_layout(&up, rev, &viewer.closed_ids())
            .is_ok());
        assert!(host.card(&cover).is_some(), "the editor is still open");
        assert_eq!(host.card(&term).unwrap().title, "renamed");
    }

    // #565: the host opens the card in its own viewport; the viewer goes to
    // the new card itself once the snapshot that has it arrives.
    #[test]
    fn a_viewer_focuses_the_card_its_host_opened_for_it() {
        let (mut host, mut viewer, a, _b, _e) = host_and_viewer();
        viewer.set_focus(Some(&a));
        viewer.await_host_open();

        let opened = editor_card(&mut host, rect(2000., 0.));
        viewer.apply_snapshot(&host.save_text().unwrap()).unwrap();
        assert_eq!(
            viewer.selection.focused_id.as_deref(),
            Some(opened.as_str())
        );
        assert!(viewer.awaiting_open.is_none());

        // A card the host opens later on its own is not followed.
        let later = editor_card(&mut host, rect(3000., 0.));
        viewer.apply_snapshot(&host.save_text().unwrap()).unwrap();
        assert_ne!(viewer.selection.focused_id.as_deref(), Some(later.as_str()));
    }

    #[test]
    fn a_viewer_keeps_waiting_when_the_snapshot_has_no_new_card() {
        let (mut host, mut viewer, a, ..) = host_and_viewer();
        viewer.set_focus(Some(&a));
        viewer.await_host_open();
        viewer.apply_snapshot(&host.save_text().unwrap()).unwrap();
        assert!(viewer.awaiting_open.is_some());
        assert_eq!(viewer.selection.focused_id.as_deref(), Some(a.as_str()));
    }

    #[test]
    fn a_canvas_with_no_states_is_an_empty_object() {
        let mut m = Model::new();
        m.load_layout(None);
        assert_eq!(m.agent_states_text(), "{}");
    }
}
