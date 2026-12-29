//! Every command, registered in the order the palette and the shortcuts
//! panel list them: roughly how the features read. Port of the register
//! calls at the top of `App.svelte`.
use super::Model;
use crate::commands::CommandRegistry;

pub fn register_commands(r: &mut CommandRegistry<Model>) {
    super::cards_cmd::register(r);
    super::window_fit_cmd::register(r);
    super::focus_cmd::register(r);
    super::canvas_cmd::register(r);
    super::workspaces_cmd::register(r);
    super::color_cmd::register(r);
    super::groups_cmd::register(r);
    super::dev_cmd::register(r);
    super::tabs_cmd::register(r);
    super::reading_cmd::register(r);
}

/// What the command trace says about each command: the card it acted on.
pub fn describe_context(m: &Model) -> String {
    match m.focused() {
        None => "focus=none".to_string(),
        Some(c) => {
            let r = c.rect;
            format!(
                "focus={} at {},{} {}x{} soft={}",
                &c.id[..8.min(c.id.len())],
                (r.x / 25.).round(),
                (r.y / 25.).round(),
                (r.w / 25.).round(),
                (r.h / 25.).round(),
                c.soft_group_id
                    .as_deref()
                    .map_or("-".to_string(), |s| s[..8.min(s.len())].to_string())
            )
        }
    }
}

/// A chord, resolved the way `App.svelte`'s key handler resolves it: inside
/// an editor the chords it keeps are its own; inside a browser the zoom
/// chords are the page's; a LOCKED browser card widens that to real
/// Chrome tab shortcuts; then the keymap. True when a command ran.
pub fn handle_chord(m: &mut Model, r: &CommandRegistry<Model>, chord: &str) -> bool {
    let Some(id) = resolve_chord(m, chord) else {
        return false;
    };
    run_with_effects(m, r, &id);
    true
}

/// The command a chord runs on the focused card right now, or `None` when
/// the chord is the body's. Separate from `handle_chord` so the keycast can
/// label a chord with the command it ACTUALLY ran: on a locked card the
/// keymap says "Card: new terminal" for Cmd+T while this says the tab.
pub fn resolve_chord(m: &Model, chord: &str) -> Option<String> {
    // A user's `when` binding for this chord, in force right now, comes first
    // (#269): it runs, or, with `command: null`, unbinds the chord here.
    if let Some(bound) = m.conditional_for(chord) {
        return bound;
    }
    // In reading mode Cmd+Up and Cmd+Down pan the view along the card; at every
    // other time they are the program's (#313).
    if m.reading.is_some() {
        match chord {
            "cmd+arrowup" => return Some("canvas.zoom.cardBottom.up".into()),
            "cmd+arrowdown" => return Some("canvas.zoom.cardBottom.down".into()),
            _ => {}
        }
    }
    let card = m.focused();
    let kind = card.map(|c| c.kind);
    // An editor keeps its find, comment, undo and select-to-boundary
    // chords only once you are IN it (locked). Merely focused, with
    // Cmd+Alt+Arrow, it is a card like any other and the canvas has its
    // keys: Cmd+/ on an arrowed-to editor commented the highlighted line
    // instead of opening the shortcuts panel.
    // A diff has the editor's body, so the editor's keys (2026-10-20).
    let editor_body = kind.is_some_and(|k| k.has_editor_body());
    if editor_body && card.is_some_and(|c| c.locked) && crate::editor_keys::editor_keeps(chord) {
        return None;
    }
    let locked = card.is_some_and(|c| c.locked)
        && (editor_body || kind == Some(crate::saved_layout::CardKind::Browser));
    // A locked card claims everything except Ctrl+1..9 and the two
    // app-carve-out chords below: real Chrome shortcuts shadow this app's
    // own bindings on the same keys, the whole point of locking. Workspace
    // switching is not a Chrome shortcut, so it alone keeps working. An
    // editor card locks the same way with its own tab commands behind the
    // same chords (`editor_keys::lock_override`); what neither table
    // knows falls through to the body, where the editor's own keys live.
    // The way out is whatever the keymap binds to `browser.leave`: Cmd+Escape
    // by default, and a rebind (the user's keybindings.json) must work on a
    // locked card too, or the chord would go to the page or the text.
    let leaves = m
        .keymap
        .iter()
        .any(|(c, id)| c == chord && id == "browser.leave");
    // The command palette opens from a locked card too (#334): it is how you
    // reach every command, so a lock must not hide it. Whatever chord the
    // keymap binds to it, as for `browser.leave`.
    let opens_palette = m
        .keymap
        .iter()
        .any(|(c, id)| c == chord && id == "app.palette");
    // Go to File and Find in Files (#602) are what you reach for from inside
    // the text, so a lock must not hide them either: whatever chord the
    // keymap binds to them.
    let opens_files = kind == Some(crate::saved_layout::CardKind::Editor)
        && m.keymap.iter().any(|(c, id)| {
            c == chord && matches!(id.as_str(), "editor.goToFile" | "editor.findInFiles")
        });
    // Toggle Comment is Cmd+/ in a locked editor (`editor_keys::lock_override`);
    // a chord keybindings.json binds to it works there as well (#697).
    let comments = kind == Some(crate::saved_layout::CardKind::Editor)
        && m.keymap
            .iter()
            .any(|(c, id)| c == chord && id == "editor.toggleComment");
    // The emoji panel opens from a locked card too (#686): the picked emoji
    // goes into the text, and without this the chord was the body's and did
    // nothing. Whatever chord the keymap binds to it.
    let opens_emoji = m
        .keymap
        .iter()
        .any(|(c, id)| c == chord && id == "app.emoji");
    if locked
        && !opens_emoji
        && !is_workspace_switch(chord)
        && !is_locked_carveout(chord, kind)
        && !leaves
        && !opens_palette
        && !opens_files
        && !comments
    {
        let id = if kind == Some(crate::saved_layout::CardKind::Diff) {
            crate::editor_keys::diff_lock_override(chord)
        } else if kind == Some(crate::saved_layout::CardKind::Editor) {
            crate::editor_keys::lock_override(chord)
        } else {
            crate::browser_keys::lock_override(chord)
                .or_else(|| crate::browser_keys::browser_override(chord))
        };
        // Neither table knows it: not consumed, so `key_down` carries on
        // to `body.key()`, which forwards a Cmd chord to
        // `Surface::edit_chord` (copy, paste, cut, select-all, undo, redo)
        // exactly as an unlocked browser card already does. A Chrome window
        // has no app keymap behind it to fall back to; this one does, and
        // swallowing here used to hide it.
        return id.map(String::from);
    }
    let override_ = (kind == Some(crate::saved_layout::CardKind::Browser))
        .then(|| crate::browser_keys::browser_override(chord))
        .flatten();
    override_
        .map(String::from)
        .or_else(|| crate::keymap::lookup(&m.keymap, chord).map(String::from))
}

/// `Ctrl` plus a single digit, the one Ctrl range a locked browser card
/// does not claim (see `handle_chord`).
fn is_workspace_switch(chord: &str) -> bool {
    let parts: Vec<&str> = chord.split('+').collect();
    parts.len() == 2
        && parts[0] == "ctrl"
        && parts[1].len() == 1
        && parts[1].chars().all(|c| c.is_ascii_digit())
}

/// The other carve-outs a locked card does not claim: the way out of a
/// locked page or editor (`browser.leave`, bound to `cmd+escape` in the
/// default keymap and followed through the keymap if rebound, see
/// `resolve_chord`; an editor also unlocks on an Escape with nothing else to
/// close) and,
/// for a BROWSER only, the omnibox (`cmd+l`, an app overlay, not the page
/// — the design doc: "the omnibox already does this"). A locked editor
/// does not carve `cmd+l` out: 2026-09-24, Ekin wants an editor's own
/// shortcuts (`editor_keys::editor_keeps`) to shadow the app's while
/// locked the same way Chrome's do for a browser, and Cmd+L there is
/// "select the line", not the address bar. Hardcoded rather than a keymap
/// lookup, the same way `is_workspace_switch` is: this is about what these
/// chords MEAN to the app, not about tracking a rebind.
fn is_locked_carveout(chord: &str, kind: Option<crate::saved_layout::CardKind>) -> bool {
    // Ctrl+Tab is the card switcher, a way OUT of a locked card like
    // Cmd+Escape; Chrome's own next-tab is Cmd+Shift+] here.
    if matches!(chord, "cmd+escape" | "ctrl+tab" | "ctrl+shift+tab") {
        return true;
    }
    chord == "cmd+l" && !kind.is_some_and(|k| k.has_editor_body())
}

/// Runs a command and then any `RunCommand` effects it queued, so a palette
/// entry that forwards to another command is one call for the ui.
pub fn run_with_effects(m: &mut Model, r: &CommandRegistry<Model>, id: &str) {
    r.run(id, m);
    let mut guard = 0;
    while let Some(i) = m
        .effects
        .iter()
        .position(|e| matches!(e, super::Effect::RunCommand(_)))
    {
        let super::Effect::RunCommand(next) = m.effects.remove(i) else {
            unreachable!()
        };
        guard += 1;
        if guard > 8 {
            break;
        }
        r.run(&next, m);
    }
    m.run_shifted = false;
}

#[cfg(test)]
mod tests {
    use super::super::palette_state::Source;
    use super::super::*;
    use super::*;
    use crate::backend::PaneEvent;
    use crate::grid::Size;
    use crate::saved_layout::CardKind;

    struct Harness {
        m: Model,
        r: CommandRegistry<Model>,
    }

    impl Harness {
        fn new() -> Harness {
            let mut r = CommandRegistry::new(|_| {});
            register_commands(&mut r);
            r.set_context(describe_context);
            let mut m = Model::new();
            m.view_size = Size { w: 1600., h: 1000. };
            // The placement, focus and swap tests below were written against
            // the fixed 69 by 80 card, the default until 2026-09-24; they are
            // about geometry, not about the default size, so they keep it.
            m.config.cards.width = 69.;
            m.config.cards.height = 80.;
            m.home = "/Users/me".into();
            m.start_dir = "/Users/me".into();
            m.now_ms = 1_000_000.;
            m.load_layout(None);
            // The placement tests count from one seeded terminal; the
            // welcome card a real first launch adds has its own tests.
            m.first_run = false;
            let mut seeded = false;
            m.seed_first_card(&mut seeded);
            m.take_effects();
            Harness { m, r }
        }

        fn run(&mut self, id: &str) -> Vec<Effect> {
            run_with_effects(&mut self.m, &self.r, id);
            self.m.take_effects()
        }

        fn focused(&self) -> &Card {
            self.m.focused().expect("a focused card")
        }
    }

    /// Four cards, the first focused on purpose; returns their ids.
    fn four_cards(h: &mut Harness) -> Vec<String> {
        for _ in 0..3 {
            h.run("card.new.terminal");
        }
        let ids: Vec<String> = h.m.cards.iter().map(|c| c.id.clone()).collect();
        assert_eq!(ids.len(), 4);
        // Making a card focuses it on purpose, which earns it a place;
        // start the story from a trail of one.
        h.m.focus_trail.clear();
        h.m.set_focus(Some(&ids[0]));
        ids
    }

    // Cmd+T lands in block order whatever is focused: focus the first
    // card, and the fifth still starts column three, the sixth goes under
    // it; close card 2 and the next Cmd+T fills its hole.
    #[test]
    fn new_cards_fill_the_block_whatever_is_focused() {
        let mut h = Harness::new();
        for _ in 0..3 {
            h.run("card.new.terminal");
        }
        let first = h.m.cards[0].clone();
        let (w, hgt) = (first.rect.w, first.rect.h);
        h.m.set_focus(Some(&first.id));
        h.run("card.new.terminal");
        h.run("card.new.terminal");
        let at = |c: &Card| {
            (
                ((c.rect.x - first.rect.x) / w).round() as i64,
                ((c.rect.y - first.rect.y) / hgt).round() as i64,
            )
        };
        let spots: Vec<(i64, i64)> = h.m.cards.iter().map(at).collect();
        assert_eq!(spots, [(0, 0), (1, 0), (0, 1), (1, 1), (2, 0), (2, 1)]);
        let second = h.m.cards[1].id.clone();
        h.m.set_focus(Some(&second));
        h.run("card.close");
        h.run("card.new.terminal");
        assert_eq!(at(h.m.cards.last().unwrap()), (1, 0), "the hole first");
    }

    // Cmd+Alt+Arrow across two cards on the way to a third leaves no trace:
    // the switcher's second row is the card you worked in, not one you
    // crossed.
    #[test]
    fn walking_through_cards_does_not_put_them_in_the_switcher() {
        let mut h = Harness::new();
        let ids = four_cards(&mut h);
        let t = h.m.now_ms;
        h.m.now_ms = t + 100.;
        h.m.focus_traversing(Some(&ids[1]));
        h.m.now_ms = t + 200.;
        h.m.focus_traversing(Some(&ids[2]));
        h.m.now_ms = t + 300.;
        h.m.focus_traversing(Some(&ids[3]));
        assert!(!h.m.focus_trail.contains(&ids[1]));
        assert!(!h.m.focus_trail.contains(&ids[2]));
        h.run("card.switcher.next");
        let s = h.m.switcher.clone().expect("the switcher is up");
        assert_eq!(s.list[0], ids[3], "the card you are in first");
        assert_eq!(
            s.list[1], ids[0],
            "then the one you chose, not the ones crossed"
        );
        assert_eq!(s.index, 1, "one press lands on it");
    }

    // Staying earns a walked-into card its place; so does typing into it.
    #[test]
    fn a_walked_into_card_earns_its_place_by_staying_or_typing() {
        let mut h = Harness::new();
        let ids = four_cards(&mut h);
        let t = h.m.now_ms;
        h.m.focus_traversing(Some(&ids[1]));
        h.m.tick(t + crate::switcher::TRAIL_DWELL_MS + 1.);
        assert_eq!(h.m.focus_trail.last(), Some(&ids[1]), "stayed in: earned");
        h.m.focus_traversing(Some(&ids[2]));
        h.m.note_input();
        assert_eq!(h.m.focus_trail.last(), Some(&ids[2]), "typed in: earned");
    }

    // A done card goes grey once it has been looked at, with the app in
    // front; the others stay green until you get to them.
    #[test]
    fn a_done_card_clears_once_seen() {
        use crate::agent_state::AgentState::{Done, None};
        let mut h = Harness::new();
        let ids = four_cards(&mut h);
        for id in &ids {
            h.m.card_mut(id).unwrap().agent = Done;
        }
        h.m.set_focus(Some(&ids[1]));
        let t = h.m.now_ms;
        h.m.tick(t);
        h.m.tick(t + crate::model::SEEN_MS - 1.);
        assert_eq!(
            h.m.card(&ids[1]).unwrap().agent,
            Done,
            "a glance is not a read"
        );
        assert!(h.m.done_seen_due(t + crate::model::SEEN_MS));
        h.m.tick(t + crate::model::SEEN_MS);
        assert_eq!(h.m.card(&ids[1]).unwrap().agent, None);
        assert_eq!(h.m.card(&ids[2]).unwrap().agent, Done, "not looked at");
        // With another app in front nothing is seen.
        h.m.app_active = false;
        h.m.set_focus(Some(&ids[2]));
        h.m.tick(t + 10_000.);
        h.m.tick(t + 20_000.);
        assert_eq!(h.m.card(&ids[2]).unwrap().agent, Done);
        // Typing into it reads it at once.
        h.m.app_active = true;
        h.m.note_input();
        assert_eq!(h.m.card(&ids[2]).unwrap().agent, None);
    }

    // A drawn right-click menu owns the keys and the wheel like any overlay,
    // and draws no dim sheet over the canvas: paint.rs dims for the palette
    // only (`Source::dims_canvas`), which a menu is not.
    #[test]
    fn a_drawn_menu_is_an_overlay_that_owns_the_keys() {
        let mut h = Harness::new();
        assert!(!h.m.overlay_open());
        h.m.menu = Some(crate::menu_nav::OpenMenu {
            nav: crate::menu_nav::MenuNav::new(vec![]),
            at: (10.0, 10.0),
        });
        assert!(h.m.overlay_open());
        assert!(h.m.modal_open());
        assert!(h.m.palette.source.is_none(), "no palette, so no dim sheet");
    }

    // Off the Mac with `ctrl`, every chord is shown as the platform's: the
    // panel, the palette, the menus and the keycast all go through
    // `shown_chord` / `shown_keymap` (#464). On the Mac, and with `super`,
    // the chords are the Mac's.
    #[test]
    fn chords_are_shown_as_the_platform_writes_them() {
        use crate::config::CommandModifier;
        let mut h = Harness::new();
        assert!(
            h.m.sync_platform_keys().is_empty(),
            "the default keymap maps cleanly"
        );
        assert_eq!(
            h.m.shown_chord_with(true, "cmd+t").as_deref(),
            Some("ctrl+shift+t")
        );
        assert_eq!(
            h.m.shown_chord_with(true, "ctrl+2").as_deref(),
            Some("alt+2")
        );
        assert_eq!(
            h.m.shown_chord_with(true, "cmd+ctrl+space"),
            None,
            "palette only"
        );
        assert_eq!(
            h.m.shown_chord_with(false, "cmd+t").as_deref(),
            Some("cmd+t")
        );
        let shown = h.m.shown_keymap_with(true);
        assert!(shown
            .iter()
            .any(|(c, id)| c == "ctrl+shift+t" && id == "card.new.terminal"));
        assert!(
            !shown.iter().any(|(_, id)| id == "app.emoji"),
            "no key, no row"
        );
        assert!(
            shown.iter().all(|(c, _)| !c.starts_with("cmd+")),
            "no Cmd off the Mac"
        );
        // Which platforms use the table.
        assert!(crate::model::uses_platform_keys(
            false,
            CommandModifier::Ctrl
        ));
        assert!(!crate::model::uses_platform_keys(
            false,
            CommandModifier::Super
        ));
        assert!(!crate::model::uses_platform_keys(
            true,
            CommandModifier::Ctrl
        ));
        // A changed keymap rebuilds the table.
        h.m.keymap.push(("cmd+u".into(), "card.close".into()));
        h.m.sync_platform_keys();
        assert_eq!(
            h.m.shown_chord_with(true, "cmd+u").as_deref(),
            Some("ctrl+shift+u")
        );
    }

    // Release commits: the selected card is focused; Escape leaves things
    // where they were. A card in another workspace brings its workspace.
    #[test]
    fn the_switcher_commits_to_the_selection_and_cancel_changes_nothing() {
        let mut h = Harness::new();
        let ids = four_cards(&mut h);
        h.m.set_focus(Some(&ids[1]));
        h.m.set_focus(Some(&ids[2]));
        h.run("card.switcher.next");
        h.run("card.switcher.next");
        h.m.switcher_cancel();
        assert!(h.m.switcher.is_none());
        assert_eq!(h.focused().id, ids[2], "cancel moved nothing");
        h.run("card.switcher.next");
        h.m.switcher_commit();
        assert!(h.m.switcher.is_none());
        assert_eq!(h.focused().id, ids[1], "back to the previous card");
        // Backwards from the top wraps to the oldest.
        h.run("card.switcher.prev");
        assert_eq!(h.m.switcher.as_ref().unwrap().index, 3);
    }

    // #101: with `ui.workspaceIsolation` the switcher lists this workspace's
    // cards only and the count is this workspace's.
    #[test]
    fn workspace_isolation_limits_the_switcher_and_the_count() {
        let mut h = Harness::new();
        let here = four_cards(&mut h);
        let first_workspace = h.m.here().len();
        h.run("workspace.new");
        h.run("card.new.terminal");
        let there = h.focused().id.clone();
        assert!(!here.contains(&there));
        let all = h.m.cards.len();
        assert!(
            all > first_workspace,
            "the new workspace has cards of its own"
        );
        h.m.set_focus(Some(&here[0]));
        // Off: the other workspace's card is a row and counts.
        assert_eq!(h.m.card_count(), all);
        h.run("card.switcher.next");
        assert_eq!(h.m.switcher.as_ref().unwrap().list.len(), all);
        h.m.switcher_cancel();
        h.m.apply_settings_text(r#"{"ui.workspaceIsolation": true}"#);
        h.run("workspace.prev");
        h.m.set_focus(Some(&here[0]));
        assert_eq!(h.m.card_count(), first_workspace);
        h.run("card.switcher.next");
        let list = h.m.switcher.as_ref().unwrap().list.clone();
        assert_eq!(list.len(), first_workspace);
        assert!(!list.contains(&there));
    }

    // Ctrl+Tab is a way out of a locked browser card, like Cmd+Escape.
    #[test]
    fn ctrl_tab_reaches_the_switcher_from_a_locked_card() {
        let mut h = Harness::new();
        let ids = four_cards(&mut h);
        h.m.set_focus(Some(&ids[1]));
        h.m.cards[1].kind = CardKind::Browser;
        h.m.cards[1].locked = true;
        assert_eq!(
            resolve_chord(&h.m, "ctrl+tab").as_deref(),
            Some("card.switcher.next")
        );
    }

    // The palette finds the keycast by the word people call it.
    #[test]
    fn the_palette_finds_the_keycast_by_its_name() {
        let h = Harness::new();
        let labels: Vec<(&str, &str)> =
            h.r.all()
                .iter()
                .map(|c| (c.id.as_str(), c.label.as_str()))
                .collect();
        let items = h.m.palette_items(Source::Commands, &labels);
        let ranked = crate::palette::rank(&items, "keycast", 10, |_| 0.);
        assert_eq!(
            ranked.items.first().map(|r| r.item.id.as_str()),
            Some("app.keycast")
        );
    }

    // A closed card's number goes back into use, and a card reopened after
    // its number was taken gets a free one rather than a twin.
    #[test]
    fn numbers_are_the_lowest_free_and_never_doubled() {
        assert_eq!(lowest_free_number(&[]), 1);
        assert_eq!(lowest_free_number(&[1, 2, 4]), 3);
        let mut h = Harness::new();
        h.run("card.new.terminal");
        h.run("card.new.terminal");
        let numbers = |h: &Harness| {
            let mut n: Vec<u32> = h.m.cards.iter().map(|c| c.number).collect();
            n.sort();
            n
        };
        assert_eq!(numbers(&h), [1, 2, 3]);
        // Close #2, and the next card is #2 again, not #4.
        let two = h.m.cards.iter().find(|c| c.number == 2).unwrap().clone();
        h.m.set_focus(Some(&two.id));
        h.run("card.close");
        h.run("card.new.terminal");
        assert_eq!(numbers(&h), [1, 2, 3]);
        // The old #2 comes back (Cmd+Z, `card.reopen`): not a second #2.
        h.m.reopen_card(two);
        let n = numbers(&h);
        assert_eq!(n.len(), 4);
        n.windows(2).for_each(|w| assert_ne!(w[0], w[1], "{n:?}"));
    }

    // Every default binding names a command that exists: a binding pointing
    // at nothing reads as a broken shortcut.
    #[test]
    fn every_default_binding_is_registered() {
        let h = Harness::new();
        let ids: Vec<&str> = h.r.all().iter().map(|c| c.id.as_str()).collect();
        let missing = crate::keymap::unregistered_bindings(&crate::keymap::default_keymap(), &ids);
        assert!(missing.is_empty(), "{missing:?}");
    }

    // #277: a command that needs a second action from you (a name, a file, a
    // choice) says so with an ellipsis, as every Mac menu does, in the palette
    // and in the context menu alike. Found by running every command on a
    // terminal, an editor and a browser card and seeing what is left open.
    #[test]
    fn a_command_that_asks_for_more_ends_its_label_with_an_ellipsis() {
        // Information to read, not an answer to give, and a save that asks only
        // for a file that has no name yet.
        const NO_ELLIPSIS: &[&str] = &["app.about", "app.shortcuts", "card.save", "help.whatsNew"];
        // Ask only with state the probe does not build (a group, a snippet
        // folder), so they are named here.
        const ALSO_ASK: &[&str] = &[
            "group.rename",
            "card.moveToWorkspace",
            "group.moveToWorkspace",
            "window.color",
            "card.size",
            "snippet.paste",
        ];
        let probe = Harness::new();
        let labels: Vec<(String, String)> = probe
            .r
            .all()
            .iter()
            .map(|c| (c.id.clone(), c.label.clone()))
            .collect();
        let mut missing = vec![];
        for (id, label) in &labels {
            let mut asks = ALSO_ASK.contains(&id.as_str());
            for kind in [CardKind::Terminal, CardKind::Editor, CardKind::Browser] {
                let mut h = Harness::new();
                let card = h.focused().id.clone();
                h.m.card_mut(&card).unwrap().kind = kind;
                h.m.card_mut(&card).unwrap().locked = kind != CardKind::Terminal;
                h.m.take_effects();
                run_with_effects(&mut h.m, &h.r, id);
                let effects = h.m.take_effects();
                asks |= h.m.modal_open()
                    || h.m.find.open
                    || effects.iter().any(|e| matches!(e, Effect::PickFile { .. }));
            }
            if asks && !NO_ELLIPSIS.contains(&id.as_str()) && !label.ends_with('\u{2026}') {
                missing.push(format!("{id} -> {label}"));
            }
        }
        assert!(
            missing.is_empty(),
            "these ask for more and need an ellipsis: {missing:#?}"
        );
        // and the other way: an ellipsis is a promise
        for (id, label) in &labels {
            if label.ends_with('\u{2026}') {
                assert!(!NO_ELLIPSIS.contains(&id.as_str()), "{id}");
            }
        }
    }

    // #278: a context menu names only registered commands, builds from the live
    // registry and keymap, and an item for a command that asks for more keeps
    // the label's ellipsis.
    #[test]
    fn the_context_menus_name_real_commands_and_build_from_the_registry() {
        use crate::context_menu::{self, Area, Row, Source};
        let mut h = Harness::new();
        // an editor focused: the tab strip's rows are per card kind
        let card = h.focused().id.clone();
        h.m.card_mut(&card).unwrap().kind = CardKind::Editor;
        for area in [
            Area::Terminal,
            Area::Frame,
            Area::Canvas,
            Area::Tab,
            Area::Editor,
            Area::Tree,
            Area::TabStrip,
        ] {
            for id in context_menu::command_ids(area) {
                assert!(
                    h.r.get(id).is_some(),
                    "{area:?} names {id}, which is not a command"
                );
            }
            let ctx = h.m.key_context();
            let rows = context_menu::rows(
                area,
                &Source {
                    context: &ctx,
                    label: &|id| h.r.get(id).map(|c| c.label.clone()),
                    chord: &|id| {
                        h.m.keymap
                            .iter()
                            .find(|(_, c)| c == id)
                            .map(|(k, _)| k.clone())
                    },
                    shown: &|c| Some(c.to_string()),
                    git: &|| None,
                    spelling: &|| None,
                },
            );
            fn items(rows: &[Row], out: &mut Vec<(String, String)>) {
                for r in rows {
                    match r {
                        Row::Item { command, title, .. } => {
                            out.push((command.clone(), title.clone()))
                        }
                        Row::Submenu { rows, .. } => items(rows, out),
                        Row::Separator => {}
                    }
                }
            }
            let mut all = vec![];
            items(&rows, &mut all);
            assert!(!all.is_empty(), "{area:?}");
            for (command, title) in all {
                let label = h.r.get(&command).unwrap().label.clone();
                // a table title may replace the label's, but never drops the promise
                if label.ends_with('\u{2026}') {
                    assert!(title.ends_with('\u{2026}'), "{command}: {label} -> {title}");
                }
            }
        }
    }

    // #908: the editor tab menu's file rows act on the active tab's file and
    // the card's folder, and are greyed in the palette when they cannot.
    #[test]
    fn the_editor_tab_file_commands_use_the_tabs_file_and_the_cards_folder() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        let cmds = [
            "editor.tab.reveal",
            "editor.tab.copyPath",
            "editor.tab.copyRelativePath",
        ];
        // A terminal: none of them.
        for c in cmds {
            assert!(!h.m.command_enabled(c), "{c}");
            assert!(h.run(c).is_empty(), "{c}");
        }
        // An untitled editor tab: still none.
        h.m.card_mut(&id).unwrap().kind = CardKind::Editor;
        let ctx = h.m.key_context();
        assert!(!ctx.editor_tab_has_file && !ctx.editor_tab_has_relative_path);
        assert!(h.run("editor.tab.copyPath").is_empty());
        assert_eq!(h.m.notice.as_deref(), Some("the tab has no file"));
        // A file with no folder: its path, no relative one.
        h.m.card_mut(&id).unwrap().path = Some("/r/src/main.rs".into());
        assert!(h.m.command_enabled("editor.tab.copyPath"));
        assert!(!h.m.command_enabled("editor.tab.copyRelativePath"));
        assert!(h
            .run("editor.tab.reveal")
            .contains(&Effect::RevealInFinder("/r/src/main.rs".into())));
        assert!(h
            .run("editor.tab.copyPath")
            .contains(&Effect::Copy("/r/src/main.rs".into())));
        assert!(h.run("editor.tab.copyRelativePath").is_empty());
        // Inside the card's folder: the relative path too.
        h.m.card_mut(&id).unwrap().root = Some("/r".into());
        assert!(h.m.key_context().editor_tab_has_relative_path);
        assert!(h
            .run("editor.tab.copyRelativePath")
            .contains(&Effect::Copy("src/main.rs".into())));
        // Outside it: not.
        h.m.card_mut(&id).unwrap().root = Some("/elsewhere".into());
        assert!(!h.m.command_enabled("editor.tab.copyRelativePath"));
    }

    // The terminal menu's Copy, Paste and Search act on a terminal card only.
    #[test]
    fn the_terminal_menu_commands_reach_the_ui_only_for_a_terminal() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        for command in [
            "terminal.copy",
            "terminal.paste",
            "terminal.searchSelection",
        ] {
            let effects = h.run(command);
            assert!(
                effects
                    .iter()
                    .any(|e| matches!(e, Effect::Terminal { card_id, .. } if *card_id == id)),
                "{command}"
            );
        }
        h.m.card_mut(&id).unwrap().kind = CardKind::Editor;
        let effects = h.run("terminal.copy");
        assert!(effects
            .iter()
            .all(|e| !matches!(e, Effect::Terminal { .. })));
    }

    #[test]
    fn every_label_carries_its_domain_prefix() {
        let h = Harness::new();
        for c in h.r.all() {
            // The two split labels and `Run a command` are the reference's exceptions.
            let exempt = c.id.starts_with("card.split.") || c.id == "app.palette";
            assert!(exempt || c.label.contains(':'), "{} -> {}", c.id, c.label);
        }
    }

    // The first-card effect fires ONCE: closing the last card must reach an
    // empty canvas, not a replacement.
    #[test]
    fn the_first_card_is_seeded_once() {
        let mut h = Harness::new();
        assert_eq!(h.m.cards.len(), 1);
        assert!(h.m.selection.focused_id.is_some());
        let mut seeded = true;
        h.run("card.close");
        h.m.seed_first_card(&mut seeded);
        assert!(h.m.cards.is_empty());
        assert_eq!(h.m.selection.focused_id, None);
    }

    // A first launch (no save file) seeds the "Start here" card alone,
    // focused; the newcomer makes the first terminal from it.
    #[test]
    fn a_first_launch_opens_only_the_welcome_card() {
        let mut m = Model::new();
        m.view_size = Size { w: 1600., h: 1000. };
        m.home = "/Users/me".into();
        m.start_dir = "/Users/me".into();
        m.load_layout(None);
        assert!(m.first_run);
        let mut seeded = false;
        m.seed_first_card(&mut seeded);
        assert_eq!(m.cards.len(), 1);
        let welcome = crate::welcome::welcome_path()
            .to_string_lossy()
            .into_owned();
        let card = m.focused().unwrap();
        assert_eq!(card.kind, CardKind::Page);
        assert_eq!(card.path.as_deref(), Some(welcome.as_str()));
        assert!(m.layout_undo.is_empty(), "the seed is not an undo step");
        // Centred in the window (screen point = (world - origin) * scale),
        // at once rather than by a glide.
        let r = card.rect;
        let v = m.viewport;
        let centre_x = (r.x + r.w / 2. - v.x) * v.scale;
        let centre_y = (r.y + r.h / 2. - v.y) * v.scale;
        assert!((centre_x - 800.).abs() < 1., "x centre {centre_x}");
        assert!((centre_y - 500.).abs() < 1., "y centre {centre_y}");
        assert!(!m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::AnimatePan { .. } | Effect::AnimateFit(_))));
    }

    // What the welcome card promises: Cmd+T opens the first terminal
    // beside it, and Cmd+Alt+Left comes back to it.
    #[test]
    fn the_first_terminal_opens_right_of_the_welcome_card() {
        let mut r = CommandRegistry::new(|_| {});
        register_commands(&mut r);
        let mut m = Model::new();
        m.view_size = Size { w: 1600., h: 1000. };
        m.home = "/Users/me".into();
        m.start_dir = "/Users/me".into();
        m.load_layout(None);
        let mut seeded = false;
        m.seed_first_card(&mut seeded);
        let welcome = m.focused().unwrap().clone();
        run_with_effects(&mut m, &r, "card.new.terminal");
        let term = m.focused().unwrap().clone();
        assert_eq!(term.kind, CardKind::Terminal);
        assert!(term.rect.x > welcome.rect.x, "beside it, to the right");
        assert_eq!(term.rect.y, welcome.rect.y);
        run_with_effects(&mut m, &r, "focus.move.left");
        assert_eq!(m.focused().unwrap().id, welcome.id);
    }

    // An existing canvas that happens to be empty gets the one terminal.
    #[test]
    fn a_later_launch_on_an_empty_canvas_gets_no_welcome_card() {
        let mut m = Model::new();
        m.view_size = Size { w: 1600., h: 1000. };
        m.home = "/Users/me".into();
        m.start_dir = "/Users/me".into();
        m.load_layout(Some("{}"));
        assert!(!m.first_run);
        let mut seeded = false;
        m.seed_first_card(&mut seeded);
        assert_eq!(m.cards.len(), 1);
    }

    #[test]
    fn help_docs_opens_the_first_page_with_the_folder_beside_it() {
        let mut h = Harness::new();
        h.run("help.docs");
        let dir = crate::help_docs::docs_dir().to_string_lossy().into_owned();
        let card = h.focused().clone();
        assert_eq!(card.kind, CardKind::Editor);
        assert_eq!(card.root.as_deref(), Some(dir.as_str()));
        assert!(card.explorer, "the tree is the table of contents");
        assert!(card
            .path
            .as_deref()
            .unwrap()
            .ends_with(crate::help_docs::FIRST_PAGE));
        h.run("help.docs");
        assert_eq!(h.m.cards.len(), 2, "a second run focuses the open one");
    }

    #[test]
    fn help_welcome_opens_the_card_once() {
        let mut h = Harness::new();
        h.run("help.welcome");
        assert_eq!(h.m.cards.len(), 2);
        assert_eq!(h.focused().kind, CardKind::Page);
        h.run("help.welcome");
        assert_eq!(h.m.cards.len(), 2, "a second run focuses the open one");
    }

    #[test]
    fn help_changelog_opens_the_card_once_beside_the_focused_one() {
        let mut h = Harness::new();
        let first = h.focused().rect;
        h.run("help.changelog");
        assert_eq!(h.m.cards.len(), 2);
        assert_eq!(h.focused().kind, CardKind::Page);
        let path = crate::changelog::changelog_path()
            .to_string_lossy()
            .into_owned();
        assert_eq!(h.focused().path.as_deref(), Some(path.as_str()));
        assert!(h.focused().rect.x > first.x, "beside, not over");
        h.run("help.changelog");
        assert_eq!(h.m.cards.len(), 2, "a second run focuses the open one");
    }

    // New cards take the first free slot AFTER the active card: beside it.
    #[test]
    fn a_new_card_opens_beside_the_active_one() {
        let mut h = Harness::new();
        let first = h.focused().rect;
        h.run("card.new.terminal");
        let second = h.focused().rect;
        assert_eq!(h.m.cards.len(), 2);
        assert_eq!(second.y, first.y);
        assert!(second.x > first.x, "{second:?} beside {first:?}");
    }

    // #509: opt-in. A new terminal card opened from a terminal card starts
    // in that card's directory; anything else still starts at startingDir.
    #[test]
    fn a_new_card_can_inherit_the_directory_when_the_setting_is_on() {
        let mut h = Harness::new();
        let first = h.focused().id.clone();
        h.m.card_mut(&first).unwrap().cwd = "/Users/me/Code/api".into();
        let start = h.m.start_dir.clone();
        h.run("card.new.terminal");
        assert_eq!(h.focused().cwd, start, "off by default");

        h.m.apply_settings_text(r#"{"cards.newCardInheritsDirectory": true}"#);
        h.m.set_focus(Some(&first));
        h.run("card.new.terminal");
        assert_eq!(h.focused().cwd, "/Users/me/Code/api");
        h.m.set_focus(Some(&first));
        h.run("card.new.ungrouped");
        assert_eq!(h.focused().cwd, "/Users/me/Code/api");
    }

    // A new card takes the GROUP and not the directory. Opening a card to
    // start something else and landing in the last card's directory is a
    // surprise you only notice after you have run the wrong command there.
    #[test]
    fn a_new_card_inherits_the_group_but_never_the_directory() {
        let mut h = Harness::new();
        let first = h.focused().id.clone();
        h.m.card_mut(&first).unwrap().cwd = "/Users/me/Code/api".into();
        let g = h.m.add_group("api");
        h.m.card_mut(&first).unwrap().group_id = Some(g.clone());
        let start = h.m.start_dir.clone();
        h.run("card.new.terminal");
        assert_eq!(h.focused().group_id.as_deref(), Some(g.as_str()));
        assert_eq!(h.focused().cwd, start, "a new card starts at startingDir");
        h.m.set_focus(Some(&first));
        h.run("card.new.ungrouped");
        assert_eq!(h.focused().group_id, None);
        assert_eq!(h.focused().cwd, start);
    }

    // The other half of the rule: a split IS about carrying on where you
    // are, so it keeps the directory. This is the pair that has to move
    // together; changing one without the other is the bug being fixed.
    #[test]
    fn a_split_keeps_the_directory_it_was_carved_out_of() {
        let mut h = Harness::new();
        let first = h.focused().id.clone();
        h.m.card_mut(&first).unwrap().cwd = "/Users/me/Code/api".into();
        h.run("card.split.right");
        assert_eq!(h.focused().cwd, "/Users/me/Code/api");
    }

    // The restart is safe only because the daemon backend DETACHES on quit:
    // the shells and whatever is running in them survive and the cards
    // adopt them again. On a local pty the same chord would end every
    // process in every card, so it refuses and says why instead.
    #[test]
    fn restart_refuses_on_a_backend_that_would_kill_the_shells() {
        use crate::config::TerminalBackend;
        let mut h = Harness::new();

        h.m.config.terminal.backend = TerminalBackend::Pty;
        let effects = h.run("app.restart");
        assert!(
            !effects.iter().any(|e| matches!(e, Effect::Restart)),
            "pty must not restart"
        );
        assert!(h.m.notice.is_some(), "and it says why");

        h.m.config.terminal.backend = TerminalBackend::Tmux;
        let effects = h.run("app.restart");
        assert!(!effects.iter().any(|e| matches!(e, Effect::Restart)));

        // The daemon keeps the shells, so it may — WHERE IT EXISTS. On
        // Windows `Panes::start` falls back to local shells for it, so
        // asking for the daemon in settings must not unlock a restart that
        // would kill every one of them (`backend::detaches_on_quit`).
        h.m.config.terminal.backend = TerminalBackend::Daemon;
        let effects = h.run("app.restart");
        assert_eq!(
            effects.iter().any(|e| matches!(e, Effect::Restart)),
            cfg!(not(windows)),
            "the daemon restarts where it runs, and nowhere else"
        );
    }

    // Focus after a close goes back to the card focused BEFORE the closed
    // one: an editor opened from a terminal closes back onto the terminal,
    // however the cards lie.
    #[test]
    fn closing_returns_to_the_card_focused_before() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        h.run("card.new.terminal");
        let c = h.focused().id.clone();
        // c is nearest to b; a was focused last.
        h.m.set_focus(Some(&a));
        h.m.set_focus(Some(&b));
        // a is off screen: the close pans to it.
        h.m.card_mut(&a).unwrap().rect.x += 20_000.;
        let effects = h.run("card.close");
        assert_eq!(h.focused().id, a);
        assert!(h.m.card(&b).is_none());
        assert!(effects
            .iter()
            .any(|e| matches!(e, Effect::AnimatePan { .. })));
        // And back once more, past the closed card, to c.
        h.run("card.close");
        assert_eq!(h.focused().id, c);
    }

    // With no trail to follow (a restart has none), the NEAREST card by
    // geometry, not the next in the list.
    #[test]
    fn closing_hands_focus_to_the_nearest_card() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        h.run("card.new.terminal");
        let c = h.focused().id.clone();
        // Put c far away, then close b: a is nearest.
        h.m.card_mut(&c).unwrap().rect.x += 20_000.;
        h.m.set_focus(Some(&b));
        h.m.focus_trail.clear();
        let effects = h.run("card.close");
        assert_eq!(h.focused().id, a);
        assert!(h.m.card(&b).is_none());
        // No pane yet, so nothing to kill; the log line is there.
        assert!(effects
            .iter()
            .any(|e| matches!(e, Effect::Log(l) if l.starts_with("close "))));
    }

    // The mask is a toggle on the focused card, a maximised one included.
    #[test]
    fn masking_toggles_the_focused_card() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.m.selection.maximized = true;
        h.run("card.mask");
        assert!(h.m.card(&id).unwrap().masked);
        h.run("card.mask");
        assert!(!h.m.card(&id).unwrap().masked);
    }

    // `ift attach` displacing the app is not an exit: the card stays, with
    // its pane, marked so the ui can take the session back later.
    #[test]
    fn a_detached_pane_marks_the_card_and_closes_nothing() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.m.card_mut(&id).unwrap().pane_id = Some(7);
        h.m.apply_pane_event(7, &PaneEvent::Detached);
        let card = h.m.card(&id).unwrap();
        assert!(card.displaced);
        assert_eq!(card.pane_id, Some(7));
        assert_eq!(h.m.cards.len(), 1);
    }

    #[test]
    fn a_shell_exit_closes_the_card_the_same_way() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.m.card_mut(&id).unwrap().pane_id = Some(7);
        h.m.apply_pane_event(7, &PaneEvent::Exited { code: 0 });
        assert!(h.m.cards.is_empty());
        // Already exited: no kill.
        assert!(!h
            .m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::KillPane(_))));
    }

    // A split halves the card; closing the new half gives the space back.
    #[test]
    fn a_split_half_reclaims_its_partner_on_close() {
        let mut h = Harness::new();
        let original = h.focused().rect;
        let kept_id = h.focused().id.clone();
        h.run("card.split.right");
        let made = h.focused().clone();
        assert_eq!(made.split_from.as_deref(), Some(kept_id.as_str()));
        assert!(h.m.card(&kept_id).unwrap().rect.w < original.w);
        let effects = h.run("card.close");
        assert_eq!(h.m.card(&kept_id).unwrap().rect, original);
        assert_eq!(h.focused().id, kept_id);
        assert!(effects
            .iter()
            .any(|e| matches!(e, Effect::MarkSwap(ids) if ids.len() == 1 && ids[0].0 == kept_id && ids[0].1 != original)));
        // A soft group of one is nothing.
        assert_eq!(h.m.card(&kept_id).unwrap().soft_group_id, None);
    }

    // "#7" is how a card is named to somebody else, shown ahead of the
    // label. Since 2026-09-24 a closed card's number goes back into use, so
    // numbers stay small (Ekin: a week of cards would have read #2332).
    #[test]
    fn cards_are_numbered_and_the_number_leads_the_label() {
        let mut h = Harness::new();
        let first = h.focused().clone();
        assert_eq!(first.number, 1);
        assert!(h.m.numbered_label(&first).starts_with("#1 "));
        h.run("card.new.terminal");
        assert_eq!(h.focused().number, 2);
        h.run("card.close");
        h.run("card.new.terminal");
        assert_eq!(h.focused().number, 2, "a closed card's number is reused");
        // The bare label is for names that become something else.
        assert!(!h.m.label_of(h.focused()).starts_with('#'));
    }

    // Split down to a quarter and keep only the quarter: the other three
    // close without the survivor growing, the space stays free, and the
    // survivor is no longer half of a pair.
    #[test]
    fn close_leave_keeps_the_partner_at_its_size() {
        let mut h = Harness::new();
        let kept_id = h.focused().id.clone();
        h.run("card.split.right");
        let half = h.m.card(&kept_id).unwrap().rect;
        let made = h.focused().id.clone();
        let effects = h.run("card.close.leave");
        assert!(h.m.card(&made).is_none());
        assert_eq!(h.m.card(&kept_id).unwrap().rect, half, "not reclaimed");
        assert!(!effects.iter().any(|e| matches!(e, Effect::MarkSwap(_))));
        assert_eq!(h.focused().id, kept_id);
        assert_eq!(h.m.card(&kept_id).unwrap().soft_group_id, None);
        // The space is free, and the phantom beside the survivor is the
        // survivor's size, so the arrow lands exactly in the freed half.
        h.run("focus.move.right");
        let phantom = h.m.selection.phantom.clone().expect("a slot, not a card");
        assert_eq!((phantom.rect.w, phantom.rect.h), (half.w, half.h));
        assert!(phantom.rect.x > half.x + half.w - 1.);
        h.run("focus.move.left");
        assert_eq!(h.focused().id, kept_id);
        // And the survivor can be moved into it.
        h.run("card.swap.right");
        let moved = h.m.card(&kept_id).unwrap().rect;
        assert!(
            moved.x > half.x && (moved.y - half.y).abs() < 1.,
            "{moved:?} right of {half:?}"
        );
    }

    // The way back up: a quarter kept after Cmd+Ctrl+W grows to the
    // default size from its corner when the space is free, and stays put
    // with a word when a card is in the way.
    // A resize keeps the top-left corner, so a smaller card sits far from its
    // neighbour; sliding closes the gap from the keyboard, undoably.
    #[test]
    fn a_card_slides_into_the_gap_a_resize_left() {
        let mut h = Harness::new();
        let left = h.focused().id.clone();
        h.run("card.new.terminal");
        let right = h.focused().id.clone();
        assert_ne!(left, right);
        // Shrink the right card to a half and slide it back toward the left one.
        h.run("card.size.reset");
        let before = h.m.card(&right).unwrap().rect;
        let anchor = h.m.card(&left).unwrap().rect;
        // Pull the card away to make a gap, as a resize of the left one would.
        h.m.card_mut(&right).unwrap().rect.x += 400.;
        h.m.set_focus(Some(&right));
        h.run("card.slide.left");
        let slid = h.m.card(&right).unwrap().rect;
        let (l, r) = if slid.x > anchor.x {
            (anchor, slid)
        } else {
            (slid, anchor)
        };
        assert!(
            (r.x - (l.x + l.w) - h.m.gap()).abs() < 1.,
            "one gutter apart: {anchor:?} {slid:?} (was {before:?})"
        );
        // Snug now: a second slide says so and moves nothing.
        let at = h.m.card(&right).unwrap().rect;
        h.run("card.slide.left");
        assert_eq!(h.m.card(&right).unwrap().rect, at);
        assert!(h.m.notice.as_deref().is_some_and(|n| n.contains("nowhere")));
        // Cmd+Z puts it back where the gap was.
        h.run("layout.undo");
        assert!(h.m.card(&right).unwrap().rect.x > at.x);
    }

    #[test]
    fn the_slide_chords_are_bound_and_the_commands_exist() {
        let h = Harness::new();
        for dir in ["left", "right", "up", "down"] {
            let id = format!("card.slide.{dir}");
            assert!(h.r.get(&id).is_some(), "{id} is registered");
            assert!(
                h.m.keymap.iter().any(|(_, bound)| *bound == id),
                "{id} has a default chord"
            );
        }
    }

    // Reading mode (#313): Cmd+1 on a fitted terminal card zooms to the card's
    // bottom, Cmd+Up and Cmd+Down pan along it and only while it is on, typing
    // returns to the bottom, Cmd+1 or Cmd+2 leaves.
    #[test]
    fn cmd1_on_a_fitted_terminal_card_enters_reading_mode() {
        let mut h = Harness::new();
        h.m.view_size = crate::grid::Size { w: 3840., h: 2000. };
        let id = h.focused().id.clone();
        h.m.set_focus(Some(&id));
        // Cmd+Up is the program's until the mode is on.
        assert_eq!(resolve_chord(&h.m, "cmd+arrowup"), None);
        h.run("canvas.zoom.fitCard");
        assert!(h.m.framing && h.m.reading.is_none());
        let effects = h.run("canvas.zoom.fitCard");
        let scale = h.m.config.ui.card_zoom;
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, Effect::AnimateFit(v) if v.scale == scale)),
            "zoomed to ui.cardZoom: {effects:?}"
        );
        assert!(h.m.reading.is_some());
        assert_eq!(
            resolve_chord(&h.m, "cmd+arrowup").as_deref(),
            Some("canvas.zoom.cardBottom.up")
        );
        assert_eq!(
            resolve_chord(&h.m, "cmd+arrowdown").as_deref(),
            Some("canvas.zoom.cardBottom.down")
        );

        // Panning up moves toward the card's top, never past it.
        let bottom = h.m.reading.as_ref().unwrap().y;
        h.run("canvas.zoom.cardBottom.up");
        let up = h.m.reading.as_ref().unwrap().y;
        assert!(up < bottom);
        for _ in 0..500 {
            h.run("canvas.zoom.cardBottom.up");
        }
        let top = h.m.reading.as_ref().unwrap().y;
        assert_eq!(top, h.m.reading.as_ref().unwrap().frame.lo);
        // Typing goes back to the bottom and keeps the mode.
        h.m.note_input();
        assert_eq!(h.m.reading.as_ref().unwrap().y, bottom);
        h.run("canvas.zoom.cardBottom.down");
        assert_eq!(
            h.m.reading.as_ref().unwrap().y,
            bottom,
            "already at the bottom"
        );

        // Cmd+1 leaves, back to the plain fit; Cmd+1 again is reading again.
        h.run("canvas.zoom.fitCard");
        assert!(h.m.reading.is_none() && h.m.framing);
        assert_eq!(resolve_chord(&h.m, "cmd+arrowup"), None);
        h.run("canvas.zoom.fitCard");
        assert!(h.m.reading.is_some());
        // Cmd+2 leaves too, and the keys are the program's again.
        h.run("canvas.zoom.fitAll");
        assert!(h.m.reading.is_none() && !h.m.framing);
    }

    #[test]
    fn card_zoom_zero_turns_the_second_cmd1_off() {
        let mut h = Harness::new();
        h.m.view_size = crate::grid::Size { w: 3840., h: 2000. };
        h.m.config.ui.card_zoom = 0.;
        let id = h.focused().id.clone();
        h.m.set_focus(Some(&id));
        h.run("canvas.zoom.fitCard");
        h.run("canvas.zoom.fitCard");
        assert!(h.m.reading.is_none(), "a second Cmd+1 is only a fit again");
        h.run("canvas.zoom.cardBottom");
        assert!(h.m.reading.is_none());
        assert!(h
            .m
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("ui.cardZoom")));
    }

    #[test]
    fn reading_mode_is_for_terminal_cards_and_a_hand_pan_leaves_it() {
        let mut h = Harness::new();
        h.m.view_size = crate::grid::Size { w: 3840., h: 2000. };
        let id = h.focused().id.clone();
        h.m.cards[0].kind = CardKind::Editor;
        h.m.set_focus(Some(&id));
        h.run("canvas.zoom.fitCard");
        h.run("canvas.zoom.fitCard");
        assert!(h.m.reading.is_none(), "an editor card never reads");
        h.m.cards[0].kind = CardKind::Terminal;
        h.run("canvas.zoom.cardBottom");
        assert!(h.m.reading.is_some());
        h.m.stop_framing(); // what a pan or a wheel zoom does
        assert!(h.m.reading.is_none());
        h.run("canvas.zoom.cardBottom.up");
        assert!(h
            .m
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("not zoomed on a card")));
    }

    // The palette is the way to every command: a locked editor or browser
    // card does not swallow its chord (#334).
    #[test]
    fn the_palette_opens_from_a_locked_card() {
        for kind in [CardKind::Editor, CardKind::Browser] {
            let mut h = Harness::new();
            let id = h.m.cards[0].id.clone();
            h.m.cards[0].kind = kind;
            h.m.cards[0].locked = true;
            h.m.set_focus(Some(&id));
            assert_eq!(
                resolve_chord(&h.m, "cmd+shift+p").as_deref(),
                Some("app.palette"),
                "{kind:?}"
            );
            // The lock still holds for a chord the app has no business with.
            assert_eq!(resolve_chord(&h.m, "cmd+shift+alt+ctrl+9"), None);
        }
    }

    // A right-click on one of several selected cards keeps the selection
    // (#346): the model says so, and one outside it is not in it.
    #[test]
    fn a_card_of_a_multi_selection_is_recognised() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        h.run("card.new.terminal");
        let c = h.focused().id.clone();
        assert!(!h.m.in_multi_selection(&c), "one card is no selection");
        h.m.set_focus(Some(&a));
        h.m.extend_to(&b);
        assert_eq!(h.m.selected_ids().len(), 2);
        assert!(h.m.in_multi_selection(&a) && h.m.in_multi_selection(&b));
        assert!(!h.m.in_multi_selection(&c), "a card outside is not in it");
    }

    #[test]
    fn full_size_restores_the_default_when_the_space_is_free() {
        let mut h = Harness::new();
        let kept = h.focused().id.clone();
        let original = h.focused().rect;
        h.run("card.split.right");
        let half = h.m.card(&kept).unwrap().rect;
        assert!(half.w < original.w);
        h.m.set_focus(Some(&kept));
        // The split partner blocks the right, so it grows LEFT into the
        // free canvas, its right edge where it was (card #96's case).
        let effects = h.run("card.size.reset");
        let grown = h.m.card(&kept).unwrap().rect;
        assert_eq!(grown.w, original.w, "{grown:?}");
        assert_eq!(grown.x + grown.w, half.x + half.w, "the right edge stays");
        assert!(
            effects.iter().any(|e| matches!(e, Effect::MarkSwap(_))),
            "animated"
        );
        // Already the default size: nothing to grow into, and it says so.
        h.run("card.size.reset");
        assert_eq!(h.m.card(&kept).unwrap().rect, grown);
        assert!(h.m.notice.as_deref().is_some_and(|n| n.contains("no room")));

        // Close the partner leaving its space: the top-left corner grows
        // back into it, and the card is where it started.
        let mut h = Harness::new();
        let kept = h.focused().id.clone();
        let original = h.focused().rect;
        h.run("card.split.right");
        let partner = h.m.cards.iter().find(|c| c.id != kept).unwrap().id.clone();
        h.m.set_focus(Some(&partner));
        h.run("card.close.leave");
        h.m.set_focus(Some(&kept));
        h.run("card.size.reset");
        assert_eq!(h.m.card(&kept).unwrap().rect, original);
        assert_eq!(h.m.card(&kept).unwrap().soft_group_id, None);
    }

    // Cmd+R in a locked editor (#602): the ui is asked for the file's symbols,
    // they are the palette's rows in order with their kind as the hint, and a
    // pick is a go-to-line.
    #[test]
    fn go_to_symbol_lists_the_outline_and_a_pick_goes_to_the_line() {
        use crate::model::SymbolRow;
        use crate::saved_layout::CardKind;
        let mut h = Harness::new();
        let id = h.m.add_card(
            "/h",
            NewCard {
                kind: CardKind::Editor,
                path: Some("/h/a.rs".into()),
                ..Default::default()
            },
        );
        h.m.set_focus(Some(&id));
        h.m.card_mut(&id).unwrap().locked = true;
        assert_eq!(
            resolve_chord(&h.m, "cmd+r").as_deref(),
            Some("editor.goToSymbol"),
            "in the text, Cmd+R is not the terminal's redraw"
        );
        let effects = h.run("editor.goToSymbol");
        assert!(effects.iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::GoToSymbol,
                ..
            }
        )));
        h.m.open_symbols(
            &id,
            vec![
                SymbolRow {
                    name: "S".into(),
                    kind: "struct".into(),
                    line: 3,
                    depth: 0,
                },
                SymbolRow {
                    name: "new".into(),
                    kind: "fn".into(),
                    line: 8,
                    depth: 1,
                },
            ],
        );
        assert_eq!(h.m.palette.source, Some(Source::Symbols));
        assert!(Source::Symbols.keeps_its_order());
        let items = h.m.palette_items(Source::Symbols, &[]);
        assert_eq!(items[1].label, "  new");
        assert_eq!(items[1].hint.as_deref(), Some("fn"));
        h.m.effects.clear();
        h.m.palette_run(Source::Symbols, &items[1].id);
        assert_eq!(h.m.card(&id).unwrap().line, Some(8));
        assert!(h.m.effects.iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::GoToLine,
                ..
            }
        )));
    }

    // Spell check (#850): each command asks the focused editor; the guesses
    // are the palette's rows in the checker's order, and a pick, from the
    // palette or the menu, replaces the word by the guess's index.
    #[test]
    fn spelling_commands_reach_the_editor_and_a_pick_replaces_the_word() {
        use crate::saved_layout::CardKind;
        let mut h = Harness::new();
        let id = h.m.add_card(
            "/h",
            NewCard {
                kind: CardKind::Editor,
                path: Some("/h/a.md".into()),
                ..Default::default()
            },
        );
        h.m.set_focus(Some(&id));
        for (cmd, act) in [
            ("editor.spelling.next", SpellAct::Next),
            ("editor.spelling.suggest", SpellAct::Suggest),
            ("editor.spelling.learn", SpellAct::Learn),
            ("editor.spelling.ignore", SpellAct::Ignore),
        ] {
            let effects = h.run(cmd);
            assert!(
                effects.iter().any(|e| matches!(
                    e,
                    Effect::Editor { action: EditorAction::Spelling(a), .. } if *a == act
                )),
                "{cmd}"
            );
        }
        h.m.open_spelling(&id, "teh", vec!["the".into(), "ten".into()]);
        assert_eq!(h.m.palette.source, Some(Source::Spelling));
        let items = h.m.palette_items(Source::Spelling, &[]);
        assert_eq!(items[0].label, "the");
        h.m.effects.clear();
        h.m.palette_run(Source::Spelling, &items[1].id);
        assert!(h.m.effects.iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::Spelling(SpellAct::Use(1)),
                ..
            }
        )));
        h.m.effects.clear();
        let pick = format!("{}0", crate::context_menu::SPELL_PICK);
        assert!(h.m.menu_spell_pick(&pick));
        assert!(h.m.effects.iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::Spelling(SpellAct::Use(0)),
                ..
            }
        )));
        assert!(!h.m.menu_spell_pick("card.close"));
        // No guesses: a notice, no empty palette.
        h.m.close_palette(false);
        h.m.open_spelling(&id, "xqzt", vec![]);
        assert_ne!(h.m.palette.source, Some(Source::Spelling));
    }

    // Cmd+P (#602): in an editor card it asks the ui for the file list; the
    // list becomes the palette's rows; a pick is a tab, and a file already
    // open is switched to rather than opened twice. Anywhere else it is
    // nothing.
    #[test]
    fn go_to_file_lists_the_folder_and_a_pick_opens_or_switches_to_a_tab() {
        use crate::saved_layout::CardKind;
        let mut h = Harness::new();
        assert!(
            !h.run("editor.goToFile")
                .iter()
                .any(|e| matches!(e, Effect::Editor { .. })),
            "not on a terminal"
        );
        let id = h.m.add_card(
            "/h",
            NewCard {
                kind: CardKind::Editor,
                path: Some("/h/a.rs".into()),
                ..Default::default()
            },
        );
        h.m.set_focus(Some(&id));
        let effects = h.run("editor.goToFile");
        assert!(effects.iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::GoToFile,
                ..
            }
        )));
        // The ui would have listed the folder; stand in for it.
        h.m.open_quick_files(&id, "/h/", vec!["a.rs".into(), "src/b.rs".into()]);
        assert_eq!(h.m.palette.source, Some(Source::Files));
        let items = h.m.palette_items(Source::Files, &[]);
        assert_eq!(
            items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            ["a.rs", "src/b.rs"]
        );
        h.m.palette_run(Source::Files, "src/b.rs");
        assert_eq!(h.m.card(&id).unwrap().tabs, vec!["/h/a.rs", "/h/src/b.rs"]);
        assert_eq!(h.m.card(&id).unwrap().path.as_deref(), Some("/h/src/b.rs"));
        h.m.open_quick_files(&id, "/h", vec!["a.rs".into()]);
        h.m.palette_run(Source::Files, "a.rs");
        let card = h.m.card(&id).unwrap();
        assert_eq!(card.tabs.len(), 2, "switched, not opened again");
        assert_eq!(card.path.as_deref(), Some("/h/a.rs"));
    }

    // "Git: switch branch…" (#750): an editor asks for its file's branches;
    // the rows lead with the current one and keep the full ref as the id; a
    // pick of another branch asks the ui to switch, the current one does not.
    #[test]
    fn switch_branch_lists_the_branches_and_a_pick_switches() {
        use crate::git_branches::parse;
        use crate::saved_layout::CardKind;
        let mut h = Harness::new();
        let id = h.m.add_card(
            "/h",
            NewCard {
                kind: CardKind::Editor,
                path: Some("/h/a.rs".into()),
                ..Default::default()
            },
        );
        h.m.set_focus(Some(&id));
        let effects = h.run("git.switchBranch");
        assert!(effects.contains(&Effect::ListBranches("/h/a.rs".into())));
        // The ui would have asked git; stand in for it.
        let rows = parse(" \trefs/heads/dev\n*\trefs/heads/main\n \trefs/remotes/origin/x\n");
        h.m.open_branches("/h", rows.clone());
        assert_eq!(h.m.palette.source, Some(Source::Branches));
        let items = h.m.palette_items(Source::Branches, &[]);
        assert_eq!(
            items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
            ["main", "dev", "origin/x"]
        );
        assert_eq!(items[0].hint.as_deref(), Some("current"));
        h.m.palette_run(Source::Branches, "refs/heads/main");
        assert!(!h
            .m
            .effects
            .iter()
            .any(|e| matches!(e, Effect::SwitchBranch { .. })));
        h.m.open_branches("/h", rows);
        h.m.palette_run(Source::Branches, "refs/remotes/origin/x");
        assert!(h.m.effects.contains(&Effect::SwitchBranch {
            repo: "/h".into(),
            refname: "refs/remotes/origin/x".into(),
        }));
        h.m.close_palette(true);
        h.m.open_branches("/h", vec![]);
        assert_eq!(h.m.palette.source, None, "no palette over nothing");
    }

    // The terminal menu's git row (#754): a branch row switches in the
    // card's folder, any other command is not a branch pick, and Git Init
    // asks the ui to init there.
    #[test]
    fn the_menus_branch_row_switches_and_git_init_inits() {
        let mut h = Harness::new();
        let id = h.m.add_card("/h/sub", NewCard::default());
        h.m.set_focus(Some(&id));
        assert!(!h.m.menu_branch_pick("card.close"));
        assert!(h.m.effects.is_empty());
        assert!(h.m.menu_branch_pick("git.switchBranch.to:refs/heads/dev"));
        assert!(h.m.effects.contains(&Effect::SwitchBranch {
            repo: "/h/sub".into(),
            refname: "refs/heads/dev".into(),
        }));
        let effects = h.run("git.init");
        assert!(effects.contains(&Effect::GitInit("/h/sub".into())));
    }

    // "Git: open the repository on GitHub": the origin remote of the card's
    // folder (a subfolder of the checkout too), in the system browser; with
    // Shift+Enter in the palette, a browser card; no GitHub remote says so,
    // and the shift is gone after the run.
    #[test]
    fn git_open_remote_opens_the_repositorys_page() {
        let root = std::env::temp_dir().join(format!("ift-remote-{}", std::process::id()));
        let sub = root.join("src");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(
            root.join(".git/config"),
            "[remote \"origin\"]\n\turl = git@github.com:ekinertac/infiniterm.git\n",
        )
        .unwrap();
        let mut h = Harness::new();
        let id = h.m.add_card(&sub.to_string_lossy(), NewCard::default());
        h.m.set_focus(Some(&id));
        let page = "https://github.com/ekinertac/infiniterm";
        let effects = h.run("git.openRemote");
        assert!(
            effects.contains(&Effect::OpenUrl(page.into())),
            "the system browser"
        );
        assert!(!h.m.cards.iter().any(|c| c.kind == CardKind::Browser));
        h.m.run_shifted = true;
        h.run("git.openRemote");
        assert!(
            h.m.cards
                .iter()
                .any(|c| c.kind == CardKind::Browser && c.url.as_deref() == Some(page)),
            "Shift+Enter: a browser card beside it"
        );
        assert!(!h.m.run_shifted, "cleared after the run");
        let other = h.m.add_card("/", NewCard::default());
        h.m.set_focus(Some(&other));
        h.m.notice = None;
        h.run("git.openRemote");
        assert!(h
            .m
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("no GitHub remote")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    // Cmd+Shift+F (#602): the pattern is asked, the ui is told to search, the
    // hits are the palette's rows, and a pick opens the file as a tab with the
    // line set for the body.
    #[test]
    fn find_in_files_asks_then_lists_the_hits_and_a_pick_opens_the_line() {
        use crate::model::palette_state::GREP_SEP;
        use crate::model::GrepHit;
        use crate::saved_layout::CardKind;
        let mut h = Harness::new();
        let id = h.m.add_card(
            "/h",
            NewCard {
                kind: CardKind::Editor,
                path: Some("/h/a.rs".into()),
                ..Default::default()
            },
        );
        h.m.set_focus(Some(&id));
        h.run("editor.findInFiles");
        assert!(h.m.prompt.is_open());
        answer_prompt(&mut h, "needle");
        let job = h.m.files_job.clone().expect("the job is kept for the ui");
        assert_eq!((job.find.as_str(), job.regex), ("needle", false));
        assert!(h.m.effects.iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::FindInFiles,
                ..
            }
        )));
        h.m.open_grep(
            &id,
            "/h/",
            vec![
                GrepHit {
                    path: "src/b.rs".into(),
                    line: 12,
                    text: "let needle = 1;".into(),
                },
                GrepHit {
                    path: "a.rs".into(),
                    line: 3,
                    text: "needle()".into(),
                },
            ],
        );
        assert_eq!(h.m.palette.source, Some(Source::Grep));
        let items = h.m.palette_items(Source::Grep, &[]);
        assert_eq!(items[0].label, "src/b.rs:12  let needle = 1;");
        assert_eq!(items[0].id, format!("src/b.rs{GREP_SEP}12"));
        h.m.palette_run(Source::Grep, &items[0].id);
        let card = h.m.card(&id).unwrap();
        assert_eq!(card.path.as_deref(), Some("/h/src/b.rs"));
        assert_eq!(card.line, Some(12), "the body is told when it exists");
        // An empty pattern does nothing.
        h.m.effects.clear();
        h.run("editor.findInFiles");
        answer_prompt(&mut h, "");
        assert!(h.m.effects.is_empty());
    }

    // Replace in files asks for the find, then the replacement (which may be
    // empty), then the ui counts and asks a third time; only that yes writes.
    #[test]
    fn replace_in_files_asks_twice_and_the_write_waits_for_the_count_to_be_confirmed() {
        use crate::saved_layout::CardKind;
        let mut h = Harness::new();
        let id = h.m.add_card(
            "/h",
            NewCard {
                kind: CardKind::Editor,
                path: Some("/h/a.rs".into()),
                ..Default::default()
            },
        );
        h.m.set_focus(Some(&id));
        h.run("editor.replaceInFiles.regex");
        answer_prompt(&mut h, r"(\w+)!");
        assert!(
            h.m.prompt.is_open(),
            "the replacement is the second question"
        );
        assert!(h.m.files_job.is_none());
        answer_prompt(&mut h, "$1?");
        let job = h.m.files_job.clone().unwrap();
        assert_eq!(
            (job.find.as_str(), job.replace.as_str(), job.regex),
            (r"(\w+)!", "$1?", true)
        );
        assert!(h.m.effects.iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::ReplaceInFilesCount,
                ..
            }
        )));
        // Nothing is written by the answers above.
        assert!(!h.m.effects.iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::ReplaceInFilesApply,
                ..
            }
        )));
        // The ui asked its question; the yes is what applies.
        h.m.prompt
            .confirm("Replace 3 matches?", "Replace", Pending::ReplaceInFilesYes);
        let (pending, answer) = h.m.prompt.settle(Some("")).unwrap();
        h.m.answer(pending, answer, |_| true);
        assert!(h.m.effects.iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::ReplaceInFilesApply,
                ..
            }
        )));
        // A deletion is a replacement too.
        h.m.effects.clear();
        h.run("editor.replaceInFiles");
        answer_prompt(&mut h, "x");
        answer_prompt(&mut h, "");
        assert_eq!(h.m.files_job.as_ref().unwrap().replace, "");
    }

    // Cmd+Ctrl+S: the file's names, a paste into the focused card, and the
    // last row opens the file itself.
    #[test]
    fn the_snippet_picker_pastes_into_the_focused_card_and_opens_its_file() {
        use crate::snippets::{Snippet, EDIT_ROW};
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        let effects = h.run("snippet.paste");
        assert!(effects.iter().any(|e| matches!(e, Effect::RefreshSnippets)));
        assert_eq!(h.m.palette.source, Some(Source::Snippets));
        assert!(!Source::Snippets.keeps_its_order(), "the daily one rises");
        // The ui would have read the file; stand in for it.
        h.m.snippets = vec![Snippet {
            name: "review".into(),
            text: "line one\nline two".into(),
        }];
        let items = h.m.palette_items(Source::Snippets, &[]);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "review");
        assert_eq!(items[0].hint.as_deref(), Some("line one"));
        assert_eq!(items[1].id, EDIT_ROW);
        h.m.palette_run(Source::Snippets, "review");
        let pasted = h.m.effects.iter().find_map(|e| match e {
            Effect::PasteText { card_id, text } => Some((card_id.clone(), text.clone())),
            _ => None,
        });
        assert_eq!(pasted, Some((id.clone(), "line one\nline two".into())));
        // An unknown name pastes nothing.
        h.m.effects.clear();
        h.m.palette_run(Source::Snippets, "nope");
        assert!(!h
            .m
            .effects
            .iter()
            .any(|e| matches!(e, Effect::PasteText { .. })));
        // The edit row opens the snippets FOLDER in an editor card (its
        // tree lists the files), once.
        h.m.palette_run(Source::Snippets, EDIT_ROW);
        let editors: Vec<_> =
            h.m.cards
                .iter()
                .filter(|c| c.kind == CardKind::Editor)
                .collect();
        assert_eq!(editors.len(), 1);
        // As a path: the separator is not the same on every platform.
        assert!(std::path::Path::new(editors[0].root.as_deref().unwrap()).ends_with("snippets"));
        let editor = editors[0].id.clone();
        h.m.set_focus(Some(&id));
        h.m.palette_run(Source::Snippets, EDIT_ROW);
        assert_eq!(
            h.m.cards
                .iter()
                .filter(|c| c.kind == CardKind::Editor)
                .count(),
            1,
            "the card already showing it is focused instead"
        );
        assert_eq!(h.focused().id, editor);
    }

    // Cmd+Alt+R: one Enter to a quarter, and the rows stay in their order.
    // Growing needs the room; shrinking always fits.
    #[test]
    fn the_size_picker_resizes_from_the_corner_and_keeps_its_order() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        let full = h.focused().rect;
        h.run("card.size");
        assert_eq!(h.m.palette.source, Some(Source::Sizes));
        assert!(Source::Sizes.keeps_its_order());
        let items = h.m.palette_items(Source::Sizes, &[]);
        assert_eq!(items[0].id, "full");
        assert_eq!(items[3].id, "quarter");
        h.m.palette_run(Source::Sizes, "quarter");
        let q = h.m.card(&id).unwrap().rect;
        assert_eq!((q.x, q.y), (full.x, full.y));
        assert!(q.w < full.w / 2. + 1. && q.h < full.h / 2. + 1., "{q:?}");
        // Back to full: the space is still free, so it grows.
        h.m.palette_run(Source::Sizes, "full");
        assert_eq!(h.m.card(&id).unwrap().rect, full);
        // Double wide, with a card in the way: stays, and says so.
        h.run("card.new.terminal");
        h.m.set_focus(Some(&id));
        h.m.palette_run(Source::Sizes, "double-wide");
        assert_eq!(h.m.card(&id).unwrap().rect, full);
        assert!(h.m.notice.as_deref().is_some_and(|n| n.contains("no room")));
    }

    // A dragged card stays put until the drop: the ghost goes where the
    // pointer says, and the card follows only onto free space.
    #[test]
    fn a_drop_moves_the_card_only_onto_free_space() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        let a_rect = h.focused().rect;
        h.run("card.new.terminal");
        let b_rect = h.focused().rect;
        // Half over b and half over space: refused, a is where it was, and
        // it says so. (Squarely on b it would swap; see the test below.)
        let straddle = Rect {
            x: b_rect.x - b_rect.w / 2. - 25., // centred on the gutter: on neither card
            ..b_rect
        };
        assert!(!h.m.drop_card(&a, straddle));
        assert_eq!(h.m.card(&a).unwrap().rect, a_rect);
        assert!(h.m.notice.as_deref().is_some_and(|n| n.contains("overlap")));
        // Onto free canvas, off-grid by a little: snapped there, animated.
        let target = Rect {
            x: a_rect.x + 7.,
            y: a_rect.y + a_rect.h + 3000.,
            ..a_rect
        };
        assert!(h.m.drop_card(&a, target));
        let landed = h.m.card(&a).unwrap().rect;
        assert_eq!(landed, crate::grid::snap_rect(target));
        assert!(h
            .m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::MarkSwap(_))));
        // Back where it is: nothing to do.
        assert!(h.m.drop_card(&a, landed));
        assert!(h.m.rect_free_for(&a, landed));
    }

    // Dropped with its centre on another card, the two swap places, the
    // way Cmd+Alt+Shift+Arrow does; straddling two, nothing moves.
    #[test]
    fn a_drop_on_a_card_swaps_the_two() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        let a_rect = h.focused().rect;
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        let b_rect = h.focused().rect;
        let onto_b = Rect {
            x: b_rect.x + 40.,
            y: b_rect.y + 25.,
            ..a_rect
        };
        assert!(h.m.drop_card(&a, onto_b));
        assert_eq!(h.m.card(&a).unwrap().rect, b_rect);
        assert_eq!(h.m.card(&b).unwrap().rect, a_rect);
        // Cmd+Z puts both back; Cmd+Shift+Z swaps them again.
        h.run("layout.undo");
        assert_eq!(h.m.card(&a).unwrap().rect, a_rect);
        assert_eq!(h.m.card(&b).unwrap().rect, b_rect);
        h.run("layout.redo");
        assert_eq!(h.m.card(&a).unwrap().rect, b_rect);
        // Nothing left to redo, and it says so rather than doing nothing.
        h.run("layout.redo");
        assert!(h
            .m
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("nothing to redo")));
    }

    // The undo trail covers swaps, nudges and the size picker, in order,
    // and a new change after an undo forgets the redo.
    #[test]
    fn layout_undo_walks_back_through_moves_and_resizes() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        let r0 = h.focused().rect;
        h.run("card.move.right");
        let r1 = h.focused().rect;
        h.m.palette_run(Source::Sizes, "quarter");
        let r2 = h.focused().rect;
        assert!(r0 != r1 && r1 != r2);
        h.run("layout.undo");
        assert_eq!(h.m.card(&id).unwrap().rect, r1);
        h.run("layout.undo");
        assert_eq!(h.m.card(&id).unwrap().rect, r0);
        h.run("layout.undo");
        assert!(h
            .m
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("nothing to undo")));
        h.run("layout.redo");
        assert_eq!(h.m.card(&id).unwrap().rect, r1);
        h.run("card.move.down");
        assert!(h.m.layout_redo.is_empty(), "a new change forgets the redo");
        // One card alone: the ghost snaps to the placement lattice.
        let free = Rect {
            x: r0.x + 30.,
            y: r0.y + r0.h + 40.,
            ..r0
        };
        let snapped = h.m.snap_ghost(&id, free);
        assert_eq!(
            (snapped.x, snapped.y),
            (r0.x, r0.y + r0.h + 25.),
            "{snapped:?}"
        );
    }

    // One trail: a move and a close undo in the order they happened.
    // Undoing a close brings the card back to its slot. Undo NEVER closes
    // a card: not a new one you may be working in, not by redoing a close.
    // A card reopened by hand is not reopened again by Cmd+Z.
    #[test]
    fn undo_walks_back_moves_and_closes_and_never_closes_a_card() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        let a_rect = h.focused().rect;
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        h.run("card.move.right");
        h.m.set_focus(Some(&a));
        h.run("card.close");
        assert!(h.m.card(&a).is_none());
        h.run("layout.undo");
        assert!(h.m.card(&a).is_some(), "the close undone: a is back");
        assert_eq!(h.m.card(&a).unwrap().rect, a_rect, "in its slot");
        assert!(h.m.closed.is_empty(), "and not twice through Cmd+Ctrl+T");
        h.run("layout.undo");
        assert_eq!(
            h.m.card(&b).unwrap().rect.x,
            a_rect.x + a_rect.w + 25.,
            "the move undone"
        );
        h.run("layout.undo");
        assert!(
            h.m.card(&b).is_some(),
            "the new card stays: undo closes nothing"
        );
        h.run("layout.redo");
        h.run("layout.redo");
        assert!(h.m.card(&a).is_some(), "and redo does not close it again");
        // A close reopened by hand leaves the trail: Cmd+Z does not bring
        // a second copy, and does not close the reopened card.
        h.m.set_focus(Some(&b));
        h.run("card.close");
        h.run("card.reopen");
        h.run("layout.undo");
        assert_eq!(h.m.cards.iter().filter(|c| c.id == b).count(), 1);
    }

    // A locked card is not closed by Cmd+W, by its shell exiting, or by
    // its workspace closing; the label says so; it survives the save file.
    #[test]
    fn a_protected_card_survives_every_close() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.run("card.protect");
        assert!(h.m.card(&id).unwrap().protected);
        assert!(h
            .m
            .numbered_label(h.m.card(&id).unwrap())
            .starts_with('\u{1f512}'));
        h.run("card.close");
        assert!(h.m.card(&id).is_some(), "refused");
        assert!(h.m.notice.as_deref().is_some_and(|n| n.contains("locked")));
        h.m.card_mut(&id).unwrap().pane_id = Some(9);
        h.m.apply_pane_event(9, &PaneEvent::Exited { code: 0 });
        assert!(h.m.card(&id).is_some(), "the shell exited, the card stays");
        assert_eq!(
            h.m.card(&id).unwrap().pane_id,
            None,
            "and gets a fresh shell"
        );
        let ws = h.m.active_workspace.clone().unwrap();
        h.m.close_workspace_confirmed(&ws);
        assert!(h.m.card(&id).is_some());
        assert!(
            h.m.workspaces.iter().any(|w| w.id == ws),
            "the workspace stays too"
        );
        let text = h.m.save_text().unwrap();
        assert!(text.contains("\"protected\": true"));
        h.run("card.protect");
        assert!(!h.m.card(&id).unwrap().protected);
        assert!(
            !h.m.save_text().unwrap().contains("protected"),
            "written only when on"
        );
    }

    // Closing an editor card of several tabs asks first, locked or not,
    // unsaved or not: closing one tab was meant.
    #[test]
    fn closing_an_editor_with_tabs_asks_first() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.m.card_mut(&id).unwrap().kind = CardKind::Editor;
        h.m.card_mut(&id).unwrap().path = Some("/h/a.rs".into());
        h.m.browser_tab_open(&id, Some("/h/b.rs"));
        h.run("card.close");
        assert!(h.m.card(&id).is_some(), "asked, not closed");
        assert!(h.m.prompt.is_open() && h.m.prompt.confirm);
        let (pending, text) = h.m.prompt.settle(Some("")).unwrap();
        h.m.answer(pending, text, |_| true);
        assert!(h.m.card(&id).is_none(), "confirmed: closed");
    }

    // #643: Cmd+W on several selected cards asks first. Ekin hit Cmd+A with the
    // keyboard not in an editor (it selects every card), then Cmd+W, and a
    // workspace of Claude sessions was gone.
    #[test]
    fn closing_several_selected_cards_asks_first_and_one_card_does_not() {
        let mut h = Harness::new();
        for _ in 0..2 {
            h.run("card.new.terminal");
        }
        let ids: Vec<String> = h.m.cards.iter().map(|c| c.id.clone()).collect();
        h.m.set_focus(Some(&ids[0]));
        h.m.selection.extra = ids[1..].to_vec();

        h.run("card.close");
        assert_eq!(h.m.cards.len(), 3, "asked, nothing closed");
        assert!(h.m.prompt.is_open() && h.m.prompt.confirm);
        // No: nothing closes.
        let (pending, text) = h.m.prompt.settle(None).unwrap();
        h.m.answer(pending, text, |_| true);
        assert_eq!(h.m.cards.len(), 3, "declined");

        // Yes: all three close.
        h.run("card.close");
        let (pending, text) = h.m.prompt.settle(Some("")).unwrap();
        h.m.answer(pending, text, |_| true);
        assert_eq!(h.m.cards.len(), 0, "confirmed: every selected card closed");

        // One card: no question, as before.
        h.run("card.new.terminal");
        assert_eq!(h.m.cards.len(), 1);
        h.run("card.close");
        assert!(!h.m.prompt.is_open());
        assert_eq!(h.m.cards.len(), 0);
    }

    // #160, #511: the local colour is the look key `ui.windowColor` of the ui
    // theme, applied when the theme is, and a remote window ignores it.
    #[test]
    fn the_window_colour_setting_tints_the_local_window_and_not_a_remote_one() {
        let mut h = Harness::new();
        h.m.effects.clear();
        h.m.apply_ui_theme_text("default", Some(r#"{"ui.windowColor": "teal"}"#));
        assert_eq!(h.m.window_color(), crate::remote_identity::named("teal"));
        assert!(
            h.m.effects
                .iter()
                .any(|e| matches!(e, Effect::WindowColor { color: Some(_), .. })),
            "the Dock follows the file"
        );
        h.m.effects.clear();
        h.m.apply_ui_theme_text("default", Some(r#"{"ui.windowColor": "teal"}"#));
        assert!(
            !h.m.effects
                .iter()
                .any(|e| matches!(e, Effect::WindowColor { .. })),
            "nothing changed, nothing to redraw"
        );
        h.m.apply_ui_theme_text("default", Some("{}"));
        assert_eq!(h.m.window_color(), None, "removed from the file: no colour");
        h.m.remote = crate::remote_identity::RemoteIdentity::from_vars(
            Some("ops@box"),
            None,
            Some("ff8800"),
        );
        h.m.apply_ui_theme_text("default", Some(r#"{"ui.windowColor": "teal"}"#));
        assert_eq!(
            h.m.window_color(),
            Some((0xff, 0x88, 0x00)),
            "a remote window wears its host's"
        );
    }

    // `ui.icon` is a look key: the theme in force moves the Dock picture, once
    // per change, and a theme that leaves it out puts the default back.
    #[test]
    fn a_ui_theme_change_emits_the_dock_icon_effect() {
        use crate::app_icon::AppIcon;
        let icon_effects = |h: &Harness| {
            h.m.effects
                .iter()
                .filter_map(|e| match e {
                    Effect::AppIcon(i) => Some(*i),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let mut h = Harness::new();
        h.m.effects.clear();
        h.m.apply_ui_theme_text("default", Some("{}"));
        assert!(
            icon_effects(&h).is_empty(),
            "the default is already showing"
        );
        h.m.apply_ui_theme_text("default", Some(r#"{"ui.icon": "filled"}"#));
        assert_eq!(icon_effects(&h), [AppIcon::Filled]);
        h.m.effects.clear();
        h.m.apply_ui_theme_text(
            "default",
            Some(r#"{"ui.icon": "filled", "ui.cardRadius": 4}"#),
        );
        assert!(
            icon_effects(&h).is_empty(),
            "same picture, nothing to redraw"
        );
        // A bad file is not applied and the picture stays.
        h.m.apply_ui_theme_text("default", Some(r#"{"ui.icon": "outline"}"#));
        assert!(icon_effects(&h).is_empty());
        assert_eq!(h.m.config.ui.icon, AppIcon::Filled);
        h.m.apply_ui_theme_text("other", Some("{}"));
        assert_eq!(
            icon_effects(&h),
            [AppIcon::Default],
            "a theme without the key"
        );
    }

    // A remote instance starts its cards in the server's home, not in the
    // Mac folder its seeded settings name, and keeps doing so when the
    // settings are applied again.
    #[test]
    fn a_remote_instance_starts_cards_in_the_servers_home() {
        let mut h = Harness::new();
        h.m.remote = crate::remote_identity::RemoteIdentity::from_vars(Some("ops@box"), None, None);
        h.m.apply_settings_text(r#"{"startingDir": "/Users/me/Code"}"#);
        assert_eq!(h.m.start_dir, "~");
        h.m.remote = None;
        h.m.apply_settings_text(r#"{"startingDir": "/Users/me/Code"}"#);
        assert_eq!(
            h.m.start_dir, "/Users/me/Code",
            "a local instance is unchanged"
        );
    }

    // #118: a remote instance has no browser cards, however one is asked for.
    #[test]
    fn a_remote_instance_refuses_browser_cards() {
        let mut h = Harness::new();
        let before = h.m.cards.len();
        h.m.remote = crate::remote_identity::RemoteIdentity::from_vars(Some("ops@box"), None, None);
        h.m.new_beside_active(CardKind::Browser, None, Some("https://a".into()));
        assert_eq!(h.m.cards.len(), before, "no card");
        assert!(h
            .m
            .notice
            .as_deref()
            .unwrap_or("")
            .contains("remote instance"));
        h.m.notice = None;
        h.run("card.new.browser");
        assert!(
            !h.m.omni.open,
            "the address bar does not open for a new card"
        );
        assert!(h.m.notice.is_some());
        let plan = crate::ift::OpenPlan::Browser {
            cwd: "/tmp".into(),
            url: "https://a".into(),
        };
        assert_eq!(h.m.open_in_card(plan, None), None);
        assert_eq!(h.m.cards.len(), before);
        // A terminal is still fine, and so is a browser once it is not remote.
        h.run("card.new.terminal");
        assert_eq!(h.m.cards.len(), before + 1);
        h.m.remote = None;
        h.m.new_beside_active(CardKind::Browser, None, Some("https://a".into()));
        assert_eq!(h.m.cards.len(), before + 2);
    }

    // #373: the editor's twin of `card.open.diff`: a card beside the focused
    // one, an editor with its tree rooted at the focused card's directory.
    #[test]
    fn open_editor_here_makes_an_editor_on_the_cards_folder() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.m.card_mut(&id).unwrap().cwd = "/tmp".into();
        let before = h.m.cards.len();
        h.run("card.open.editor");
        assert_eq!(h.m.cards.len(), before + 1);
        let c = h.focused();
        assert_eq!(c.kind, CardKind::Editor);
        assert_eq!(c.cwd, "/tmp");
        assert_eq!(c.root.as_deref(), Some("/tmp"));
    }

    // #90: `app.about` opens the About window. It has no buttons, so
    // closing it asks for nothing, not even an update check.
    #[test]
    fn about_opens_and_closing_it_checks_nothing() {
        let mut h = Harness::new();
        h.run("app.about");
        assert!(h.m.prompt.is_open() && h.m.prompt.about);
        let (pending, text) = h.m.prompt.press_choice().unwrap();
        h.m.answer(pending, text, |_| true);
        assert!(!h.m.prompt.is_open());
        assert!(!h
            .m
            .effects
            .iter()
            .any(|e| matches!(e, Effect::CheckForUpdate)));
    }

    // Grouping moves the selection to a free block right of the grid, as one block.
    #[test]
    fn grouping_names_the_group_and_moves_the_cards_together() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        h.m.focus_extended(&b, vec![a.clone()]);
        let (ra, rb) = (h.m.card(&a).unwrap().rect, h.m.card(&b).unwrap().rect);
        h.run("group.new");
        assert!(h.m.prompt.is_open());
        assert_eq!(h.m.prompt.label, "group name");
        let (pending, text) = h.m.prompt.settle(Some("api")).unwrap();
        h.m.answer(pending, text, |_| true);
        assert_eq!(h.m.groups.len(), 1);
        assert_eq!(h.m.groups[0].name, "api");
        let (na, nb) = (h.m.card(&a).unwrap().rect, h.m.card(&b).unwrap().rect);
        assert!(na.x > ra.x, "moved right of the grid");
        // The same delta for both: the selection kept its shape.
        assert_eq!(nb.x - na.x, rb.x - ra.x);
        assert_eq!(nb.y - na.y, rb.y - ra.y);
        // Dissolving releases the cards where they stand.
        h.run("group.dissolve");
        assert!(h.m.groups.is_empty());
        assert_eq!(h.m.card(&a).unwrap().rect, na);
    }

    // The block starts right of the cards that are ACTUALLY there. It used
    // to start right of a hypothetical twelve-card grid, which was true
    // while placement used a fixed column count; cards now take the nearest
    // free slot and spread as far as they like, and the group would land in
    // a gap inside the loose cluster rather than clear of it.
    #[test]
    fn a_new_group_lands_clear_of_every_loose_card() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        // A loose card far out to the right, further than any grid would go.
        h.run("card.new.terminal");
        let far = h.focused().id.clone();
        let mut rect = h.m.card(&far).unwrap().rect;
        rect.x = 40_000.;
        h.m.card_mut(&far).unwrap().rect = rect;

        h.m.set_focus(Some(&a));
        h.run("group.new");
        let (pending, text) = h.m.prompt.settle(Some("api")).unwrap();
        h.m.answer(pending, text, |_| true);

        let grouped = h.m.card(&a).unwrap().rect;
        assert!(
            grouped.x > rect.x + rect.w,
            "the group at {} is not clear of the loose card ending at {}",
            grouped.x,
            rect.x + rect.w
        );
    }

    #[test]
    fn a_blank_group_name_is_a_cancel() {
        let mut h = Harness::new();
        h.run("group.new");
        let (pending, text) = h.m.prompt.settle(Some("   ")).unwrap();
        h.m.answer(pending, text, |_| true);
        assert!(h.m.groups.is_empty());
    }

    // Switching workspaces saves the viewport you leave and restores the one you enter.
    #[test]
    fn workspaces_each_keep_their_viewport_and_focus() {
        let mut h = Harness::new();
        let first_ws = h.m.active_workspace.clone().unwrap();
        let first_card = h.focused().id.clone();
        // The first tick opens the workspace on screen at "fit all" (#659);
        // the view set after it is the user's own.
        h.m.tick(0.);
        h.m.viewport.x = 500.;
        h.run("workspace.new");
        let second_ws = h.m.active_workspace.clone().unwrap();
        assert_ne!(first_ws, second_ws);
        assert_eq!(h.m.viewport.x, 0.);
        assert_eq!(h.m.cards.len(), 2, "a new workspace opens with a terminal");
        assert_ne!(h.focused().id, first_card);
        h.run("workspace.prev");
        assert_eq!(h.m.active_workspace.as_deref(), Some(first_ws.as_str()));
        assert_eq!(h.m.viewport.x, 500.);
        assert_eq!(h.focused().id, first_card);
        // ctrl+2 goes straight to the second.
        h.run("workspace.show.2");
        assert_eq!(h.m.active_workspace.as_deref(), Some(second_ws.as_str()));
        // A tenth that does not exist does nothing.
        h.run("workspace.show.9");
        assert_eq!(h.m.active_workspace.as_deref(), Some(second_ws.as_str()));
    }

    // #659: when the app opens, every workspace shows all its cards (the Cmd+2
    // state), not the view it was saved with, and a workspace you have zoomed
    // in on stays as you left it.
    #[test]
    fn every_workspace_opens_fitted_once_and_then_keeps_the_view_you_give_it() {
        use crate::grid::Rect;
        let mut h = Harness::new();
        let first_ws = h.m.active_workspace.clone().unwrap();
        // Two workspaces with cards far apart, both saved at the origin view.
        let a = h.focused().id.clone();
        h.m.card_mut(&a).unwrap().rect = Rect {
            x: 0.,
            y: 0.,
            w: 1250.,
            h: 2000.,
        };
        let second_ws = h.m.add_workspace(Some("two"));
        let far = h.m.add_card(
            "/",
            NewCard {
                workspace_id: Some(second_ws.clone()),
                rect: Some(Rect {
                    x: 9000.,
                    y: 7000.,
                    w: 1250.,
                    h: 2000.,
                }),
                ..Default::default()
            },
        );
        let _near = h.m.add_card(
            "/",
            NewCard {
                workspace_id: Some(second_ws.clone()),
                rect: Some(Rect {
                    x: 7000.,
                    y: 7000.,
                    w: 1250.,
                    h: 2000.,
                }),
                ..Default::default()
            },
        );
        for w in &mut h.m.workspaces {
            w.viewport = crate::viewport::Viewport {
                x: 0.,
                y: 0.,
                scale: 1.,
            };
        }
        h.m.viewport = crate::viewport::Viewport {
            x: 0.,
            y: 0.,
            scale: 1.,
        };
        h.m.mark_open_fit();

        // The window has a size: the workspace on screen opens fitted at the
        // next tick, with its first card focused when none of it is.
        h.m.tick(0.);
        let rects: Vec<Rect> = h.m.here().iter().map(|c| c.rect).collect();
        let bounds = crate::viewport::bounding_rect(&rects).unwrap();
        assert_eq!(h.m.viewport, h.m.fit_viewport(bounds));
        assert!(!h.m.fit_pending.contains(&first_ws));

        // The other workspace opens fitted the first time it is shown.
        h.m.show_workspace(&second_ws);
        let rects: Vec<Rect> = h.m.here().iter().map(|c| c.rect).collect();
        let bounds = crate::viewport::bounding_rect(&rects).unwrap();
        assert_eq!(h.m.viewport, h.m.fit_viewport(bounds));
        assert_ne!(h.m.viewport.x, 0.);
        // Its first card in reading order has the focus: the left one, on the
        // same row as `far` (both at the same top).
        assert_ne!(h.focused().id, far, "the card on the left reads first");

        // The user zooms in; leaving and coming back keeps that view.
        h.m.viewport = crate::viewport::Viewport {
            x: -123.,
            y: -45.,
            scale: 0.5,
        };
        h.m.show_workspace(&first_ws);
        h.m.show_workspace(&second_ws);
        assert_eq!(
            h.m.viewport,
            crate::viewport::Viewport {
                x: -123.,
                y: -45.,
                scale: 0.5
            }
        );
    }

    #[test]
    fn a_window_with_no_size_yet_keeps_a_workspace_waiting_to_open_fitted() {
        let mut h = Harness::new();
        let ws = h.m.active_workspace.clone().unwrap();
        h.m.view_size = crate::grid::Size { w: 0., h: 0. };
        h.m.mark_open_fit();
        h.m.tick(0.);
        assert!(h.m.fit_pending.contains(&ws), "nothing to fit into yet");
        h.m.view_size = crate::grid::Size { w: 1600., h: 1000. };
        h.m.tick(1.);
        assert!(!h.m.fit_pending.contains(&ws));
    }

    #[test]
    fn the_last_workspace_stays_and_closing_one_asks_and_kills_its_shells() {
        let mut h = Harness::new();
        h.run("workspace.close");
        assert_eq!(h.m.notice.as_deref(), Some("the last workspace stays"));
        assert_eq!(h.m.workspaces.len(), 1);
        h.run("workspace.new");
        let doomed = h.focused().id.clone();
        h.m.card_mut(&doomed).unwrap().pane_id = Some(42);
        h.run("workspace.close");
        assert!(h.m.prompt.confirm);
        let (pending, text) = h.m.prompt.settle(Some("")).unwrap();
        h.m.answer(pending, text, |_| true);
        let effects = h.m.take_effects();
        assert!(effects.contains(&Effect::KillPane(42)));
        assert_eq!(h.m.workspaces.len(), 1);
        assert!(h.m.card(&doomed).is_none());
        assert!(
            h.focused().pane_id.is_none(),
            "back on the first workspace's card"
        );
    }

    // A single tab is exactly today's close: no dialog, because there is
    // nothing extra to lose. Several tabs on one card is several pages at
    // once, the same reasoning `workspace.close` already applies to several
    // shells; a cancel leaves every tab open, a confirm takes them all.
    #[test]
    fn closing_a_browser_card_with_several_tabs_asks_first() {
        let mut h = Harness::new();
        h.m.new_beside_active(CardKind::Browser, None, Some("https://a".into()));
        let single = h.focused().id.clone();
        h.run("card.close");
        assert!(h.m.card(&single).is_none(), "one tab closes right away");

        h.m.new_beside_active(CardKind::Browser, None, Some("https://a".into()));
        let id = h.focused().id.clone();
        h.m.card_mut(&id).unwrap().tabs = vec!["https://a".into(), "https://b".into()];
        h.run("card.close");
        assert!(h.m.card(&id).is_some(), "waiting on the confirm");
        assert!(h.m.prompt.confirm);

        let (pending, text) = h.m.prompt.settle(None).unwrap();
        h.m.answer(pending, text, |_| true);
        assert!(h.m.card(&id).is_some(), "a cancel keeps both tabs");

        h.run("card.close");
        let (pending, text) = h.m.prompt.settle(Some("")).unwrap();
        h.m.answer(pending, text, |_| true);
        assert!(h.m.card(&id).is_none());
    }

    // An arrow into an empty slot shows a PHANTOM; Enter asks what goes in it.
    #[test]
    fn an_arrow_into_empty_space_shows_a_phantom_and_enter_fills_it() {
        let mut h = Harness::new();
        let first = h.focused().rect;
        h.run("focus.move.right");
        assert_eq!(h.m.selection.focused_id, None);
        let phantom = h.m.selection.phantom.clone().expect("a phantom");
        assert!(phantom.rect.x > first.x);
        assert!(h.m.handle_bare_key(focus_cmd::BareKey::Enter));
        assert_eq!(h.m.palette.source, Some(Source::SlotKind));
        h.m.close_palette(true);
        h.m.palette_run(Source::SlotKind, "terminal");
        assert_eq!(h.m.cards.len(), 2);
        assert_eq!(h.focused().rect, phantom.rect);
        assert!(h.m.selection.phantom.is_none());
    }

    // #253: with the address bar open from the phantom's kind picker the phantom
    // is still waiting, and the bare Enter that submits the address reached the
    // phantom first and opened the picker again. No overlay lets a bare key
    // through to the canvas behind it.
    #[test]
    fn a_bare_key_does_not_reach_the_phantom_while_an_overlay_is_open() {
        let mut h = Harness::new();
        h.run("focus.move.right");
        assert!(h.m.selection.phantom.is_some());
        h.m.handle_bare_key(focus_cmd::BareKey::Enter);
        h.m.close_palette(true);
        h.m.palette_run(Source::SlotKind, "browser");
        assert!(h.m.omni.open && h.m.selection.phantom.is_some());
        assert!(!h.m.handle_bare_key(focus_cmd::BareKey::Enter));
        assert!(!h.m.handle_bare_key(focus_cmd::BareKey::Char('a')));
        assert!(!h.m.palette_open(), "no second picker");
        h.m.shortcuts_open = true;
        h.m.close_omnibox();
        assert!(!h.m.handle_bare_key(focus_cmd::BareKey::Enter));
        assert!(!h.m.palette_open());
        h.m.shortcuts_open = false;
        // and with nothing open the phantom still takes Enter
        assert!(h.m.handle_bare_key(focus_cmd::BareKey::Enter));
        assert!(h.m.palette_open());
    }

    // "Browser" in the phantom's kind picker used to open the old text
    // prompt; it opens the omnibox now, and Enter has to land the result in
    // the SAME phantom rect the picker was opened from, not beside whatever
    // was active before the arrow key ever moved focus off it.
    #[test]
    fn choosing_browser_in_the_phantom_kind_picker_opens_the_omnibox_and_lands_in_the_phantom() {
        let mut h = Harness::new();
        h.run("focus.move.right");
        let phantom = h.m.selection.phantom.clone().expect("a phantom");
        h.m.handle_bare_key(focus_cmd::BareKey::Enter);
        h.m.close_palette(true);
        h.m.palette_run(Source::SlotKind, "browser");
        assert!(h.m.omni.open);
        assert!(h.m.omni.phantom);
        assert!(h.m.omni.target.is_none());
        h.m.omni_type("example.com");
        h.m.omni_enter();
        assert!(!h.m.omni.open);
        assert_eq!(h.m.cards.len(), 2);
        assert!(h.m.selection.phantom.is_none());
        let made = h.focused();
        assert_eq!(made.kind, CardKind::Browser);
        assert_eq!(made.url.as_deref(), Some("https://example.com"));
        assert_eq!(made.rect, phantom.rect);
    }

    #[test]
    fn escape_on_a_phantom_returns_to_the_nearest_card() {
        let mut h = Harness::new();
        let first = h.focused().id.clone();
        h.run("focus.move.right");
        assert!(h.m.handle_bare_key(focus_cmd::BareKey::Escape));
        assert_eq!(h.focused().id, first);
        assert!(h.m.selection.phantom.is_none());
        // Outside any mode, a bare key belongs to the shell.
        assert!(!h.m.handle_bare_key(focus_cmd::BareKey::Escape));
        assert!(!h.m.handle_bare_key(focus_cmd::BareKey::Char('a')));
    }

    // Hint mode: a letter on every card, the next bare key is a hint.
    #[test]
    fn hints_letter_the_cards_and_a_letter_focuses_one() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        h.run("focus.hint");
        assert_eq!(h.m.selection.hints.len(), 2);
        let key_a = h.m.selection.hints[&a];
        h.m.take_effects();
        assert!(h.m.handle_bare_key(focus_cmd::BareKey::Char(key_a)));
        assert_eq!(h.focused().id, a);
        assert!(h.m.selection.hints.is_empty());
        assert!(h.m.framing, "the jump fits the card, as Cmd+1 does");
        let _ = b;
    }

    // Shift+direction selects more; a plain move collapses; Escape collapses.
    #[test]
    fn extending_grows_the_selection_and_a_plain_move_empties_it() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        h.m.set_focus(Some(&a));
        h.run("focus.extend.right");
        assert_eq!(h.focused().id, b);
        assert_eq!(h.m.selection.extra, vec![a.clone()]);
        assert_eq!(h.m.selected_ids().len(), 2);
        h.run("focus.move.left");
        assert!(h.m.selection.extra.is_empty());
        h.run("focus.extend.right");
        assert!(h.m.handle_bare_key(focus_cmd::BareKey::Escape));
        assert!(h.m.selection.extra.is_empty());
    }

    // Several cards selected: Cmd+Alt+Shift+Arrow moves the selection as one
    // block, a block over, trading places with the cards there (#238).
    #[test]
    fn a_selection_moves_as_one_block_and_swaps_with_what_is_there() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        h.run("card.new.terminal");
        let c = h.focused().id.clone();
        let rects = |h: &Harness| -> Vec<crate::grid::Rect> {
            [&a, &b, &c]
                .iter()
                .map(|id| h.m.card(id).unwrap().rect)
                .collect()
        };
        let before = rects(&h);
        // a and b selected, b focused
        h.m.focus_extended(&b, vec![a.clone()]);
        assert_eq!(h.m.selected_ids().len(), 2);
        let effects = h.run("card.swap.right");
        let after = rects(&h);
        assert_ne!(after, before, "the selection moved");
        // the pair moved together: the gap between a and b is unchanged
        assert_eq!(after[1].x - after[0].x, before[1].x - before[0].x);
        assert_eq!(after[1].y - after[0].y, before[1].y - before[0].y);
        assert!(effects.iter().any(|e| matches!(e, Effect::MarkSwap(_))));
        // nothing overlaps, focus stayed, the selection is still two cards
        for (i, x) in after.iter().enumerate() {
            for y in &after[i + 1..] {
                assert!(!crate::layout::rects_overlap(*x, *y), "{x:?} over {y:?}");
            }
        }
        assert_eq!(h.focused().id, b);
        assert_eq!(h.m.selected_ids().len(), 2);
        // and it undoes in one step
        h.run("layout.undo");
        assert_eq!(rects(&h), before);
    }

    // The tab row's order (#242): a drag does it with the mouse, these keep it
    // from being mouse-only. The workspace that moved stays the active one.
    #[test]
    fn workspace_tabs_reorder_and_the_moved_one_stays_active() {
        let mut h = Harness::new();
        h.run("workspace.new");
        h.run("workspace.new");
        let ids: Vec<String> = h.m.workspaces.iter().map(|w| w.id.clone()).collect();
        let order =
            |h: &Harness| -> Vec<String> { h.m.workspaces.iter().map(|w| w.id.clone()).collect() };
        let last = ids[2].clone();
        assert_eq!(h.m.active_workspace.as_deref(), Some(last.as_str()));
        h.run("workspace.reorder.left");
        assert_eq!(
            order(&h),
            vec![ids[0].clone(), last.clone(), ids[1].clone()]
        );
        h.run("workspace.reorder.left");
        h.run("workspace.reorder.left");
        assert_eq!(
            order(&h),
            vec![last.clone(), ids[0].clone(), ids[1].clone()],
            "stops at the left end"
        );
        assert_eq!(h.m.active_workspace.as_deref(), Some(last.as_str()));
        h.run("workspace.reorder.right");
        assert_eq!(order(&h)[1], last);
        // what a drop does: the tab takes the index of the tab it lands on
        h.m.move_workspace(&last, 2);
        assert_eq!(
            order(&h),
            vec![ids[0].clone(), ids[1].clone(), last.clone()]
        );
        assert!(h.m.dirty_layout, "the order is saved");
    }

    // A settings.json that stops parsing keeps the settings in force and says
    // so; it used to reset every setting to its default (#246).
    #[test]
    fn a_broken_settings_file_keeps_the_last_good_settings() {
        let mut h = Harness::new();
        h.m.apply_settings_text(r#"{"terminal.fontSize": 21, "ui.fitPadding": 40}"#);
        assert_eq!(h.m.config.terminal.font_size, 21.);
        h.m.apply_settings_text(r#"{"terminal.fontSize": 21, "ui.fitPadding": 40,, "x": 1}"#);
        assert!(h.m.settings_error.is_some());
        assert_eq!(
            h.m.config.terminal.font_size, 21.,
            "the last good settings stay"
        );
        assert_eq!(h.m.config.ui.fit_padding, 40.);
        h.m.apply_settings_text(r#"{"terminal.fontSize": 18}"#);
        assert!(h.m.settings_error.is_none());
        assert_eq!(h.m.config.terminal.font_size, 18.);
    }

    // A ui theme follows the same rule (#425, #511): a bad edit warns and the
    // look in force stays; an emptied file is the built-in look.
    #[test]
    fn a_broken_ui_theme_keeps_the_last_good_look() {
        use crate::ui_theme::{BorderSpec, ColorSpec};
        let mut h = Harness::new();
        h.m.apply_ui_theme_text(
            "default",
            Some(r#"{"titlebar.background": "canvas", "titlebar.border": "none", "ui.cardRadius": 12}"#),
        );
        assert_eq!(h.m.ui_theme.titlebar.background, Some(ColorSpec::Canvas));
        assert_eq!(h.m.ui_theme.titlebar.border, Some(BorderSpec::None));
        assert_eq!(h.m.config.ui.card_radius, 12.);
        h.m.effects.clear();
        h.m.apply_ui_theme_text("default", Some(r#"{"titlebar.background": "canvas",, }"#));
        assert_eq!(
            h.m.ui_theme.titlebar.background,
            Some(ColorSpec::Canvas),
            "the last good look stays"
        );
        assert_eq!(h.m.config.ui.card_radius, 12.);
        assert!(h
            .m
            .effects
            .iter()
            .any(|e| matches!(e, Effect::Warn(w) if w.contains("default.json not applied"))));
        h.m.apply_ui_theme_text("default", Some(""));
        assert_eq!(h.m.ui_theme, Default::default());
        assert_eq!(h.m.config.ui.card_radius, 0., "back to the built-in look");
    }

    // #511: the look comes from the theme and survives a settings.json apply,
    // which builds a fresh `config.ui` each time.
    #[test]
    fn the_look_survives_a_settings_apply_and_settings_cannot_set_it() {
        let mut h = Harness::new();
        h.m.apply_ui_theme_text(
            "default",
            Some(r#"{"ui.cardRadius": 12, "ui.showGrid": false}"#),
        );
        h.m.apply_settings_text(r#"{"terminal.fontSize": 17, "ui.fitPadding": 9}"#);
        assert_eq!(h.m.config.ui.card_radius, 12.);
        assert!(!h.m.config.ui.show_grid);
        assert_eq!(h.m.config.ui.fit_padding, 9.);
        // A look key typed into settings.json is ignored, with a notice, and is
        // not an error: the rest of the file applies.
        h.m.effects.clear();
        h.m.apply_settings_text(
            r#"{"terminal.fontSize": 18, "ui.cardRadius": 30, "ui": {"showGrid": true}}"#,
        );
        assert!(h.m.settings_error.is_none());
        assert_eq!(h.m.config.terminal.font_size, 18.);
        assert_eq!(h.m.config.ui.card_radius, 12.);
        assert!(!h.m.config.ui.show_grid);
        assert!(h.m.effects.iter().any(|e| matches!(e, Effect::Warn(w)
            if w.contains("ui.cardRadius") && w.contains("ui.showGrid") && w.contains("ui-themes"))));
    }

    // A joined viewer is sent the host's settings (#433): the look in them, from
    // a host older than this build, is dropped without a notice, and the host's
    // `ui.theme` does not change the viewer's look (#511).
    #[test]
    fn a_host_settings_file_does_not_touch_the_viewers_look() {
        let mut h = Harness::new();
        h.m.apply_settings_text(r#"{"ui.theme": "mine"}"#);
        assert!(h
            .m
            .take_effects()
            .contains(&Effect::LoadUiTheme("mine".into())));
        h.m.apply_ui_theme_text("mine", Some(r#"{"ui.cardRadius": 7}"#));
        h.m.effects.clear();
        h.m.apply_host_settings_text(
            r#"{"ui.theme": "theirs", "ui.cardRadius": 30, "terminal.fontSize": 15}"#,
        );
        assert_eq!(h.m.config.terminal.font_size, 15.);
        assert_eq!(h.m.config.ui.card_radius, 7.);
        assert_eq!(h.m.ui_theme_name, "mine");
        assert!(!h
            .m
            .effects
            .iter()
            .any(|e| matches!(e, Effect::LoadUiTheme(_) | Effect::Warn(_))));
        // The viewer's own settings.json names its theme.
        h.m.note_ui_theme_setting("other");
        assert!(h
            .m
            .take_effects()
            .contains(&Effect::LoadUiTheme("other".into())));
        assert_eq!(
            crate::model::settings_in::ui_theme_name_in("{ // mine\n \"ui.theme\": \"glass\" }"),
            Some("glass".into())
        );
        assert_eq!(crate::model::settings_in::ui_theme_name_in("{}"), None);
    }

    #[test]
    fn a_ui_theme_loads_when_the_setting_changes_and_not_on_every_settings_edit() {
        let mut h = Harness::new();
        h.m.apply_settings_text("{}");
        assert!(h
            .m
            .take_effects()
            .contains(&Effect::LoadUiTheme("default".into())));
        h.m.apply_settings_text(r#"{"terminal.fontSize": 17}"#);
        assert!(!h
            .m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::LoadUiTheme(_))));
        h.m.apply_settings_text(r#"{"ui.theme": "glass"}"#);
        assert!(h
            .m
            .take_effects()
            .contains(&Effect::LoadUiTheme("glass".into())));
    }

    // A name with no file keeps the look you had and says so; `default` needs no file.
    #[test]
    fn a_ui_theme_with_no_file_keeps_the_look_you_had() {
        let mut h = Harness::new();
        h.m.apply_ui_theme_text("glass", Some(r#"{"ui.cardRadius": 12}"#));
        h.m.effects.clear();
        h.m.apply_ui_theme_text("ghost", None);
        assert_eq!(h.m.ui_theme_name, "glass");
        assert_eq!(h.m.config.ui.card_radius, 12.);
        assert!(h
            .m
            .effects
            .iter()
            .any(|e| matches!(e, Effect::Warn(w) if w.contains("ghost"))));
        h.m.effects.clear();
        h.m.apply_ui_theme_text("default", None);
        assert_eq!(h.m.ui_theme_name, "default");
        assert_eq!(h.m.config.ui.card_radius, 0.);
        assert!(h.m.effects.is_empty());
    }

    // The watcher reports every file; only the one in force counts, and a file
    // that failed to load at startup is retried by the name the setting gave.
    #[test]
    fn only_the_ui_theme_in_force_follows_its_file() {
        let mut h = Harness::new();
        h.m.apply_settings_text(r#"{"ui.theme": "glass"}"#);
        h.m.apply_ui_theme_text("glass", Some("{ broken"));
        assert_eq!(h.m.ui_theme_name, "", "never loaded");
        h.m.ui_theme_file_changed("other", r#"{"ui.cardRadius": 5}"#);
        assert_eq!(h.m.config.ui.card_radius, 0.);
        h.m.ui_theme_file_changed("glass", r#"{"ui.cardRadius": 5}"#);
        assert_eq!(h.m.config.ui.card_radius, 5.);
        h.m.ui_theme_file_changed("other", r#"{"ui.cardRadius": 9}"#);
        assert_eq!(h.m.config.ui.card_radius, 5.);
        h.m.ui_theme_file_changed("glass", r#"{"ui.cardRadius": 6}"#);
        assert_eq!(h.m.config.ui.card_radius, 6.);
    }

    // The picker (#511): rows from the folder, the one you had first under
    // "active", a move previews, cancel puts back, Enter writes `ui.theme`.
    #[test]
    fn the_ui_theme_picker_previews_cancels_and_saves() {
        use crate::model::palette_state::{Source, ACTIVE_THEME_HINT};
        let mut h = Harness::new();
        h.m.apply_ui_theme_text("default", Some("{}"));
        let effects = h.run("uitheme.pick");
        assert!(effects.contains(&Effect::RefreshUiThemes));
        h.m.ui_theme_names = vec!["default".into(), "glass".into(), "zen".into()];
        h.m.ui_theme_name = "glass".into();
        h.m.ui_theme_before_preview = Some("glass".into());
        let items = h.m.palette_items(Source::UiThemes, &[]);
        assert_eq!(
            items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            ["glass", "default", "zen"]
        );
        assert_eq!(items[0].hint.as_deref(), Some(ACTIVE_THEME_HINT));
        assert!(!Source::UiThemes.dims_canvas());
        assert!(Source::UiThemes.keeps_its_order());
        h.m.palette_preview(Source::UiThemes, Some("zen"));
        assert!(h
            .m
            .take_effects()
            .contains(&Effect::LoadUiTheme("zen".into())));
        h.m.palette_preview(Source::UiThemes, None);
        assert!(h
            .m
            .take_effects()
            .contains(&Effect::LoadUiTheme("glass".into())));
        h.m.palette_run(Source::UiThemes, "zen");
        assert!(h.m.take_effects().contains(&Effect::SaveSetting {
            path: "ui.theme".into(),
            value: serde_json::json!("zen"),
        }));
    }

    // #511: the label of the card Cmd+1 fitted hides when the theme asks.
    #[test]
    fn the_fitted_card_hides_its_label_when_the_ui_theme_asks() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        h.run("canvas.zoom.fitCard");
        assert!(h.m.framing);
        assert!(!h.m.card_label_hidden(&b), "off by default");
        h.m.apply_ui_theme_text("default", Some(r#"{"ui.hideLabelWhenFitted": true}"#));
        assert!(h.m.card_label_hidden(&b));
        assert!(!h.m.card_label_hidden(&a), "only the fitted card");
        h.m.set_focus(Some(&a));
        assert!(!h.m.card_label_hidden(&b), "not once focus left it");
        // The maximised card keeps its own key, which stays in settings.json.
        h.m.apply_ui_theme_text("default", Some("{}"));
        h.m.apply_settings_text(r#"{"ui.hideLabelWhenMaximised": true}"#);
        h.m.selection.maximized = true;
        assert!(h.m.card_label_hidden(&a));
    }

    // #548: a workspace with one card needs no Cmd+1 to lose its label.
    #[test]
    fn the_only_card_of_a_workspace_hides_its_label_when_the_ui_theme_asks() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        assert!(!h.m.card_label_hidden(&a), "off by default");
        h.m.apply_ui_theme_text("default", Some(r#"{"ui.hideLabelWhenFitted": true}"#));
        assert!(!h.m.framing);
        assert_eq!(h.m.here().len(), 1);
        assert!(h.m.card_label_hidden(&a));
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        assert!(!h.m.card_label_hidden(&b), "two cards: the label is back");
    }

    #[test]
    fn hide_build_number_is_a_setting_off_by_default() {
        let mut h = Harness::new();
        assert!(!h.m.config.ui.hide_build_number);
        h.m.apply_settings_text(r#"{"ui.hideBuildNumber": true}"#);
        assert!(h.m.config.ui.hide_build_number);
    }

    #[test]
    fn hide_version_is_a_setting_off_by_default() {
        let mut h = Harness::new();
        assert!(!h.m.config.ui.hide_version);
        h.m.apply_settings_text(r#"{"ui.hideVersion": true}"#);
        assert!(h.m.config.ui.hide_version);
        assert!(!h.m.config.ui.hide_build_number, "the two are independent");
    }

    #[test]
    fn hide_remote_branches_is_a_setting_on_by_default() {
        let mut h = Harness::new();
        assert!(h.m.config.ui.hide_remote_branches);
        h.m.apply_settings_text(r#"{"ui.hideRemoteBranches": false}"#);
        assert!(!h.m.config.ui.hide_remote_branches);
    }

    // The file is checked before it is applied, and a file with an error is not
    // accepted: the settings in force stay and the notice says what is wrong.
    #[test]
    fn a_settings_file_with_an_error_is_not_accepted() {
        let mut h = Harness::new();
        h.m.apply_settings_text(r#"{"terminal.fontSize": 21}"#);
        let warned = |h: &mut Harness| {
            h.m.take_effects()
                .iter()
                .filter_map(|e| match e {
                    Effect::Warn(w) => Some(w.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let _ = warned(&mut h);
        // a setting of the wrong kind
        h.m.apply_settings_text(r#"{"terminal.fontSize": "big", "ui.animations": false}"#);
        let w = warned(&mut h);
        assert!(
            w.iter()
                .any(|m| m.contains("terminal.fontSize") && m.contains("a number")),
            "{w:?}"
        );
        assert_eq!(
            h.m.config.terminal.font_size, 21.,
            "nothing of it was applied"
        );
        assert!(h.m.config.ui.animations, "not even the part that was fine");
        // a file that is not an object
        h.m.apply_settings_text("[1, 2]");
        assert!(!warned(&mut h).is_empty());
        assert_eq!(h.m.config.terminal.font_size, 21.);
        // what must NOT be refused: the nested shape, a list for the background,
        // an unknown name, a number out of range, a trailing comma, comments
        h.m.apply_settings_text(
            "{ // mine\n \"terminal\": {\"fontSize\": 19,},\n \"ui.panStep\": [100],\n \"nope.nothing\": 1,\n \"ui.fitPadding\": 7000,\n}",
        );
        assert!(warned(&mut h).is_empty());
        assert!(h.m.settings_error.is_none());
        assert_eq!(h.m.config.terminal.font_size, 19.);
        assert_eq!(h.m.config.ui.fit_padding, 500., "clamped, not refused");
    }

    #[test]
    fn a_keybindings_file_with_an_error_keeps_the_bindings_you_had() {
        let mut h = Harness::new();
        h.m.apply_keymap_text(r#"{"cmd+shift+y": "app.palette"}"#);
        let had = h.m.keymap.clone();
        let _ = h.m.take_effects();
        h.m.apply_keymap_text(r#"{"cmd+shift+y": "app.palette",,}"#);
        assert_eq!(h.m.keymap, had, "the bindings in force stay");
        assert!(h
            .m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::Warn(w) if w.contains("not applied"))));
    }

    // Saving a setting into a file whose last entry already ends in a comma
    // must leave a file that still parses.
    #[test]
    fn saving_a_setting_into_a_file_with_a_trailing_comma_still_parses() {
        let text = "{\n  \"terminal.fontSize\": 16,\n  \"ui.fitPadding\": 9,\n}\n";
        let patched =
            Model::patched_settings(Some(text), "ui.fitMagnify", &serde_json::json!(true))
                .expect("a change");
        let mut h = Harness::new();
        h.m.apply_settings_text(&patched);
        assert!(h.m.settings_error.is_none(), "{patched}");
        assert!(h.m.config.ui.fit_magnify);
        assert_eq!(h.m.config.terminal.font_size, 16.);
    }

    // A swap trades whole rects; focus stays on the card that moved.
    #[test]
    fn a_swap_trades_rects_and_animates_both() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        let (ra, rb) = (h.m.card(&a).unwrap().rect, h.m.card(&b).unwrap().rect);
        h.m.set_focus(Some(&a));
        let effects = h.run("card.swap.right");
        assert_eq!(h.m.card(&a).unwrap().rect, rb);
        assert_eq!(h.m.card(&b).unwrap().rect, ra);
        assert_eq!(h.focused().id, a);
        assert!(effects
            .iter()
            .any(|e| matches!(e, Effect::MarkSwap(ids) if ids.len() == 2 && ids[0].1 == ra)));
    }

    // Any canvas-level zoom drops out of maximise.
    #[test]
    fn maximise_toggles_and_a_fit_leaves_it() {
        let mut h = Harness::new();
        h.run("card.maximize.toggle");
        assert!(h.m.selection.maximized);
        let effects = h.run("canvas.zoom.actual");
        assert!(!h.m.selection.maximized);
        assert!(effects
            .iter()
            .any(|e| matches!(e, Effect::AnimateFit(v) if v.scale == 1.)));
    }

    // #402: the "what's new" sheet is modal, flashes when a key is typed into
    // it for WHATS_NEW_FLASH_MS, and closes without touching anything else.
    #[test]
    fn the_whats_new_sheet_is_modal_flashes_and_closes() {
        use crate::model::WHATS_NEW_FLASH_MS;
        let mut h = Harness::new();
        let focus = h.m.selection.focused_id.clone();
        assert!(!h.m.modal_open());
        h.run("help.whatsNew");
        assert!(h.m.whats_new_open && h.m.modal_open() && h.m.overlay_open());
        assert_eq!(h.m.key_context().overlay, "whatsNew");
        let t = h.m.now_ms;
        assert!(!h.m.whats_new_flashing(t));
        h.m.flash_whats_new();
        assert!(h.m.whats_new_flashing(t + WHATS_NEW_FLASH_MS - 1.));
        assert!(!h.m.whats_new_flashing(t + WHATS_NEW_FLASH_MS));
        h.m.close_whats_new();
        assert!(!h.m.modal_open() && !h.m.whats_new_flashing(t));
        assert_eq!(h.m.selection.focused_id, focus);
    }

    // #265: `ift -t <file> [card]` puts a file in a tab of an editor card: the
    // focused one by default, a named one when given, a file already open is
    // switched to, a terminal is refused, and with no editor focused it opens
    // a card of its own.
    #[test]
    fn a_file_opens_as_a_tab_of_an_editor_card() {
        let mut h = Harness::new();
        // No editor focused: a card of its own, an editor.
        let before = h.m.cards.len();
        let first = h.m.open_file_tab("/tmp/a.rs", None, None).unwrap();
        assert_eq!(h.m.cards.len(), before + 1);
        assert_eq!(h.m.card(&first).unwrap().kind, CardKind::Editor);
        // Now that editor is focused: the next file is a tab of it.
        let second = h.m.open_file_tab("/tmp/b.rs", None, None).unwrap();
        assert_eq!(second, first);
        assert_eq!(h.m.cards.len(), before + 1, "no new card");
        let tabs = h.m.card(&first).unwrap().tabs.clone();
        assert!(tabs.contains(&"/tmp/a.rs".to_string()) && tabs.contains(&"/tmp/b.rs".to_string()));
        assert_eq!(h.m.card(&first).unwrap().active_tab, tabs.len() - 1);
        // A file already open is switched to, not opened twice.
        h.m.open_file_tab("/tmp/a.rs", None, None).unwrap();
        let after = h.m.card(&first).unwrap();
        assert_eq!(after.tabs, tabs);
        assert_eq!(after.tabs[after.active_tab], "/tmp/a.rs");
        // A named card: by number, even when another card is focused.
        let number = h.m.card(&first).unwrap().number;
        h.run("card.new.terminal");
        let named =
            h.m.open_file_tab("/tmp/c.rs", Some(&format!("#{number}")), None)
                .unwrap();
        assert_eq!(named, first);
        assert!(h
            .m
            .card(&first)
            .unwrap()
            .tabs
            .contains(&"/tmp/c.rs".to_string()));
        // A terminal is not an editor.
        let term =
            h.m.cards
                .iter()
                .find(|c| c.kind == CardKind::Terminal)
                .unwrap()
                .number;
        let err =
            h.m.open_file_tab("/tmp/d.rs", Some(&term.to_string()), None)
                .unwrap_err();
        assert!(err.contains("not an editor"), "{err}");
        assert!(h.m.open_file_tab("/tmp/e.rs", Some("#999"), None).is_err());
    }

    // #419: Cmd+A selects every card of the workspace and keeps the focus where
    // it was; a locked editor keeps Cmd+A for its text.
    #[test]
    fn cmd_a_selects_every_card_and_a_locked_editor_keeps_its_own() {
        let mut h = Harness::new();
        let ids = four_cards(&mut h);
        h.m.set_focus(Some(&ids[2]));
        assert!(handle_chord(&mut h.m, &h.r, "cmd+a"));
        assert_eq!(h.m.selected_ids().len(), 4, "all four are selected");
        assert_eq!(
            h.m.selection.focused_id.as_deref(),
            Some(ids[2].as_str()),
            "the focus stays on the card it was on"
        );
        // A locked editor: Cmd+A is not ours.
        h.m.cards[0].kind = CardKind::Editor;
        h.m.cards[0].locked = true;
        let id = h.m.cards[0].id.clone();
        h.m.set_focus(Some(&id));
        assert!(!handle_chord(&mut h.m, &h.r, "cmd+a"));
    }

    // #398: the keyboard pans the view by a fixed number of SCREEN pixels, a
    // repeat adds to where the last press is heading, and the focus stays.
    #[test]
    fn the_pan_keys_move_the_view_a_screen_step_and_chain() {
        let mut h = Harness::new();
        let focus = h.m.selection.focused_id.clone();
        h.m.viewport = crate::viewport::Viewport {
            x: 100.,
            y: 50.,
            scale: 0.5,
        };
        let step = h.m.config.ui.pan_step / 0.5;
        let effects = h.run("canvas.pan.right");
        assert!(effects.iter().any(|e| matches!(
            e, Effect::AnimatePan { x, y } if (*x - (100. + step)).abs() < 1e-9 && *y == 50.
        )));
        let effects = h.run("canvas.pan.right");
        assert!(
            effects.iter().any(|e| matches!(
                e, Effect::AnimatePan { x, .. } if (*x - (100. + 2. * step)).abs() < 1e-9
            )),
            "a second press adds to the first's target, not to where the view is"
        );
        let effects = h.run("canvas.pan.up");
        assert!(effects.iter().any(|e| matches!(
            e, Effect::AnimatePan { x, y } if (*x - (100. + 2. * step)).abs() < 1e-9
                && (*y - (50. - step)).abs() < 1e-9
        )));
        assert_eq!(
            h.m.selection.focused_id, focus,
            "panning does not move focus"
        );
    }

    // `ui.panStep` is the step a press moves, in screen pixels at any zoom.
    #[test]
    fn the_pan_step_setting_sets_how_far_a_press_goes() {
        let mut h = Harness::new();
        h.m.config.ui.pan_step = 300.;
        h.m.viewport = crate::viewport::Viewport {
            x: 0.,
            y: 0.,
            scale: 1.,
        };
        let effects = h.run("canvas.pan.down");
        assert!(effects.iter().any(
            |e| matches!(e, Effect::AnimatePan { x, y } if *x == 0. && (*y - 300.).abs() < 1e-9)
        ));
    }

    // Cmd+3 with several cards selected fits exactly those cards; with one
    // it fits that card's block.
    #[test]
    fn fit_group_fits_a_selection_of_cards() {
        let mut h = Harness::new();
        let ids = four_cards(&mut h);
        h.m.set_focus(Some(&ids[0]));
        h.m.extend_to(&ids[3]);
        let rects: Vec<_> = [&ids[0], &ids[3]]
            .iter()
            .map(|id| h.m.card(id).unwrap().rect)
            .collect();
        let want = crate::viewport::fit_rect(
            crate::viewport::bounding_rect(&rects).unwrap(),
            h.m.view_size,
        );
        let effects = h.run("canvas.zoom.fitGroup");
        assert!(effects
            .iter()
            .any(|e| matches!(e, Effect::AnimateFit(v) if *v == want)));
    }

    // A closed terminal is watched, not timed: kept while it works, ended
    // after PARK_MS of quiet, kept while its agent waits for you (Alt+T
    // brings that one back), and a reopen takes the running program back.
    #[test]
    fn a_closed_terminal_runs_until_quiet_and_a_reopen_takes_it_back() {
        use crate::agent_state::AgentState::{Waiting, Working};
        use crate::backend::PaneEvent;
        use crate::model::lifecycle::PARK_MS;
        let mut h = Harness::new();
        h.m.can_park = true;
        let ids = four_cards(&mut h);
        for (i, id) in ids.iter().enumerate() {
            let c = h.m.card_mut(id).unwrap();
            c.pane_id = Some(100 + i as u32);
            c.session = Some(format!("s{i}"));
        }
        let kills = |h: &mut Harness| -> Vec<u32> {
            h.m.take_effects()
                .into_iter()
                .filter_map(|e| match e {
                    Effect::KillPane(p) => Some(p),
                    _ => None,
                })
                .collect()
        };
        // A build: output keeps it alive past the minute, quiet ends it.
        h.m.set_focus(Some(&ids[0]));
        let effects = h.run("card.close");
        assert!(!effects.iter().any(|e| matches!(e, Effect::KillPane(_))));
        let t = h.m.now_ms;
        h.m.tick(t + PARK_MS - 1.);
        h.m.apply_pane_event(100, &PaneEvent::Output(b"compiling".to_vec()));
        h.m.tick(t + PARK_MS + 1.);
        assert!(kills(&mut h).is_empty(), "still printing, still running");
        let later = h.m.now_ms;
        h.m.tick(later + PARK_MS);
        assert_eq!(kills(&mut h), vec![100], "a quiet minute ends it");
        assert!(h.m.parked.is_empty());

        // An agent waiting for you is kept however long, and Alt+T
        // reopens it with the state it has now.
        h.m.set_focus(Some(&ids[1]));
        h.m.card_mut(&ids[1]).unwrap().agent = Working;
        h.run("card.close");
        h.m.parked[0].card.agent = Waiting;
        let t = h.m.now_ms;
        h.m.tick(t + 10. * PARK_MS);
        assert!(kills(&mut h).is_empty());
        assert_eq!(
            h.m.waiting_parked().map(|c| c.id.clone()),
            Some(ids[1].clone())
        );
        // Another card closed since does not change what Alt+T brings.
        h.m.set_focus(Some(&ids[2]));
        h.run("card.close");
        assert!(h.m.reopen_waiting());
        let effects = h.m.take_effects();
        assert!(effects
            .iter()
            .any(|e| matches!(e, Effect::ReleasePane(101))));
        assert_eq!(h.m.card(&ids[1]).unwrap().agent, Waiting);
        assert!(h.m.waiting_parked().is_none());
        // Cmd+Shift+T is still the card closed last.
        h.run("card.reopen");
        assert!(h.m.card(&ids[2]).is_some());
        // Undoing the waiting card's close now finds it back already.
        let before = h.m.cards.len();
        h.m.reopen_card(h.m.card(&ids[1]).unwrap().clone());
        assert_eq!(h.m.cards.len(), before, "no twin");

        // Cmd+Shift+T reopens, as in a browser; the placement menu moved.
        let chord = |c: &str| {
            h.m.keymap
                .iter()
                .find(|(k, _)| k == c)
                .map(|(_, id)| id.clone())
        };
        assert_eq!(chord("cmd+shift+t").as_deref(), Some("card.reopen"));
        assert_eq!(chord("cmd+ctrl+t").as_deref(), Some("card.place"));
    }

    // A rectangle selects the cards it touches, the nearest to where it
    // began leading; Shift keeps what was selected; Cmd+click toggles.
    #[test]
    fn a_marquee_selects_what_it_touches_and_cmd_click_toggles() {
        use crate::grid::{Point, Rect};
        let mut h = Harness::new();
        let ids = four_cards(&mut h);
        let r: Vec<Rect> = ids.iter().map(|id| h.m.card(id).unwrap().rect).collect();
        // From just outside card 0's top-left, across cards 0 and 1 only.
        let start = Point {
            x: r[0].x - 5.,
            y: r[0].y - 5.,
        };
        let span = Rect {
            x: start.x,
            y: start.y,
            w: (r[1].x + 10.) - start.x,
            h: 10.,
        };
        h.m.marquee_select(span, start, None);
        h.m.marquee_done();
        let mut got = h.m.selected_ids();
        got.sort();
        let mut want = vec![ids[0].clone(), ids[1].clone()];
        want.sort();
        assert_eq!(got, want);
        assert_eq!(
            h.m.selection.focused_id.as_deref(),
            Some(ids[0].as_str()),
            "nearest leads"
        );
        // Shift+drag over card 2 alone adds it.
        let kept = h.m.selected_ids();
        let c2 = Rect {
            x: r[2].x + 1.,
            y: r[2].y + 1.,
            w: 5.,
            h: 5.,
        };
        h.m.marquee_select(c2, Point { x: c2.x, y: c2.y }, Some(&kept));
        assert_eq!(h.m.selected_ids().len(), 3);
        // A drag over nothing, without Shift, selects nothing.
        let far = Rect {
            x: -1e6,
            y: -1e6,
            w: 5.,
            h: 5.,
        };
        h.m.marquee_select(far, Point { x: far.x, y: far.y }, None);
        assert!(h.m.selected_ids().is_empty());
        // Cmd+click: adds a card, takes a selected one out, and a lone
        // focused card is left to its body.
        h.m.set_focus(Some(&ids[0]));
        assert!(
            !h.m.toggle_selected(&ids[0]),
            "a link click on the card you are in"
        );
        assert!(h.m.toggle_selected(&ids[3]));
        assert_eq!(h.m.selected_ids().len(), 2);
        assert!(h.m.toggle_selected(&ids[0]));
        assert_eq!(h.m.selected_ids(), vec![ids[3].clone()]);
    }

    // A selection dragged together lands when the space is free, even when
    // its cards belong to different groups; onto another card it goes back.
    #[test]
    fn a_selection_across_groups_moves_as_one() {
        let mut h = Harness::new();
        let ids = four_cards(&mut h);
        let ga = h.m.add_group("a");
        let gb = h.m.add_group("b");
        h.m.card_mut(&ids[0]).unwrap().group_id = Some(ga);
        h.m.card_mut(&ids[1]).unwrap().group_id = Some(gb);
        let moved = [ids[0].clone(), ids[1].clone()];
        let start: Vec<_> = moved
            .iter()
            .map(|id| (id.clone(), h.m.card(id).unwrap().rect))
            .collect();
        let far = 100_000.;
        for id in &moved {
            h.m.card_mut(id).unwrap().rect.y += far;
        }
        assert!(h.m.end_gesture(&moved, &start), "free space: it lands");
        assert_eq!(h.m.card(&ids[0]).unwrap().rect.y, start[0].1.y + far);
        // Onto card 2: back where it started.
        let back: Vec<_> = moved
            .iter()
            .map(|id| (id.clone(), h.m.card(id).unwrap().rect))
            .collect();
        let target = h.m.card(&ids[2]).unwrap().rect;
        h.m.card_mut(&ids[0]).unwrap().rect = target;
        assert!(!h.m.end_gesture(&moved, &back));
        assert_eq!(h.m.card(&ids[0]).unwrap().rect, back[0].1);
    }

    // #91: opening the settings focuses the user's file alone; the defaults
    // card beside it is not part of a selection.
    #[test]
    fn opening_settings_selects_only_the_users_file() {
        let mut h = Harness::new();
        four_cards(&mut h);
        h.run("app.settings.file");
        let focused = h.m.focused().cloned().expect("a focused card");
        assert!(focused
            .path
            .as_deref()
            .unwrap_or("")
            .ends_with("settings.json"));
        assert_eq!(h.m.selected().len(), 1, "one card selected");
        assert_eq!(h.m.config_pairs.len(), 1, "the pair is still remembered");
    }

    // The ui theme in force opens as a file beside default.json, the way
    // settings.json opens beside its defaults; the built-in look is one card.
    #[test]
    fn the_ui_theme_file_opens_beside_the_default_one() {
        let mut h = Harness::new();
        four_cards(&mut h);
        h.m.ui_theme_name = "my-theme".into();
        h.run("uitheme.file");
        let path = |h: &Harness| {
            h.m.focused()
                .and_then(|c| c.path.clone())
                .unwrap_or_default()
        };
        assert!(
            path(&h).ends_with("ui-themes/my-theme.json"),
            "{}",
            path(&h)
        );
        assert!(h.m.cards.iter().any(|c| c
            .path
            .as_deref()
            .is_some_and(|p| p.ends_with("ui-themes/default.json"))));
        assert_eq!(
            h.m.config_pairs.len(),
            1,
            "closed together, like the settings pair"
        );
        let before = h.m.cards.len();
        h.run("uitheme.file");
        assert_eq!(h.m.cards.len(), before, "open cards are reused");
        let mut h = Harness::new();
        h.m.ui_theme_name = String::new();
        let before = h.m.cards.len();
        h.run("uitheme.file");
        assert_eq!(h.m.cards.len(), before + 1, "the built-in look: one card");
        assert!(path(&h).ends_with("ui-themes/default.json"));
    }

    // #745: with ui.settings on (the default since #885), Cmd+, asks for the
    // window and opens no card; the file is still one command away.
    #[test]
    fn with_the_settings_window_on_app_settings_asks_for_it_and_the_file_stays_reachable() {
        let mut h = Harness::new();
        four_cards(&mut h);
        let before = h.m.cards.len();
        assert!(h.m.config.ui.settings, "on by default");
        let effects = h.run("app.settings");
        assert!(effects.contains(&Effect::OpenSettingsWindow));
        assert_eq!(h.m.cards.len(), before, "no card opened");
        h.run("app.settings.file");
        let focused = h.m.focused().cloned().expect("a focused card");
        assert!(focused
            .path
            .as_deref()
            .unwrap_or("")
            .ends_with("settings.json"));
    }

    #[test]
    fn with_the_settings_window_off_app_settings_opens_the_file_and_asks_for_no_window() {
        let mut h = Harness::new();
        four_cards(&mut h);
        h.m.config.ui.settings = false;
        let effects = h.run("app.settings");
        assert!(!effects.contains(&Effect::OpenSettingsWindow));
        assert!(h
            .m
            .focused()
            .and_then(|c| c.path.as_deref())
            .unwrap_or("")
            .ends_with("settings.json"));
    }

    // #885: the palette opens the window whatever `ui.settings` says.
    #[test]
    fn open_settings_window_asks_for_it_with_the_setting_off() {
        let mut h = Harness::new();
        four_cards(&mut h);
        let before = h.m.cards.len();
        h.m.config.ui.settings = false;
        let effects = h.run("app.settings.window");
        assert!(effects.contains(&Effect::OpenSettingsWindow));
        assert_eq!(h.m.cards.len(), before, "no card opened");
    }

    // "Open a file" asks for the macOS panel, and what it picks opens as
    // `ift <path>` would: a file in an editor, a folder with its tree (#64).
    #[test]
    fn open_a_file_shows_the_panel_and_opens_the_pick() {
        let mut h = Harness::new();
        let effects = h.run("card.open.file");
        assert!(effects.iter().any(|e| matches!(e, Effect::PickFile { .. })));
        let dir = std::env::temp_dir().join(format!("ift-pick-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("notes.md");
        std::fs::write(&file, "x").unwrap();
        let from = h.focused().id.clone();
        let id =
            h.m.open_picked(&file.to_string_lossy(), Some(&from))
                .unwrap();
        let card = h.m.card(&id).unwrap();
        assert_eq!(card.kind, CardKind::Editor);
        assert_eq!(card.path.as_deref(), Some(file.to_string_lossy().as_ref()));
        let id =
            h.m.open_picked(&dir.to_string_lossy(), Some(&from))
                .unwrap();
        assert!(
            h.m.card(&id).unwrap().explorer,
            "a folder opens with its tree"
        );
    }

    // A dialog owns the keyboard: the group-name prompt is modal, the
    // switcher is not (it runs on Ctrl held down).
    #[test]
    fn a_dialog_is_modal_and_the_switcher_is_not() {
        let mut h = Harness::new();
        let ids = four_cards(&mut h);
        h.m.set_focus(Some(&ids[0]));
        h.m.extend_to(&ids[1]);
        assert!(!h.m.modal_open());
        h.run("group.new");
        assert!(h.m.prompt.is_open(), "Cmd+G asks for the name");
        assert!(h.m.modal_open());
    }

    // Shift+click: the card clicked takes the focus, the one it left stays
    // selected, and a second Shift+click on a member takes it out.
    #[test]
    fn shift_click_builds_a_selection_and_takes_cards_out() {
        let mut h = Harness::new();
        let ids = four_cards(&mut h);
        h.m.set_focus(Some(&ids[0]));
        h.m.extend_to(&ids[1]);
        h.m.extend_to(&ids[2]);
        assert_eq!(h.m.selection.focused_id.as_deref(), Some(ids[2].as_str()));
        assert_eq!(h.m.selection.extra, vec![ids[0].clone(), ids[1].clone()]);
        h.m.tick(h.m.now_ms + 5_000.);
        assert_eq!(h.m.selection.extra.len(), 2, "nothing clears it on its own");
        h.m.extend_to(&ids[0]);
        assert_eq!(h.m.selection.extra, vec![ids[1].clone()]);
    }

    // Cmd+= / Cmd+- size the terminal font, one point a press, saved, and
    // stop at the ends; the canvas does not zoom.
    #[test]
    fn the_font_keys_size_the_terminal_font_and_save_it() {
        let mut h = Harness::new();
        h.m.config.terminal.font_size = 14.;
        let effects = h.run("terminal.font.bigger");
        assert_eq!(h.m.config.terminal.font_size, 15.);
        assert!(effects.iter().any(|e| matches!(
            e,
            Effect::SaveSetting { path, value } if path == "terminal.fontSize" && value == 15.
        )));
        assert!(!effects
            .iter()
            .any(|e| matches!(e, Effect::AnimateZoom { .. })));
        h.run("terminal.font.smaller");
        h.run("terminal.font.smaller");
        assert_eq!(h.m.config.terminal.font_size, 13.);
        h.m.config.terminal.font_size = 6.;
        let effects = h.run("terminal.font.smaller");
        assert_eq!(h.m.config.terminal.font_size, 6.);
        assert!(!effects
            .iter()
            .any(|e| matches!(e, Effect::SaveSetting { .. })));
        assert_eq!(
            h.m.keymap
                .iter()
                .find(|(c, _)| c == "cmd+=")
                .map(|(_, id)| id.as_str()),
            Some("terminal.font.bigger")
        );
    }

    // A held zoom key chains from the pending target, not the passing scale.
    #[test]
    fn zoom_chains_from_the_pending_scale() {
        let mut h = Harness::new();
        let effects = h.run("canvas.zoom.in");
        let Some(Effect::AnimateZoom { scale, .. }) = effects
            .iter()
            .find(|e| matches!(e, Effect::AnimateZoom { .. }))
        else {
            panic!()
        };
        assert!((scale - 1.2).abs() < 1e-9);
        h.m.pending_scale = Some(*scale);
        let effects = h.run("canvas.zoom.in");
        let Some(Effect::AnimateZoom { scale, .. }) = effects
            .iter()
            .find(|e| matches!(e, Effect::AnimateZoom { .. }))
        else {
            panic!()
        };
        assert!((scale - 1.44).abs() < 1e-9);
    }

    // Fit-card keeps framing, so the next arrow re-fits instead of nudging.
    #[test]
    fn fit_card_frames_and_the_next_focus_move_refits() {
        let mut h = Harness::new();
        h.run("card.new.terminal");
        h.run("canvas.zoom.fitCard");
        assert!(h.m.framing);
        let effects = h.run("focus.move.left");
        assert!(effects.iter().any(|e| matches!(e, Effect::AnimateFit(_))));
        assert!(h.m.framing);
    }

    // Cmd+3 on a loose card frames the block of cards around it (here a
    // split's pieces and the card beside them), not only a group.
    #[test]
    fn fit_group_frames_a_loose_cards_cluster() {
        let mut h = Harness::new();
        h.run("card.new.terminal");
        h.run("card.split.right");
        let rects: Vec<_> = h.m.cards.iter().map(|c| c.rect).collect();
        assert_eq!(rects.len(), 3);
        let want = crate::viewport::bounding_rect(&rects).unwrap();
        let effects = h.run("canvas.zoom.fitGroup");
        let Some(Effect::AnimateFit(v)) =
            effects.iter().find(|e| matches!(e, Effect::AnimateFit(_)))
        else {
            panic!("no fit")
        };
        assert_eq!(*v, crate::viewport::fit_rect(want, h.m.view_size));
    }

    // #87: `ui.fitPadding` is the margin around a fit and `ui.fitMagnify`
    // lets it pass 100%; the defaults are the old fixed 48 px and the cap.
    #[test]
    fn fit_settings_set_the_margin_and_the_ceiling() {
        use crate::viewport::{fit_rect_with, FIT_PADDING, MAX_FIT_SCALE, MAX_SCALE};
        let mut h = Harness::new();
        let ids = four_cards(&mut h);
        let rect = h.m.card(&ids[0]).unwrap().rect;
        let size = h.m.view_size;
        assert_eq!(
            h.m.fit_viewport(rect),
            fit_rect_with(rect, size, FIT_PADDING, MAX_FIT_SCALE),
            "defaults are the old fit"
        );
        h.m.apply_settings_text(r#"{"ui.fitPadding": 0, "ui.fitMagnify": true}"#);
        assert_eq!(
            h.m.fit_viewport(rect),
            fit_rect_with(rect, size, 0., MAX_SCALE)
        );
        // A card smaller than the window grows past 100% only when asked.
        let small = crate::grid::Rect {
            x: 0.,
            y: 0.,
            w: 100.,
            h: 100.,
        };
        assert!(h.m.fit_viewport(small).scale > 1.);
        h.m.apply_settings_text(r#"{"ui.fitPadding": 0}"#);
        assert_eq!(h.m.fit_viewport(small).scale, 1.);
    }

    // `ui.fitSplitSlot`: Cmd+1 on a split half frames both halves by default;
    // off, it fits the half itself.
    #[test]
    fn fit_split_slot_off_fits_the_half_alone() {
        let mut h = Harness::new();
        h.run("card.split.right");
        let half = h.m.focused().unwrap().rect;
        let slot = {
            let rects: Vec<_> = h.m.cards.iter().map(|c| c.rect).collect();
            crate::viewport::bounding_rect(&rects).unwrap()
        };
        let selected = h.m.selected();
        let rects: Vec<_> = selected.iter().map(|c| c.rect).collect();
        let groups: Vec<_> = selected.iter().map(|c| c.soft_group_id.clone()).collect();
        assert_eq!(h.m.slot_bounds(&rects, &groups), Some(slot));
        h.m.apply_settings_text(r#"{"ui.fitSplitSlot": false}"#);
        assert_eq!(h.m.slot_bounds(&rects, &groups), Some(half));
    }

    // Cmd+Ctrl+Enter on an empty slot (the phantom) grows it into the free
    // room, so a slot beside a quarter can become a card of any size up to the
    // default. A slot with nothing to grow into says so.
    #[test]
    fn fill_the_free_space_grows_the_phantom() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        let default = h.m.default_size();
        let quarter = h.m.card(&id).unwrap().rect;
        let small = crate::grid::Rect {
            w: default.w / 2.,
            h: default.h / 2.,
            ..quarter
        };
        h.m.card_mut(&id).unwrap().rect = small;
        h.run("focus.move.right");
        let phantom = h.m.selection.phantom.clone().expect("a slot");
        assert_eq!((phantom.rect.w, phantom.rect.h), (small.w, small.h));
        h.run("card.size.reset");
        let grown = h.m.selection.phantom.clone().expect("still a slot").rect;
        assert!(grown.w > small.w || grown.h > small.h, "{grown:?}");
        assert!(grown.w <= default.w && grown.h <= default.h);
        assert!(h.m.focused().is_none(), "no card was made or focused");
    }

    // `cards.gap` (#232) is the space every placement leaves: a split, a new
    // card, a tidy and a group frame all take it, where the constant used to
    // be 25. The nearest two cards are exactly one gap apart and none is closer.
    fn nearest_gap(h: &Harness) -> (f64, f64) {
        let rects: Vec<crate::grid::Rect> = h.m.here().iter().map(|c| c.rect).collect();
        let mut nearest = f64::MAX;
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                let dx = (b.x - (a.x + a.w)).max(a.x - (b.x + b.w));
                let dy = (b.y - (a.y + a.h)).max(a.y - (b.y + b.h));
                // beside each other (they overlap on the other axis), else a corner
                let d = if dy < 0. {
                    dx
                } else if dx < 0. {
                    dy
                } else {
                    f64::MAX
                };
                nearest = nearest.min(d);
            }
        }
        let overlapping = rects.iter().enumerate().any(|(i, a)| {
            rects[i + 1..]
                .iter()
                .any(|b| crate::layout::rects_overlap(*a, *b))
        });
        (nearest, if overlapping { 1. } else { 0. })
    }

    #[test]
    fn the_gap_setting_spaces_splits_new_cards_and_group_frames() {
        for gap in [0., 10., 60.] {
            let mut h = Harness::new();
            h.m.apply_settings_text(&format!("{{\"cards.gap\": {gap}}}"));
            assert_eq!(h.m.gap(), gap);
            assert_eq!(h.m.group_pad(), gap / 2.);
            h.run("card.split.right");
            h.run("card.new.terminal");
            h.run("card.new.terminal");
            h.run("card.new.terminal");
            let (nearest, overlapping) = nearest_gap(&h);
            assert_eq!(overlapping, 0., "gap {gap}: cards overlap");
            assert_eq!(
                nearest, gap,
                "gap {gap}: the nearest cards are one gap apart"
            );
            // Canvas: tidy puts them back in the block, still a gap apart.
            h.run("canvas.tidy");
            let (nearest, overlapping) = nearest_gap(&h);
            assert_eq!(overlapping, 0., "gap {gap}: tidy overlaps");
            assert_eq!(nearest, gap, "gap {gap}: tidy keeps one gap");
        }
    }

    #[test]
    fn the_gap_defaults_to_the_grid_and_is_clamped() {
        let mut h = Harness::new();
        assert_eq!(h.m.gap(), crate::cards::GUTTER);
        h.m.apply_settings_text(r#"{"cards.gap": 900}"#);
        assert_eq!(h.m.gap(), 200.);
        h.m.apply_settings_text(r#"{"cards.gap": -5}"#);
        assert_eq!(h.m.gap(), 0.);
    }

    fn edit_from(h: &mut Harness, card: Option<&str>, path: &str) -> crate::cli::CliReply {
        h.m.run_ift(
            &crate::cli::CliRequest {
                id: 77,
                cmd: "edit".into(),
                args: vec![path.into()],
                card_id: card.map(String::from),
            },
            &[],
        )
    }

    // `ift ~/.zshrc` in a terminal: the file opens over that card, same
    // rect, locked and focused, the request left for later; the terminal
    // drops out of what you can navigate to; closing answers the waiting
    // `ift` and hands the focus back, with nothing for Cmd+Z to bring back.
    #[test]
    fn edit_opens_in_place_and_closing_answers_the_waiting_ift() {
        let mut h = Harness::new();
        let term = h.focused().id.clone();
        let rect = h.focused().rect;
        let reply = edit_from(&mut h, Some(&term), "/Users/me/.zshrc");
        assert!(reply.ok);
        assert!(h.m.reply_deferred, "answered when it closes, not now");
        let cover = h.focused().clone();
        assert_ne!(cover.id, term);
        assert_eq!(
            (cover.kind, cover.rect, cover.locked),
            (CardKind::Editor, rect, true)
        );
        assert_eq!(cover.path.as_deref(), Some("/Users/me/.zshrc"));
        assert!(
            h.m.here().iter().all(|c| c.id != term),
            "the terminal is under it"
        );
        assert!(!h.m.save_text().unwrap().contains(&cover.id), "not saved");
        h.m.take_effects();
        let effects = h.run("card.close");
        assert!(effects.iter().any(|e| matches!(
            e,
            Effect::CliReply {
                id: 77,
                ok: true,
                ..
            }
        )));
        assert_eq!(h.focused().id, term, "back to the shell");
        assert!(h.m.card(&cover.id).is_none());
        assert!(h.m.covers.is_empty() && h.m.edit_waiters.is_empty());
        assert!(h.m.here().iter().any(|c| c.id == term));
        assert!(
            h.m.closed.iter().all(|c| c.id != cover.id),
            "no Cmd+Ctrl+T twin"
        );
    }

    // The pair is one card on screen: moving the cover takes the terminal
    // with it, and so does moving the terminal (a swap, an undo).
    #[test]
    fn a_cover_and_its_terminal_move_together() {
        let mut h = Harness::new();
        let term = h.focused().id.clone();
        edit_from(&mut h, Some(&term), "/tmp/x.txt");
        let cover = h.focused().id.clone();
        let mut to = h.focused().rect;
        to.x += 5000.;
        assert!(
            h.m.drop_card(&cover, to),
            "its own terminal is not in the way"
        );
        h.m.tick(h.m.now_ms + 16.);
        assert_eq!(
            h.m.card(&term).unwrap().rect,
            h.m.card(&cover).unwrap().rect
        );
        let mut back = to;
        back.y += 3000.;
        h.m.card_mut(&term).unwrap().rect = back;
        h.m.tick(h.m.now_ms + 16.);
        assert_eq!(h.m.card(&cover).unwrap().rect, back);
    }

    // No terminal to cover (run outside a card, or from an editor): an
    // ordinary card, answered at once.
    #[test]
    fn edit_without_a_terminal_opens_a_card_and_answers_now() {
        let mut h = Harness::new();
        let reply = edit_from(&mut h, None, "/tmp/x.txt");
        assert!(reply.ok && !h.m.reply_deferred);
        assert!(h.m.covers.is_empty());
        assert_eq!(h.focused().kind, CardKind::Editor);
        assert_ne!(h.focused().rect, h.m.cards[0].rect);
    }

    // A Claude card keeps its session's name across a relaunch, with no
    // hook arriving to say an agent is there: the saved session id is the
    // evidence and the saved title the name. A shell's title never is.
    #[test]
    fn a_claude_card_keeps_its_name_across_a_relaunch() {
        let mut h = Harness::new();
        h.run("card.new.terminal");
        h.m.cards[0].agent_session = Some("c0ffee".into());
        h.m.cards[0].osc_title = Some("fix the tab dots".into());
        h.m.cards[1].osc_title = Some("zsh: ~/Code".into());
        let text = h.m.save_text().expect("saveable");
        let mut again = Model::new();
        again.home = "/Users/me".into();
        again.load_layout(Some(&text));
        assert!(again
            .label_of(&again.cards[0].clone())
            .contains("fix the tab dots"));
        assert!(!again.label_of(&again.cards[1].clone()).contains("zsh"));
    }

    #[test]
    fn the_layout_round_trips_through_save_and_load() {
        let mut h = Harness::new();
        h.run("card.new.terminal");
        h.run("card.rename");
        let (pending, text) = h.m.prompt.settle(Some("deploy")).unwrap();
        h.m.answer(pending, text, |_| true);
        let text = h.m.save_text().expect("saveable");
        let mut again = Model::new();
        again.view_size = Size { w: 1600., h: 1000. };
        again.load_layout(Some(&text));
        assert_eq!(again.cards.len(), 2);
        assert_eq!(again.cards[1].title, "deploy");
        assert_eq!(again.workspaces, h.m.workspaces);
        assert_eq!(again.selection.focused_id, h.m.selection.focused_id);
        assert!(again.loaded && !again.read_only);
        assert_eq!(again.save_text().unwrap(), text);
        // Numbers come back as they were, and the next card takes the
        // lowest free one; a file with none (before the field) gets the
        // lowest free ones in file order.
        assert_eq!(
            again.cards.iter().map(|c| c.number).collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(again.take_number(), 3);
        let mixed = text.replacen("\"number\": 1", "\"number\": 9", 1).replacen(
            "\"number\": 2",
            "\"nope\": 2",
            1,
        );
        let mut old = Model::new();
        old.view_size = Size { w: 1600., h: 1000. };
        old.load_layout(Some(&mixed));
        assert_eq!(
            old.cards.iter().map(|c| c.number).collect::<Vec<_>>(),
            [9, 1]
        );
        assert_eq!(old.take_number(), 2);
    }

    #[test]
    fn nothing_is_saved_before_loading_or_over_a_newer_file() {
        let mut m = Model::new();
        assert_eq!(m.save_text(), None);
        m.load_layout(Some(r#"{"version": 99, "cards": []}"#));
        assert!(m.read_only);
        assert_eq!(m.save_text(), None);
        assert!(m.notice.is_some());
    }

    #[test]
    fn ift_lists_names_and_groups() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        let req = |cmd: &str, args: &[&str], card: Option<&str>| crate::cli::CliRequest {
            id: 1,
            cmd: cmd.into(),
            args: args.iter().map(|s| s.to_string()).collect(),
            card_id: card.map(String::from),
        };
        let ls = h.m.run_ift(&req("ls", &[], None), &[]);
        assert!(ls.ok);
        assert!(ls.text.starts_with(&format!("{id}\t-\t~\tnone\t-")));
        assert!(!h.m.run_ift(&req("name", &["x"], None), &[]).ok);
        assert!(
            h.m.run_ift(&req("name", &["deploy", "box"], Some(&id)), &[])
                .ok
        );
        assert_eq!(h.focused().title, "deploy box");
        let g = h.m.run_ift(&req("group", &["api"], Some(&id)), &[]);
        assert!(g.ok);
        assert_eq!(h.m.groups[0].name, "api");
        // Joining the same name joins, never duplicates.
        h.run("card.new.ungrouped");
        let other = h.focused().id.clone();
        let g2 = h.m.run_ift(&req("group", &["api"], Some(&other)), &[]);
        assert_eq!(g2.text, g.text);
        assert_eq!(h.m.groups.len(), 1);
        assert!(!h.m.run_ift(&req("nope", &[], None), &[]).ok);
    }

    // Hook reports are authoritative; a missed Stop is caught by the sweep.
    #[test]
    fn hooks_set_agent_state_and_the_sweep_catches_a_missed_stop() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        let report = |event: &str| crate::hooks::HookReport {
            card_id: id.clone(),
            event: event.into(),
            tool: None,
            transcript: Some("/s/x.jsonl".into()),
            session: Some("sess-1".into()),
            agent: None,
            headless: false,
        };
        h.m.apply_hook(&report("PreToolUse"));
        assert_eq!(h.focused().agent, crate::agent_state::AgentState::Working);
        assert_eq!(h.focused().transcript_path.as_deref(), Some("/s/x.jsonl"));
        // The session id is kept for `claude --resume` after a reboot, and
        // its arrival is a layout change so it reaches the save file.
        assert_eq!(h.focused().agent_session.as_deref(), Some("sess-1"));
        assert!(h.m.dirty_layout);
        h.m.apply_hook(&report("Notification"));
        assert_eq!(h.focused().agent, crate::agent_state::AgentState::Waiting);
        assert_eq!(h.focused().notified_at, h.m.now_ms);
        h.m.apply_hook(&report("UserPromptSubmit"));
        // Silence short of the window leaves it working: an agent thinking
        // for a minute is not a crashed one.
        h.m.tick(h.m.now_ms + crate::agent_state::STALE_MS - 1_000.);
        h.m.sweep_stale();
        assert_eq!(h.focused().agent, crate::agent_state::AgentState::Working);
        h.m.tick(h.m.now_ms + 2_000.);
        h.m.sweep_stale();
        assert_eq!(h.focused().agent, crate::agent_state::AgentState::None);
    }

    // T3 Code's terminal client (2026-12-30) reports as `t3cli` through the
    // same hook binary, with no transcript. Every event it sends colours the
    // card as Claude's would, its session makes the card an agent's (so its
    // terminal title is the label and is saved), and a lost session offers
    // `t3cli --resume`. The phone push reads `card.agent`, so it follows.
    #[test]
    fn a_t3cli_card_is_an_agent_card_like_claudes() {
        use crate::agent_state::{AgentState as S, T3CLI};
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        let report = |event: &str| crate::hooks::HookReport {
            card_id: id.clone(),
            event: event.into(),
            tool: None,
            transcript: None,
            session: Some("3f2b9c1e-0000-4000-8000-000000000001".into()),
            agent: Some(T3CLI.into()),
            headless: false,
        };
        for (event, state) in [
            ("SessionStart", S::None),
            ("UserPromptSubmit", S::Working),
            ("PreToolUse", S::Working),
            ("PermissionRequest", S::Waiting),
            ("PostToolUse", S::Working),
            ("Stop", S::Done),
            ("UserPromptSubmit", S::Working),
            ("StopFailure", S::Failed),
        ] {
            h.m.apply_hook(&report(event));
            assert_eq!(h.focused().agent, state, "after {event}");
        }
        let card = h.focused().clone();
        assert_eq!(card.agent_kind.as_deref(), Some(T3CLI));
        assert!(card.runs_agent());
        let mut titled = card.clone();
        titled.osc_title = Some("fix the login flow".into());
        assert_eq!(h.m.label_of(&titled), "fix the login flow");
        assert_eq!(
            crate::agent_state::resume_command(
                card.agent_kind.as_deref(),
                card.agent_session.as_deref().unwrap()
            )
            .as_deref(),
            Some("t3cli --resume 3f2b9c1e-0000-4000-8000-000000000001")
        );
    }

    // A hook script's background `claude -p` hands its events the card's id
    // (#854): they leave the card's agent, its colour and the session
    // `claude --resume` takes alone. Once the agent's session has ended, a
    // `claude -p` colours the card as any agent does.
    #[test]
    fn a_headless_claude_beside_the_cards_agent_is_ignored() {
        use crate::agent_state::AgentState;
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        let report = |event: &str, session: &str, headless: bool| crate::hooks::HookReport {
            card_id: id.clone(),
            event: event.into(),
            tool: None,
            transcript: Some(format!("/s/{session}.jsonl")),
            session: Some(session.into()),
            agent: None,
            headless,
        };
        h.m.apply_hook(&report("SessionStart", "agent", false));
        h.m.apply_hook(&report("UserPromptSubmit", "agent", false));
        for event in ["SessionStart", "UserPromptSubmit", "Stop", "SessionEnd"] {
            h.m.apply_hook(&report(event, "titler", true));
        }
        assert_eq!(h.focused().agent, AgentState::Working);
        assert_eq!(h.focused().agent_session.as_deref(), Some("agent"));
        assert_eq!(
            h.focused().transcript_path.as_deref(),
            Some("/s/agent.jsonl")
        );
        h.m.apply_hook(&report("Stop", "agent", false));
        h.m.apply_hook(&report("SessionEnd", "agent", false));
        h.m.apply_hook(&report("UserPromptSubmit", "script", true));
        assert_eq!(h.focused().agent, AgentState::Working);
        assert_eq!(h.focused().agent_session.as_deref(), Some("script"));
    }

    // Four cards dragged all over the canvas come back as a 2x2 in the
    // order you read them, sizes kept, and Cmd+Z scatters them again.
    #[test]
    fn tidy_selection_moves_only_the_selected_cards_and_undoes() {
        let mut h = Harness::new();
        for _ in 0..4 {
            h.run("card.new.terminal");
        }
        let ids: Vec<String> = h.m.cards.iter().map(|c| c.id.clone()).collect();
        let at = [
            (9000., 9000.),
            (30000., 2000.),
            (2000., 30000.),
            (20000., 20000.),
            (40000., 40000.),
        ];
        for (id, (x, y)) in ids.iter().zip(at) {
            let c = h.m.card_mut(id).unwrap();
            c.rect.x = x;
            c.rect.y = y;
        }
        // Three cards selected; the other two are not.
        h.m.set_focus(Some(&ids[0]));
        h.m.selection.extra = vec![ids[1].clone(), ids[2].clone()];
        let before: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        h.run("canvas.tidy");
        let after: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        // The cards that were not selected did not move.
        assert_eq!(after[3], before[3]);
        assert_eq!(after[4], before[4]);
        // The selected ones keep their sizes and now sit close together,
        // the block starting by the selection's own top-left corner (the
        // top-left of the three, 2000 across and 2000 down from it at most
        // one lattice step away), not at the workspace's origin.
        assert!(after[..3]
            .iter()
            .zip(&before[..3])
            .all(|(a, b)| (a.w, a.h) == (b.w, b.h)));
        let (left, top) = (
            after[..3].iter().map(|r| r.x).fold(f64::MAX, f64::min),
            after[..3].iter().map(|r| r.y).fold(f64::MAX, f64::min),
        );
        let step = after[0].w + crate::cards::GUTTER;
        assert!((left - 2000.).abs() <= step, "left {left}");
        assert!(
            (top - 2000.).abs() <= after[0].h + crate::cards::GUTTER,
            "top {top}"
        );
        assert!(none_overlap(&h));
        h.run("layout.undo");
        let back: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        assert_eq!(back, before);
    }

    // A card that is not selected sits where the block would go: the block
    // keeps clear of it, and it stays where it was.
    #[test]
    fn tidy_selection_keeps_clear_of_a_card_that_is_not_selected() {
        let mut h = Harness::new();
        for _ in 0..2 {
            h.run("card.new.terminal");
        }
        let ids: Vec<String> = h.m.cards.iter().map(|c| c.id.clone()).collect();
        for (id, (x, y)) in ids
            .iter()
            .zip([(9000., 9000.), (30000., 22000.), (11000., 9000.)])
        {
            let c = h.m.card_mut(id).unwrap();
            c.rect.x = x;
            c.rect.y = y;
        }
        let w = rect_of(&h, &ids[0]).w;
        // Right where the second selected card would go: beside the first.
        h.m.card_mut(&ids[2]).unwrap().rect.x = 9000. + w + crate::cards::GUTTER;
        let blocker = rect_of(&h, &ids[2]);
        h.m.set_focus(Some(&ids[0]));
        h.m.selection.extra = vec![ids[1].clone()];
        h.run("canvas.tidy");
        assert_eq!(rect_of(&h, &ids[2]), blocker, "it did not move");
        assert!(none_overlap(&h), "and nothing lands on it");
    }

    #[test]
    fn tidy_with_one_card_selected_tidies_the_whole_workspace() {
        let mut h = Harness::new();
        for _ in 0..3 {
            h.run("card.new.terminal");
        }
        let ids: Vec<String> = h.m.cards.iter().map(|c| c.id.clone()).collect();
        for (id, (x, y)) in ids.iter().zip([(9000., 40.), (25., 5000.), (4000., 4000.)]) {
            let c = h.m.card_mut(id).unwrap();
            c.rect.x = x;
            c.rect.y = y;
        }
        let before: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        h.m.set_focus(Some(&ids[0]));
        h.run("canvas.tidy");
        let after: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        assert!(
            after.iter().zip(&before).filter(|(a, b)| a != b).count() > 1,
            "not just the focused card moved"
        );
        assert!(none_overlap(&h));
    }

    // Only one of a group's two cards is selected: it is tidied as a loose
    // card and the other member stays where it is.
    #[test]
    fn tidy_selection_treats_a_part_of_a_group_as_loose_cards() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        h.m.focus_extended(&b, vec![a.clone()]);
        h.run("group.new");
        let (pending, text) = h.m.prompt.settle(Some("api")).unwrap();
        h.m.answer(pending, text, |_| true);
        h.run("card.new.terminal");
        let c = h.focused().id.clone();
        h.m.card_mut(&c).unwrap().rect.x = 40000.;
        h.m.card_mut(&c).unwrap().rect.y = 40000.;
        let b_before = rect_of(&h, &b);
        // `a` (in the group) and `c` (loose) selected; `b` is not.
        h.m.set_focus(Some(&a));
        h.m.selection.extra = vec![c.clone()];
        h.run("canvas.tidy");
        assert_eq!(rect_of(&h, &b), b_before, "the other group member stayed");
        assert!(none_overlap(&h));
    }

    #[test]
    fn scatter_moves_the_cards_keeps_their_sizes_and_undoes() {
        let mut h = Harness::new();
        for _ in 0..5 {
            h.run("card.new.terminal");
        }
        let ids: Vec<String> = h.m.cards.iter().map(|c| c.id.clone()).collect();
        let before: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        h.run("canvas.scatter");
        let after: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        assert_ne!(after, before);
        assert!(after
            .iter()
            .zip(&before)
            .all(|(a, b)| (a.w, a.h) == (b.w, b.h)));
        h.run("layout.undo");
        let back: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        assert_eq!(back, before);
    }

    // Typing with several terminals selected reaches all of them; a card that
    // cannot take a key is left out, and an editor in front shares nothing.
    #[test]
    fn typing_goes_along_to_the_other_selected_terminals() {
        let mut h = Harness::new();
        for _ in 0..4 {
            h.run("card.new.terminal");
        }
        let ids: Vec<String> = h.m.cards.iter().map(|c| c.id.clone()).collect();
        h.m.set_focus(Some(&ids[0]));
        assert!(h.m.typing_along().is_empty(), "one card: nobody else");
        h.m.selection.extra = ids[1..4].to_vec();
        assert_eq!(h.m.typing_along(), ids[1..4], "not the unselected fifth");
        h.m.card_mut(&ids[1]).unwrap().masked = true;
        h.m.card_mut(&ids[2]).unwrap().displaced = true;
        assert_eq!(h.m.typing_along(), [ids[3].clone()]);
        h.m.card_mut(&ids[3]).unwrap().kind = CardKind::Editor;
        assert!(h.m.typing_along().is_empty(), "an editor is not typed into");
        h.m.card_mut(&ids[1]).unwrap().masked = false;
        h.m.set_focus(Some(&ids[3]));
        h.m.selection.extra = ids[..2].to_vec();
        assert!(h.m.typing_along().is_empty(), "nor does it share its text");
    }

    // Shift+drag on bare canvas makes a terminal card in the drawn rectangle,
    // on the grid and at least the smallest card; over a card it makes none.
    #[test]
    fn a_drawn_rectangle_becomes_a_terminal_card_unless_it_covers_one() {
        let mut h = Harness::new();
        let first = h.focused().rect;
        let before = h.m.cards.len();
        let far = Rect {
            x: first.x + first.w + 5003.,
            y: first.y + 7.,
            w: 903.,
            h: 611.,
        };
        assert!(h.m.new_terminal_in(far));
        assert_eq!(h.m.cards.len(), before + 1);
        let made = h.focused().clone();
        assert_eq!(made.kind, CardKind::Terminal);
        assert_eq!(
            made.rect,
            crate::grid::snap_rect(far),
            "snapped to the grid"
        );
        // A tiny rectangle grows to the smallest card.
        let tiny = Rect {
            x: far.x,
            y: far.y + 5000.,
            w: 10.,
            h: 10.,
        };
        assert!(h.m.new_terminal_in(tiny));
        let r = h.focused().rect;
        assert_eq!(
            (r.w, r.h),
            (crate::resize::MIN_CARD_W, crate::resize::MIN_CARD_H)
        );
        // Over the first card: nothing, and a notice.
        let n = h.m.cards.len();
        h.m.notice = None;
        assert!(!h.m.new_terminal_in(first));
        assert_eq!(h.m.cards.len(), n);
        assert!(h
            .m
            .notice
            .as_deref()
            .is_some_and(|t| t.contains("covers a card")));
        assert!(none_overlap(&h));
    }

    // Two clusters on one workspace, one moved far away: Cmd+T puts the new
    // card in the cluster of the card it was pressed on, not in a hole of
    // the whole canvas (Ekin, 2026-12-07).
    #[test]
    fn a_new_card_joins_the_focused_cards_cluster() {
        let mut h = Harness::new();
        for _ in 0..3 {
            h.run("card.new.terminal");
        }
        let ids: Vec<String> = h.m.cards.iter().map(|c| c.id.clone()).collect();
        let w = rect_of(&h, &ids[0]).w;
        let gap = h.m.gap();
        // ids[0] stays at the corner, a cluster of one; ids[1] and ids[2]
        // form a cluster far away, off the canvas lattice.
        for (id, x) in [(&ids[1], 40003.), (&ids[2], 40003. + w + gap)] {
            let c = h.m.card_mut(id).unwrap();
            c.rect.x = x;
            c.rect.y = 30007.;
        }
        for (focus, far) in [(&ids[2], true), (&ids[0], false)] {
            h.m.set_focus(Some(focus));
            h.run("card.new.terminal");
            let new = h.focused().id.clone();
            let rects: Vec<_> = h.m.here().iter().map(|c| c.rect).collect();
            let at = h.m.here().iter().position(|c| c.id == new).unwrap();
            let of = h.m.here().iter().position(|c| &c.id == focus).unwrap();
            assert!(
                crate::layout::cluster_of(&rects, at, gap).contains(&of),
                "the new card is in the focused card's cluster (far: {far})"
            );
            assert_eq!(rect_of(&h, &new).x >= 40003., far);
            assert!(none_overlap(&h));
        }
    }

    #[test]
    fn tidy_puts_scattered_cards_back_into_the_block() {
        let mut h = Harness::new();
        for _ in 0..3 {
            h.run("card.new.terminal");
        }
        let scattered = [(9000., 40.), (25., 5000.), (4000., 4000.), (25., 25.)];
        for (c, (x, y)) in h.m.cards.iter_mut().zip(scattered) {
            c.rect.x = x;
            c.rect.y = y;
        }
        let before: Vec<_> = h.m.cards.iter().map(|c| c.rect).collect();
        let effects = h.run("canvas.tidy");
        assert!(
            effects.iter().any(|e| matches!(e, Effect::MarkSwap(_))),
            "glides"
        );
        let r: Vec<_> = h.m.cards.iter().map(|c| c.rect).collect();
        let (w, g) = (r[0].w, crate::cards::GUTTER);
        // Reading order was card 3 (top-left), 0, 2, 1, on the placement
        // grid (anchored at the half cell), not wherever card 3 happened to be.
        let o = crate::grid::HALF_CELL;
        assert_eq!((r[3].x, r[3].y), (o, o));
        assert_eq!((r[0].x, r[0].y), (o + w + g, o));
        assert_eq!((r[2].x, r[2].y), (o, o + r[0].h + g));
        assert_eq!((r[1].x, r[1].y), (o + w + g, o + r[0].h + g));
        assert!(r.iter().zip(&before).all(|(a, b)| (a.w, a.h) == (b.w, b.h)));
        h.run("layout.undo");
        let back: Vec<_> = h.m.cards.iter().map(|c| c.rect).collect();
        assert_eq!(back, before);
    }

    // Clearing a card's state greys its ring and dot until it has something
    // new to say; a card with nothing to say stays as it is.
    #[test]
    fn a_cards_state_colour_can_be_cleared_by_hand() {
        use crate::agent_state::AgentState::*;
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.m.card_mut(&id).unwrap().agent = Failed;
        let effects = h.run("card.clearState");
        assert_eq!(h.focused().agent, None);
        assert!(effects.iter().any(|e| matches!(e, Effect::AgentLog(_))));
        let effects = h.run("card.clearState");
        assert!(
            !effects.iter().any(|e| matches!(e, Effect::AgentLog(_))),
            "nothing to log"
        );
    }

    // A shell command that runs long colours its card from the marks in
    // its output: working after five seconds, done when it ends well, and
    // a quiet build is not taken for a crashed agent by the sweep. A
    // replay of the same bytes changes nothing.
    #[test]
    fn a_long_shell_command_colours_its_card() {
        use crate::agent_state::AgentState::*;
        use crate::backend::{PaneEvent, PaneId};
        let mut h = Harness::new();
        let pane: PaneId = 7;
        h.m.cards[0].pane_id = Some(pane);
        let out = |b: &[u8]| PaneEvent::Output(b.to_vec());
        let t0 = h.m.now_ms;
        h.m.apply_pane_event(pane, &out(b"cargo build\r\n\x1b]133;C\x07"));
        h.m.tick(t0 + 1_000.);
        assert_eq!(h.focused().agent, None);
        h.m.tick(t0 + crate::program_state::LONG_MS);
        assert_eq!(h.focused().agent, Working);
        h.m.tick(t0 + crate::agent_state::STALE_MS * 2.);
        h.m.sweep_stale();
        assert_eq!(
            h.focused().agent,
            Working,
            "ten silent minutes is still a build"
        );
        h.m.apply_pane_event(pane, &out(b"\x1b]133;D;0\x07"));
        assert_eq!(h.focused().agent, Done);
        // Every mark reaches agent.log, the end with how long it ran.
        let logged: Vec<String> =
            h.m.take_effects()
                .into_iter()
                .filter_map(|e| match e {
                    Effect::AgentLog(l) => Some(l),
                    _ => Option::None,
                })
                .collect();
        assert!(
            logged
                .iter()
                .any(|l| l.contains("[shell] CommandEnd(Some(0)) after 600.0s working -> done")),
            "{logged:?}"
        );
        h.m.apply_pane_event(pane, &PaneEvent::Replay(b"\x1b]133;C\x07".to_vec()));
        assert_eq!(h.focused().agent, Done, "a replay is old news");
        h.m.apply_pane_event(pane, &out(b"\x1b]133;C\x07"));
        assert_eq!(h.focused().agent, None, "the next command clears it");
    }

    // A long command in a card that once ran Claude Code: the saved session
    // stays on the card, but the command owns the Working, so the tab keeps
    // the program's icon. A hook during the command hands it back.
    #[test]
    fn a_long_command_in_a_former_agent_card_is_owned_by_the_command() {
        use crate::agent_state::AgentState::*;
        use crate::backend::{PaneEvent, PaneId};
        let mut h = Harness::new();
        let pane: PaneId = 7;
        h.m.cards[0].pane_id = Some(pane);
        h.m.cards[0].agent_session = Some("c0ffee".into());
        let id = h.m.cards[0].id.clone();
        let t0 = h.m.now_ms;
        h.m.apply_pane_event(pane, &PaneEvent::Output(b"\x1b]133;C\x07".to_vec()));
        h.m.tick(t0 + crate::program_state::LONG_MS);
        assert_eq!(h.focused().agent, Working);
        assert!(h.m.program_owns_state(&id));
        h.m.programs.get_mut(&id).unwrap().1.hook();
        assert!(!h.m.program_owns_state(&id), "the hooks own it now");
    }

    // A shell's OSC 7 sets the card's directory (the only way on Windows);
    // a shell on another machine, over ssh, does not.
    #[test]
    fn a_shells_directory_report_moves_the_card_and_a_remote_one_does_not() {
        use crate::backend::{PaneEvent, PaneId};
        let mut h = Harness::new();
        let pane: PaneId = 8;
        h.m.cards[0].pane_id = Some(pane);
        h.m.cards[0].cwd = "/start".into();
        h.m.dirty_layout = false;
        h.m.apply_pane_event(
            pane,
            &PaneEvent::Output(b"\x1b]7;file:///work/my%20app\x07".to_vec()),
        );
        assert_eq!(h.focused().cwd, "/work/my app");
        assert!(h.m.dirty_layout, "the directory is saved");
        h.m.apply_pane_event(
            pane,
            &PaneEvent::Output(b"\x1b]7;file://some-other-server.example/srv\x07".to_vec()),
        );
        assert_eq!(
            h.focused().cwd,
            "/work/my app",
            "that path is not on this machine"
        );
        let log = h.m.take_effects();
        assert!(
            !log.iter()
                .any(|e| matches!(e, Effect::AgentLog(l) if l.contains("Cwd"))),
            "a prompt's report is not an agent log line"
        );
    }

    // The keymap dispatches through the editor and browser exceptions.
    #[test]
    fn chords_dispatch_through_the_keymap_with_the_editor_and_browser_exceptions() {
        let mut h = Harness::new();
        assert!(handle_chord(&mut h.m, &h.r, "cmd+t"));
        assert_eq!(h.m.cards.len(), 2);
        assert!(!handle_chord(&mut h.m, &h.r, "cmd+alt+shift+z"), "unbound");
        // An editor you are IN keeps Cmd+F; one you only arrowed to gets
        // its search from the app. A terminal opens the find bar; Cmd+J
        // letters the cards.
        h.m.take_effects();
        let id = h.focused().id.clone();
        h.m.card_mut(&id).unwrap().kind = CardKind::Editor;
        h.m.card_mut(&id).unwrap().locked = true;
        assert!(!handle_chord(&mut h.m, &h.r, "cmd+f"));
        h.m.card_mut(&id).unwrap().locked = false;
        assert!(handle_chord(&mut h.m, &h.r, "cmd+f"));
        assert!(h.m.take_effects().iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::Find,
                ..
            }
        )));
        h.m.card_mut(&id).unwrap().kind = CardKind::Terminal;
        assert!(handle_chord(&mut h.m, &h.r, "cmd+f"));
        assert!(h.m.find.open && h.m.find.card_id.as_deref() == Some(id.as_str()));
        h.m.close_find();
        assert!(handle_chord(&mut h.m, &h.r, "cmd+j"));
        assert!(!h.m.selection.hints.is_empty());
        h.m.selection.hints.clear();
        assert!(handle_chord(&mut h.m, &h.r, "cmd+e"));
        assert!(h
            .m
            .take_effects()
            .contains(&Effect::FindSelection(id.clone())));
        // A browser takes the zoom chords for the page.
        h.m.card_mut(&id).unwrap().kind = CardKind::Browser;
        h.m.card_mut(&id).unwrap().url = Some("https://x".into());
        assert!(handle_chord(&mut h.m, &h.r, "cmd+="));
        assert!((h.focused().zoom.unwrap() - 1.1).abs() < 1e-9);
        assert!(h
            .m
            .take_effects()
            .iter()
            .all(|e| !matches!(e, Effect::AnimateZoom { .. })));
    }

    // A locked editor card's Cmd+T is a tab, its Cmd+W the tab; unlocked,
    // both are the app's. Cmd+F is the editor's while locked, and Ctrl+1
    // the workspace's.
    #[test]
    fn a_locked_editor_card_gets_tab_chords_an_unlocked_one_does_not() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.m.card_mut(&id).unwrap().kind = CardKind::Editor;
        h.m.card_mut(&id).unwrap().path = Some("/h/a.rs".into());
        assert!(handle_chord(&mut h.m, &h.r, "cmd+t"));
        assert_eq!(h.m.cards.len(), 2, "unlocked: a new card");
        h.m.set_focus(Some(&id));
        h.m.card_mut(&id).unwrap().locked = true;
        assert!(handle_chord(&mut h.m, &h.r, "cmd+t"));
        assert_eq!(h.m.cards.len(), 2, "locked: no new card");
        assert_eq!(h.m.card(&id).unwrap().tabs.len(), 2, "a new tab instead");
        assert!(handle_chord(&mut h.m, &h.r, "cmd+w"));
        assert_eq!(
            h.m.card(&id).unwrap().tabs.len(),
            1,
            "the tab closed, the card stays"
        );
        assert_eq!(h.m.cards.len(), 2);
        assert!(
            !handle_chord(&mut h.m, &h.r, "cmd+f"),
            "find is the editor's"
        );
        assert!(
            handle_chord(&mut h.m, &h.r, "ctrl+1"),
            "workspaces switch through a lock"
        );
    }

    // Cmd+L is the omnibox on a locked BROWSER card but not on a locked
    // EDITOR one: there it is the editor's "select the line" (Batch 1,
    // 2026-09-24), so it must fall through to the body rather than open
    // the address bar. Ctrl+G is `editor.goToLine`, a command (it opens
    // the model's prompt), unlike the line, bracket and selection chords,
    // which are pure body key handling and need no entry here at all.
    #[test]
    fn a_locked_editor_does_not_carve_out_cmd_l_but_does_bind_ctrl_g() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.m.card_mut(&id).unwrap().kind = CardKind::Editor;
        h.m.card_mut(&id).unwrap().path = Some("/h/a.rs".into());
        h.m.card_mut(&id).unwrap().locked = true;
        assert!(
            !handle_chord(&mut h.m, &h.r, "cmd+l"),
            "falls to the body instead of opening the omnibox"
        );
        assert!(!h.m.omni.open);
        assert!(handle_chord(&mut h.m, &h.r, "ctrl+g"));
        assert!(h.m.prompt.is_open());
    }

    // A card dropped over another goes back where it was: nothing may end
    // up behind anything.
    #[test]
    fn a_drag_that_ends_on_another_card_is_put_back() {
        let mut h = Harness::new();
        let a = h.focused().id.clone();
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        let (ra, rb) = (h.m.card(&a).unwrap().rect, h.m.card(&b).unwrap().rect);
        h.m.card_mut(&b).unwrap().rect = ra;
        assert!(h.m.gesture_overlaps(std::slice::from_ref(&b)));
        assert!(!h
            .m
            .end_gesture(std::slice::from_ref(&b), &[(b.clone(), rb)]));
        assert_eq!(h.m.card(&b).unwrap().rect, rb);
        assert_eq!(h.m.notice.as_deref(), Some("cards cannot overlap"));
        // Clear ground, and an off-grid rect, snap and stand.
        h.m.card_mut(&b).unwrap().rect = crate::grid::Rect {
            x: rb.x + 3000.3,
            y: rb.y,
            w: rb.w,
            h: rb.h,
        };
        assert!(h
            .m
            .end_gesture(std::slice::from_ref(&b), &[(b.clone(), rb)]));
        assert_eq!(
            h.m.card(&b).unwrap().rect,
            crate::grid::snap_rect(crate::grid::Rect {
                x: rb.x + 3000.3,
                ..rb
            })
        );
    }

    // A notice says why a command declined, and expires.
    #[test]
    fn a_refused_command_leaves_a_notice_that_expires() {
        let mut h = Harness::new();
        h.run("card.transcript");
        assert_eq!(
            h.m.notice.as_deref(),
            Some("no agent transcript for this card yet")
        );
        h.m.tick(h.m.now_ms + NOTICE_MS - 1.);
        assert!(h.m.notice.is_some());
        h.m.tick(h.m.now_ms + 1.);
        assert!(h.m.notice.is_none());
    }

    // A long notice gets time to be read, and a quick follow-up does not wipe
    // the line before it could be (#384).
    #[test]
    fn a_long_notice_stays_longer_and_a_quick_one_waits_its_turn() {
        use crate::model::{notice_duration_ms, NOTICE_MIN_SHOW_MS};
        assert_eq!(notice_duration_ms("copied"), NOTICE_MS);
        let long = "infiniterm 0.5.12 (884) is ready: restart to install (Cmd+Ctrl+Shift+R)";
        assert!(notice_duration_ms(long) > NOTICE_MS);
        assert_eq!(notice_duration_ms(&"x".repeat(1000)), 12000.);

        let mut h = Harness::new();
        let t0 = h.m.now_ms;
        h.m.tick(t0);
        h.m.notify("checking for updates…");
        h.m.tick(t0 + 100.);
        h.m.notify_after_read("infiniterm is up to date");
        assert_eq!(h.m.notice.as_deref(), Some("checking for updates…"));
        h.m.tick(t0 + NOTICE_MIN_SHOW_MS - 1.);
        assert_eq!(h.m.notice.as_deref(), Some("checking for updates…"));
        assert!(!h.m.notice_expired(t0 + NOTICE_MIN_SHOW_MS - 1.));
        assert!(h.m.notice_expired(t0 + NOTICE_MIN_SHOW_MS));
        h.m.tick(t0 + NOTICE_MIN_SHOW_MS);
        assert_eq!(h.m.notice.as_deref(), Some("infiniterm is up to date"));
        // A plain notice is never held back: a refusal shows at once.
        h.m.notify("nowhere to go");
        assert_eq!(h.m.notice.as_deref(), Some("nowhere to go"));
    }

    // "move card" in the palette, Enter, then the workspace: the card goes
    // there, into a free slot (never onto the card already there), you stay
    // where you were, and going there lands on it.
    #[test]
    fn a_card_moves_to_another_workspace_and_you_stay() {
        let mut h = Harness::new();
        let here = h.m.active_workspace.clone().unwrap();
        let kept = h.focused().id.clone();
        h.run("card.new.terminal");
        let mover = h.focused().id.clone();
        let there = h.m.add_workspace(Some("Acme"));
        let resident = h.m.add_card(
            "/Users/me",
            NewCard {
                workspace_id: Some(there.clone()),
                ..Default::default()
            },
        );
        h.m.set_focus(Some(&mover));
        h.run("card.moveToWorkspace");
        assert_eq!(h.m.palette.source, Some(Source::MoveTo));
        let rows = h.m.palette_items(Source::MoveTo, &[]);
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Acme", "New workspace"], "not the one you are on");
        assert_eq!(rows[0].hint.as_deref(), Some("1 card"));
        h.m.palette_run(Source::MoveTo, &there);
        let moved = h.m.card(&mover).unwrap().clone();
        assert_eq!(moved.workspace_id, there);
        let r = h.m.card(&resident).unwrap().rect;
        assert!(!crate::layout::rects_overlap(moved.rect, r), "a free slot");
        assert_eq!(
            h.m.active_workspace.as_deref(),
            Some(here.as_str()),
            "you stay"
        );
        assert_eq!(h.focused().id, kept);
        assert_eq!(
            h.m.notice.as_deref(),
            Some(format!("moved #{} to Acme", moved.number).as_str())
        );
        let ws = h.m.workspaces.iter().find(|w| w.id == there).unwrap();
        assert_eq!(
            ws.focused.as_deref(),
            Some(mover.as_str()),
            "lands on it there"
        );
    }

    // #667: dropping a dragged card on a workspace tab is the palette's move,
    // not a second path: the same destination rect, the same notice, the
    // source card back where the drag began, and you stay where you are.
    #[test]
    fn a_card_dropped_on_a_tab_goes_where_the_palette_move_puts_it() {
        // The palette's way, for the reference rects.
        let mut p = Harness::new();
        p.run("card.new.terminal");
        let pm = p.focused().id.clone();
        let p_there = p.m.add_workspace(Some("Acme"));
        p.m.set_focus(Some(&pm));
        p.m.palette_run(Source::MoveTo, &p_there);
        let via_palette = p.m.card(&pm).unwrap().rect;

        let mut h = Harness::new();
        let here = h.m.active_workspace.clone().unwrap();
        h.run("card.new.terminal");
        let mover = h.focused().id.clone();
        let start = h.m.card(&mover).unwrap().rect;
        let there = h.m.add_workspace(Some("Acme"));
        h.m.set_focus(Some(&mover));
        // The drag moved the card under the pointer before the drop.
        h.m.card_mut(&mover).unwrap().rect.x += 900.;
        h.m.drop_on_workspace(&mover, &[(mover.clone(), start)], false, &there);
        let moved = h.m.card(&mover).unwrap().clone();
        assert_eq!(moved.workspace_id, there);
        assert_eq!(
            moved.rect, via_palette,
            "the palette's slot, not the drag's"
        );
        assert_eq!(h.m.active_workspace.as_deref(), Some(here.as_str()));
        assert!(h
            .m
            .notice
            .as_deref()
            .is_some_and(|n| n.ends_with("to Acme")));
    }

    #[test]
    fn a_selection_dropped_on_a_tab_moves_every_selected_card_and_a_group_moves_whole() {
        let mut h = Harness::new();
        h.run("card.new.terminal");
        let a = h.focused().id.clone();
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        h.run("card.new.terminal");
        let outsider = h.focused().id.clone();
        let (ra, rb) = (h.m.card(&a).unwrap().rect, h.m.card(&b).unwrap().rect);
        let there = h.m.add_workspace(Some("Acme"));
        // A selection of two: both go, the third stays.
        h.m.focus_extended(&b, vec![a.clone()]);
        h.m.card_mut(&a).unwrap().rect.y += 500.;
        h.m.card_mut(&b).unwrap().rect.y += 500.;
        h.m.drop_on_workspace(&b, &[(a.clone(), ra), (b.clone(), rb)], false, &there);
        assert_eq!(h.m.card(&a).unwrap().workspace_id, there);
        assert_eq!(h.m.card(&b).unwrap().workspace_id, there);
        assert_ne!(h.m.card(&outsider).unwrap().workspace_id, there);

        // A group: dropped by one card, the whole group goes.
        let mut g = Harness::new();
        g.run("card.new.terminal");
        let ga = g.focused().id.clone();
        g.run("card.new.terminal");
        let gb = g.focused().id.clone();
        g.m.focus_extended(&gb, vec![ga.clone()]);
        g.run("group.new");
        let (pending, text) = g.m.prompt.settle(Some("Pair")).unwrap();
        g.m.answer(pending, text, |_| true);
        let (sa, sb) = (g.m.card(&ga).unwrap().rect, g.m.card(&gb).unwrap().rect);
        let there = g.m.add_workspace(Some("Acme"));
        g.m.drop_on_workspace(&ga, &[(ga.clone(), sa), (gb.clone(), sb)], true, &there);
        assert_eq!(g.m.card(&ga).unwrap().workspace_id, there);
        assert_eq!(g.m.card(&gb).unwrap().workspace_id, there);
    }

    // A tab that is not a workspace, or the one you are on, moves nothing and
    // leaves the card where the drag began: the caller never offers the
    // current tab, but a stale id must not lose a card either.
    #[test]
    fn a_drop_on_the_current_workspace_or_an_unknown_one_leaves_the_card_in_place() {
        let mut h = Harness::new();
        let here = h.m.active_workspace.clone().unwrap();
        h.run("card.new.terminal");
        let id = h.focused().id.clone();
        let start = h.m.card(&id).unwrap().rect;
        h.m.card_mut(&id).unwrap().rect.x += 700.;
        h.m.drop_on_workspace(&id, &[(id.clone(), start)], false, &here);
        assert_eq!(h.m.card(&id).unwrap().rect, start);
        assert_eq!(h.m.card(&id).unwrap().workspace_id, here);
        h.m.drop_on_workspace(&id, &[(id.clone(), start)], false, "no-such-workspace");
        assert_eq!(h.m.card(&id).unwrap().workspace_id, here);
    }

    #[test]
    fn a_group_moves_to_another_workspace_with_its_arrangement() {
        let mut h = Harness::new();
        let here = h.m.active_workspace.clone().unwrap();
        h.run("card.new.terminal");
        let a = h.focused().id.clone();
        h.run("card.new.terminal");
        let b = h.focused().id.clone();
        h.run("card.new.terminal");
        let outsider = h.focused().id.clone();
        h.m.focus_extended(&b, vec![a.clone()]);
        h.run("group.new");
        let (pending, text) = h.m.prompt.settle(Some("Pair")).unwrap();
        h.m.answer(pending, text, |_| true);
        let group = h.m.card(&a).unwrap().group_id.clone().unwrap();
        let (ra, rb) = (h.m.card(&a).unwrap().rect, h.m.card(&b).unwrap().rect);
        let there = h.m.add_workspace(Some("Acme"));
        let resident = h.m.add_card(
            "/Users/me",
            NewCard {
                workspace_id: Some(there.clone()),
                ..Default::default()
            },
        );
        h.m.set_focus(Some(&a));
        h.run("group.moveToWorkspace");
        assert_eq!(h.m.palette.source, Some(Source::MoveGroupTo));
        h.m.palette_run(Source::MoveGroupTo, &there);
        let (ma, mb) = (h.m.card(&a).unwrap().clone(), h.m.card(&b).unwrap().clone());
        assert_eq!(
            (ma.workspace_id.as_str(), mb.workspace_id.as_str()),
            (there.as_str(), there.as_str())
        );
        assert_eq!(
            ma.group_id.as_deref(),
            Some(group.as_str()),
            "still grouped"
        );
        assert_eq!(mb.group_id.as_deref(), Some(group.as_str()));
        // The arrangement and the sizes are kept: the same offset between them.
        assert_eq!(
            (mb.rect.x - ma.rect.x, mb.rect.y - ma.rect.y),
            (rb.x - ra.x, rb.y - ra.y)
        );
        assert_eq!((ma.rect.w, ma.rect.h), (ra.w, ra.h));
        // Clear of the card already there, and the group's frame is on the new canvas.
        let r = h.m.card(&resident).unwrap().rect;
        assert!(!crate::layout::rects_overlap(ma.rect, r));
        assert!(!crate::layout::rects_overlap(mb.rect, r));
        assert!(h.m.group_frame(&group, &there).is_some());
        assert_eq!(
            h.m.card(&outsider).unwrap().workspace_id,
            here,
            "others stay"
        );
        assert_eq!(
            h.m.active_workspace.as_deref(),
            Some(here.as_str()),
            "you stay"
        );
        assert_eq!(h.m.notice.as_deref(), Some("moved group \"Pair\" to Acme"));
    }

    #[test]
    fn a_card_outside_any_group_has_no_group_to_move() {
        let mut h = Harness::new();
        h.run("card.new.terminal");
        h.run("group.moveToWorkspace");
        assert_eq!(h.m.palette.source, None);
        assert_eq!(
            h.m.notice.as_deref(),
            Some("the focused card is in no group")
        );
    }

    #[test]
    fn a_card_can_move_to_a_new_workspace() {
        let mut h = Harness::new();
        h.run("card.new.terminal");
        let mover = h.focused().id.clone();
        let before = h.m.workspaces.len();
        h.run("card.moveToWorkspace");
        h.m.palette_run(
            Source::MoveTo,
            super::super::workspaces_cmd::NEW_WORKSPACE_ROW,
        );
        assert_eq!(h.m.workspaces.len(), before + 1);
        let new_ws = h.m.workspaces.last().unwrap().id.clone();
        assert_eq!(h.m.card(&mover).unwrap().workspace_id, new_ws);
    }

    /// A workspace with a grouped terminal and editor and a browser, saved
    /// under "site" (#715): the harness, the saved text, the ids of the
    /// three cards.
    fn saved_site() -> (Harness, String, [String; 3]) {
        saved_site_by(false)
    }

    /// `saved_site`, saved with `cards.savedWorkspaceKeepsAgentSessions` set
    /// to `keep_setting` (#852).
    fn saved_site_by(keep_setting: bool) -> (Harness, String, [String; 3]) {
        let mut h = Harness::new();
        h.m.config.cards.saved_workspace_keeps_agent_sessions = keep_setting;
        let here = h.m.active_workspace.clone().unwrap();
        let term = h.focused().id.clone();
        {
            let c = h.m.card_mut(&term).unwrap();
            c.cwd = "/Users/me/site".into();
            c.session = Some("iftd-1".into());
            c.agent_session = Some("agent-1".into());
        }
        let add = |h: &mut Harness, opts: NewCard| {
            h.m.add_card(
                "/Users/me/site",
                NewCard {
                    workspace_id: Some(here.clone()),
                    ..opts
                },
            )
        };
        let editor = add(
            &mut h,
            NewCard {
                kind: CardKind::Editor,
                path: Some("/Users/me/site/a.rs".into()),
                root: Some("/Users/me/site".into()),
                ..Default::default()
            },
        );
        {
            let c = h.m.card_mut(&editor).unwrap();
            c.tabs = vec!["/Users/me/site/a.rs".into(), "/Users/me/site/b.rs".into()];
            c.active_tab = 1;
        }
        let browser = add(
            &mut h,
            NewCard {
                kind: CardKind::Browser,
                url: Some("http://localhost:3000".into()),
                ..Default::default()
            },
        );
        let group = h.m.add_group("Pair");
        for id in [&term, &editor] {
            h.m.card_mut(id).unwrap().group_id = Some(group.clone());
        }
        h.m.set_focus(Some(&editor));
        h.run("workspace.saveAs");
        let (pending, text) = h.m.prompt.settle(Some(" site ")).unwrap();
        h.m.answer(pending, text, |_| false);
        let text =
            h.m.take_effects()
                .into_iter()
                .find_map(|e| match e {
                    Effect::SaveWorkspaceFile { name, text } if name == "site" => Some(text),
                    _ => None,
                })
                .expect("the file is asked for");
        (h, text, [term, editor, browser])
    }

    #[test]
    fn a_saved_workspace_opens_as_a_new_one_with_its_cards_where_they_were() {
        let (mut h, text, [term, editor, browser]) = saved_site();
        let before = h.m.cards.clone();
        h.m.open_saved_workspace("site", Some(&text));
        let ws = h.m.workspaces.last().unwrap().clone();
        assert_eq!(h.m.workspaces.len(), 2);
        assert_eq!(ws.name, "site");
        assert_eq!(h.m.active_workspace.as_deref(), Some(ws.id.as_str()));
        let opened: Vec<Card> = h.m.cards_on(Some(&ws.id)).into_iter().cloned().collect();
        assert_eq!(opened.len(), 3);
        let twin = |id: &str| {
            let old = h.m.card(id).unwrap();
            opened
                .iter()
                .find(|c| c.kind == old.kind)
                .expect("one of each kind")
        };
        for id in [&term, &editor, &browser] {
            let (old, new) = (h.m.card(id).unwrap(), twin(id));
            assert_ne!(new.id, old.id, "a fresh id");
            assert_eq!(new.rect, old.rect);
            assert_eq!(new.cwd, old.cwd);
            assert_eq!(new.path, old.path);
            assert_eq!(new.root, old.root);
            assert_eq!(new.url, old.url);
            assert_eq!(new.tabs, old.tabs);
            assert_eq!(new.active_tab, old.active_tab);
        }
        // A fresh shell, not the one the snapshot was taken from.
        assert_eq!(twin(&term).session, None);
        assert_eq!(twin(&term).agent_session, None);
        assert!(!twin(&term).offer_resume);
        // The group came along as a group of its own.
        let (old_group, new_group) = (
            h.m.card(&term).unwrap().group_id.clone().unwrap(),
            twin(&term).group_id.clone().unwrap(),
        );
        assert_ne!(new_group, old_group);
        assert_eq!(twin(&editor).group_id.as_ref(), Some(&new_group));
        assert_eq!(twin(&browser).group_id, None);
        assert_eq!(h.m.group(&new_group).unwrap().name, "Pair");
        // The card that was focused when it was saved.
        assert_eq!(h.m.selection.focused_id.as_ref(), Some(&twin(&editor).id));
        // No two cards share a number, and the first workspace is untouched.
        let mut numbers: Vec<u32> = h.m.cards.iter().map(|c| c.number).collect();
        numbers.sort_unstable();
        numbers.dedup();
        assert_eq!(numbers.len(), 6);
        assert_eq!(&h.m.cards[..3], &before[..]);
    }

    // Kept by the setting (#852): the plain save as keeps them, and the
    // opened terminal is still a fresh shell, with the agent session it can
    // resume.
    #[test]
    fn a_workspace_saved_with_its_agents_opens_offering_the_resume() {
        let (mut h, text, [term, ..]) = saved_site_by(true);
        h.m.open_saved_workspace("site", Some(&text));
        let ws = h.m.workspaces.last().unwrap().id.clone();
        let opened =
            h.m.cards_on(Some(&ws))
                .into_iter()
                .find(|c| c.kind == CardKind::Terminal)
                .cloned()
                .unwrap();
        assert_ne!(opened.id, term);
        assert_eq!(opened.session, None);
        assert_eq!(opened.agent_session.as_deref(), Some("agent-1"));
        assert!(opened.offer_resume);
        // A card with no agent offers nothing.
        assert!(h
            .m
            .cards_on(Some(&ws))
            .iter()
            .filter(|c| c.kind != CardKind::Terminal)
            .all(|c| !c.offer_resume && c.agent_session.is_none()));
    }

    #[test]
    fn a_saved_workspace_opened_twice_is_two_workspaces() {
        let (mut h, text, _) = saved_site();
        h.m.open_saved_workspace("site", Some(&text));
        h.m.open_saved_workspace("site", Some(&text));
        assert_eq!(h.m.workspaces.len(), 3);
        assert_eq!(h.m.cards.len(), 9);
        let mut ids: Vec<&str> = h.m.cards.iter().map(|c| c.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 9);
    }

    #[test]
    fn a_saved_workspace_that_is_missing_or_unreadable_opens_nothing() {
        let mut h = Harness::new();
        h.m.open_saved_workspace("gone", None);
        h.m.open_saved_workspace("bad", Some("not json"));
        h.m.open_saved_workspace("newer", Some(r#"{"version":999,"cards":[]}"#));
        assert_eq!(h.m.workspaces.len(), 1);
        assert_eq!(h.m.cards.len(), 1);
    }

    #[test]
    fn the_saved_workspaces_are_listed_and_a_pick_asks_for_its_file() {
        let mut h = Harness::new();
        let effects = h.run("workspace.openSaved");
        assert!(effects.contains(&Effect::RefreshSavedWorkspaces));
        assert_eq!(h.m.palette.source, Some(Source::SavedWorkspaces));
        h.m.saved_workspace_names = vec!["api".into(), "site".into()];
        let rows = h.m.palette_items(Source::SavedWorkspaces, &[]);
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["api", "site"]);
        h.m.palette_run(Source::SavedWorkspaces, "site");
        assert!(h
            .m
            .take_effects()
            .contains(&Effect::LoadSavedWorkspace("site".into())));
    }

    // The same rows; a pick asks, no keeps the file, Delete removes it.
    #[test]
    fn deleting_a_saved_workspace_asks_first() {
        let deletes = |h: &mut Harness| {
            h.m.take_effects()
                .into_iter()
                .filter(|e| matches!(e, Effect::DeleteSavedWorkspaceFile(_)))
                .collect::<Vec<_>>()
        };
        let mut h = Harness::new();
        h.m.saved_workspace_names = vec!["api".into(), "site".into()];
        for (answer, deleted) in [
            (None, vec![]),
            (
                Some(""),
                vec![Effect::DeleteSavedWorkspaceFile("site".into())],
            ),
        ] {
            let effects = h.run("workspace.deleteSaved");
            assert!(effects.contains(&Effect::RefreshSavedWorkspaces));
            assert_eq!(h.m.palette.source, Some(Source::DeleteSavedWorkspace));
            let rows = h.m.palette_items(Source::DeleteSavedWorkspace, &[]);
            let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
            assert_eq!(labels, ["api", "site"]);
            h.m.palette_run(Source::DeleteSavedWorkspace, "site");
            assert!(deletes(&mut h).is_empty(), "nothing before the answer");
            assert!(h.m.prompt.confirm, "a yes or no question");
            let (pending, text) = h.m.prompt.settle(answer).unwrap();
            assert_eq!(pending, Pending::DeleteSavedWorkspace("site".into()));
            h.m.answer(pending, text, |_| false);
            assert_eq!(deletes(&mut h), deleted);
        }
    }

    fn joined(folder: &str, host: &str, name: Option<&str>) -> crate::joined_hosts::JoinedHost {
        crate::joined_hosts::JoinedHost {
            folder: folder.into(),
            record: crate::joined_hosts::JoinRecord {
                host: host.into(),
                name: name.map(Into::into),
                ..Default::default()
            },
        }
    }

    // #891: the hosts joined before, by name with the host as the hint when
    // a name stands in; a pick runs `ift join` with the flags they had.
    #[test]
    fn the_joined_hosts_are_listed_and_a_pick_joins_again() {
        let mut h = Harness::new();
        let effects = h.run("join.connect");
        assert!(effects.contains(&Effect::RefreshJoinedHosts));
        assert_eq!(h.m.palette.source, Some(Source::JoinedHosts));
        h.m.joined_hosts = vec![
            joined("cg-dev", "cg-dev", None),
            joined("me-mini", "me@mini", Some("Mini")),
        ];
        let rows = h.m.palette_items(Source::JoinedHosts, &[]);
        let shown: Vec<(&str, Option<&str>)> = rows
            .iter()
            .map(|r| (r.label.as_str(), r.hint.as_deref()))
            .collect();
        assert_eq!(shown, [("cg-dev", None), ("Mini", Some("me@mini"))]);
        h.m.palette_run(Source::JoinedHosts, "me-mini");
        assert!(h.m.take_effects().contains(&Effect::JoinHost(vec![
            "me@mini".into(),
            "--name".into(),
            "Mini".into()
        ])));
    }

    // A remote or joined window's data dir is its own folder, so it has no
    // list of this Mac's hosts to show.
    #[test]
    fn a_remote_window_does_not_list_joined_hosts() {
        let mut h = Harness::new();
        h.m.remote = Some(crate::remote_identity::RemoteIdentity {
            target: "me@mini".into(),
            name: "mini".into(),
            color: (0, 0, 0),
        });
        for id in ["join.connect", "join.forget"] {
            let effects = h.run(id);
            assert!(!effects.contains(&Effect::RefreshJoinedHosts), "{id}");
            assert_eq!(h.m.palette.source, None, "{id}");
        }
    }

    #[test]
    fn forgetting_a_joined_host_asks_first() {
        let mut h = Harness::new();
        h.m.joined_hosts = vec![joined("cg-dev", "cg-dev", None)];
        for (answer, forgot) in [
            (None, vec![]),
            (Some(""), vec![Effect::ForgetJoinedHost("cg-dev".into())]),
        ] {
            let effects = h.run("join.forget");
            assert!(effects.contains(&Effect::RefreshJoinedHosts));
            h.m.palette_run(Source::ForgetJoinedHost, "cg-dev");
            assert!(h.m.prompt.confirm, "a yes or no question");
            let (pending, text) = h.m.prompt.settle(answer).unwrap();
            assert_eq!(pending, Pending::ForgetJoinedHost("cg-dev".into()));
            h.m.answer(pending, text, |_| false);
            let effects: Vec<Effect> =
                h.m.take_effects()
                    .into_iter()
                    .filter(|e| matches!(e, Effect::ForgetJoinedHost(_)))
                    .collect();
            assert_eq!(effects, forgot);
        }
    }

    #[test]
    fn a_workspace_saved_under_no_name_is_not_saved() {
        let mut h = Harness::new();
        let here = h.m.active_workspace.clone().unwrap();
        h.m.save_workspace_as(&here, " .. ");
        assert!(!h
            .m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::SaveWorkspaceFile { .. })));
    }

    // A name already saved asks before the file is written over: no keeps
    // the old snapshot, Replace writes the new one under the saved name.
    #[test]
    fn saving_over_a_saved_workspace_asks_first() {
        let saves = |h: &mut Harness| {
            h.m.take_effects()
                .into_iter()
                .filter_map(|e| match e {
                    Effect::SaveWorkspaceFile { name, .. } => Some(name),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let mut h = Harness::new();
        let saved = crate::saved_workspace::path(&crate::paths::saved_workspaces_dir(), "site")
            .unwrap()
            .to_string_lossy()
            .into_owned();
        for (answer, written) in [(None, vec![]), (Some(""), vec!["site".to_string()])] {
            h.run("workspace.saveAs");
            let (pending, text) = h.m.prompt.settle(Some("site")).unwrap();
            h.m.answer(pending, text, |p| p == saved);
            assert!(saves(&mut h).is_empty(), "nothing before the answer");
            assert!(h.m.prompt.confirm, "a yes or no question");
            let (pending, text) = h.m.prompt.settle(answer).unwrap();
            assert_eq!(
                pending,
                Pending::ReplaceSavedWorkspace {
                    id: h.m.active_workspace.clone().unwrap(),
                    name: "site".into(),
                }
            );
            h.m.answer(pending, text, |_| true);
            assert_eq!(saves(&mut h), written);
        }
        // A new name is written at once.
        h.run("workspace.saveAs");
        let (pending, text) = h.m.prompt.settle(Some("api")).unwrap();
        h.m.answer(pending, text, |p| p == saved);
        assert_eq!(saves(&mut h), ["api"]);
    }

    // An untitled editor's first save: the field starts on the card's
    // directory and untitled.txt with the stem selected; a new path saves;
    // a missing directory sends you back to the field with what you typed;
    // an existing file asks before replacing it.
    #[test]
    fn saving_an_untitled_buffer_names_it_like_the_mac_panel() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        {
            let c = h.m.card_mut(&id).unwrap();
            c.kind = CardKind::Editor;
            c.path = None;
            c.cwd = "/Users/me/Code".into();
        }
        let disk = ["/Users/me/Code", "/Users/me/Code/old.txt"];
        let exists = |p: &str| disk.contains(&p);
        let submit = |h: &mut Harness, typed: &str| {
            let (pending, text) = h.m.prompt.settle(Some(typed)).unwrap();
            h.m.answer(pending, text, exists);
            h.m.take_effects()
        };
        h.run("card.save");
        assert_eq!(h.m.prompt.value, "~/Code/untitled.txt");
        assert_eq!(h.m.prompt.select, Some((7, 15)));

        submit(&mut h, "~/Code/nope/a.txt");
        assert!(h.m.prompt.open, "back to the field");
        assert_eq!(h.m.prompt.value, "~/Code/nope/a.txt");
        assert!(h
            .m
            .notice
            .as_deref()
            .unwrap()
            .contains("no such directory: ~/Code/nope"));

        submit(&mut h, "~/Code/old.txt");
        assert!(h.m.prompt.confirm && h.m.prompt.label.contains("old.txt exists"));
        let (pending, text) = h.m.prompt.settle(None).unwrap();
        h.m.answer(pending, text, exists);
        assert_eq!(h.m.card(&id).unwrap().path, None, "not replaced");

        h.run("card.save");
        let effects = submit(&mut h, "~/Code/notes.md");
        assert_eq!(
            h.m.card(&id).unwrap().path.as_deref(),
            Some("/Users/me/Code/notes.md")
        );
        assert!(effects.iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::Save,
                ..
            }
        )));
    }

    // Closing an untitled buffer: Save in the sheet asks for the name, and
    // the card closes once that save lands.
    #[test]
    fn saving_an_untitled_buffer_from_the_close_sheet_names_it_then_closes() {
        use crate::prompt::ButtonKind;
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        {
            let c = h.m.card_mut(&id).unwrap();
            c.kind = CardKind::Editor;
            c.path = None;
            c.cwd = "/Users/me".into();
            c.dirty = true;
        }
        h.run("card.close");
        let (pending, text) = h.m.prompt.press(ButtonKind::Primary).unwrap();
        h.m.answer(pending, text, |_| true);
        assert!(h.m.prompt.open && h.m.prompt.label == "save as");
        let (pending, text) = h.m.prompt.settle(Some("/Users/me/n.txt")).unwrap();
        h.m.answer(pending, text, |p: &str| p == "/Users/me");
        assert_eq!(h.m.cards.len(), 1, "waits for the save");
        h.m.card_mut(&id).unwrap().dirty = false;
        h.m.tick(h.m.now_ms + 16.);
        assert!(h.m.cards.is_empty());
    }

    // A dirty editor asks the save sheet; a second Cmd+W only asks again.
    // Cancel keeps it; Don't Save discards; Save saves and closes once the
    // editor reports the file clean, and a save that never lands closes
    // nothing.
    #[test]
    fn a_dirty_editor_asks_save_dont_save_or_cancel() {
        use crate::prompt::ButtonKind;
        let dirty_editor = |h: &mut Harness| {
            let id = h.focused().id.clone();
            let c = h.m.card_mut(&id).unwrap();
            c.kind = CardKind::Editor;
            c.path = Some("/tmp/x.txt".into());
            c.dirty = true;
            id
        };
        let press = |h: &mut Harness, k: ButtonKind| {
            let (pending, text) = h.m.prompt.press(k).unwrap();
            h.m.answer(pending, text, |_| true);
            h.m.take_effects()
        };
        let mut h = Harness::new();
        let id = dirty_editor(&mut h);
        h.run("card.close");
        h.run("card.close");
        assert_eq!(h.m.cards.len(), 1, "a double press is not an answer");
        assert!(h.m.prompt.open && h.m.prompt.label.starts_with("save changes to"));
        press(&mut h, ButtonKind::Cancel);
        assert_eq!(h.m.cards.len(), 1, "Cancel keeps it");

        h.run("card.close");
        let effects = press(&mut h, ButtonKind::Primary);
        assert!(effects.iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::Save,
                ..
            }
        )));
        assert_eq!(h.m.cards.len(), 1, "not before the save lands");
        h.m.card_mut(&id).unwrap().dirty = false; // the editor's mirror
        h.m.tick(h.m.now_ms + 16.);
        assert!(h.m.cards.is_empty(), "saved, then closed");

        let mut h = Harness::new();
        dirty_editor(&mut h);
        h.run("card.close");
        press(&mut h, ButtonKind::Primary);
        h.m.tick(h.m.now_ms + 3000.);
        assert_eq!(
            h.m.cards.len(),
            1,
            "a save that never landed closes nothing"
        );

        let mut h = Harness::new();
        let id = dirty_editor(&mut h);
        h.run("card.close");
        let effects = press(&mut h, ButtonKind::Alt);
        assert!(h.m.cards.is_empty(), "Don't Save discards");
        assert!(effects.contains(&Effect::DraftDelete(id)));
    }

    // The wheel asks this one question before it touches the canvas: a
    // scroll inside an overlay must not reach the card under the pointer.
    #[test]
    fn every_overlay_reports_itself_as_open() {
        let mut h = Harness::new();
        assert!(!h.m.overlay_open());
        h.run("app.palette");
        assert!(h.m.overlay_open());
        h.m.close_palette(false);
        assert!(!h.m.overlay_open());
        h.run("app.shortcuts");
        assert!(h.m.overlay_open());
        h.m.shortcuts_open = false;
        h.run("card.rename");
        assert!(h.m.overlay_open(), "a prompt is an overlay too");
    }

    // Find in page: the bar belongs to one card, typing searches, Enter
    // steps, and closing always clears the highlights behind it.
    #[test]
    fn the_find_bar_belongs_to_the_card_it_was_opened_on() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.set_focus(Some(&id));
        // An editor has its own search; the bar is for pages and terminals.
        h.m.cards[0].kind = CardKind::Editor;
        h.run("browser.find");
        assert_eq!(h.m.notice.as_deref(), Some("nothing to find in here"));
        assert!(!h.m.find.open);

        h.m.cards[0].kind = CardKind::Browser;
        h.run("browser.find");
        assert!(h.m.find.open);
        assert_eq!(h.m.find.card_id.as_deref(), Some(id.as_str()));

        h.m.find_type("rope");
        let effects = h.m.take_effects();
        assert!(effects
            .iter()
            .any(|e| matches!(e, Effect::Find { request: Some(r), .. }
            if r.text == "rope" && !r.next)));

        h.m.find_step(false);
        assert!(h
            .m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::Find { request: Some(r), .. }
            if r.next && !r.forward)));

        // Chromium's count reaches the bar only for the card it is on.
        h.m.find_result(&id, 12, 3);
        assert_eq!((h.m.find.matches, h.m.find.active), (12, 3));
        h.m.find_result("someone-else", 1, 1);
        assert_eq!((h.m.find.matches, h.m.find.active), (12, 3));

        // Closing clears: a highlight that outlives the bar cannot be got
        // rid of.
        h.m.close_find();
        assert!(!h.m.find.open);
        assert!(h
            .m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::Find { request: None, .. })));
    }

    #[test]
    fn looking_at_another_card_closes_the_find_bar() {
        let mut h = Harness::new();
        h.m.cards[0].kind = CardKind::Browser;
        let first = h.m.cards[0].id.clone();
        h.m.set_focus(Some(&first));
        h.run("browser.find");
        h.m.find_type("rope");
        h.m.take_effects();
        let effects = h.run("card.new.terminal");
        assert!(!h.m.find.open, "the bar went with the card");
        assert!(effects
            .iter()
            .any(|e| matches!(e, Effect::Find { request: None, .. })));
    }

    // Splitting while framing used to drop the view onto the new half and
    // put the other one off screen. A split subdivides where you already
    // are; it does not move you somewhere else.
    #[test]
    fn splitting_while_framing_keeps_both_halves_in_view() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        let whole = h.m.card(&id).unwrap().rect;
        h.m.view_size = crate::grid::Size { w: 1400., h: 900. };
        h.run("canvas.zoom.fitCard");
        assert!(h.m.framing);
        h.run("card.split.down");
        assert_eq!(h.m.cards.len(), 2);
        // The frame covers the WHOLE original slot, so the top half is
        // still on screen.
        let rects: Vec<_> = h.m.cards.iter().map(|c| c.rect).collect();
        let both = crate::viewport::bounding_rect(&rects).unwrap();
        assert!(
            (both.h - whole.h).abs() < 1.,
            "the two halves still add up to the slot"
        );
        let framed =
            h.m.slot_bounds(
                &[h.m.focused().unwrap().rect],
                &[h.m.focused().unwrap().soft_group_id.clone()],
            )
            .unwrap();
        assert!(
            (framed.h - whole.h).abs() < 1.,
            "framing the new half frames the slot, not the half: got {framed:?}"
        );
    }

    // Ekin, 2026-12-23: his cards are bigger than the default size (resized,
    // 2100x1200 against 2000x1125), and moving the focus between the halves
    // of one moved the view. The halves still belong together: the slot
    // test compared them with the DEFAULT card, not with each other.
    #[test]
    fn the_halves_of_a_card_bigger_than_the_default_still_make_one_slot() {
        let mut h = Harness::new();
        h.m.view_size = crate::grid::Size { w: 1400., h: 900. };
        let id = h.focused().id.clone();
        let one = h.m.default_size();
        {
            let c = h.m.card_mut(&id).unwrap();
            c.rect.w = one.w * 1.3;
            c.rect.h = one.h * 1.3;
        }
        let whole = h.m.card(&id).unwrap().rect;
        h.run("canvas.zoom.fitCard");
        h.run("card.split.down");
        let card = h.m.focused().unwrap().clone();
        let framed =
            h.m.slot_bounds(&[card.rect], std::slice::from_ref(&card.soft_group_id))
                .unwrap();
        assert!(
            (framed.h - whole.h).abs() < 1. && (framed.w - whole.w).abs() < 1.,
            "the slot is the whole card: got {framed:?}, card was {whole:?}"
        );
    }

    // A half dragged away from its partner is not a slot any more, and
    // framing the pair would zoom out to nothing.
    #[test]
    fn a_half_that_has_wandered_is_framed_alone() {
        let mut h = Harness::new();
        h.m.view_size = crate::grid::Size { w: 1400., h: 900. };
        h.run("card.split.down");
        let moved = h.m.cards[1].id.clone();
        h.m.card_mut(&moved).unwrap().rect.x += 20_000.;
        let card = h.m.cards[0].clone();
        let framed =
            h.m.slot_bounds(&[card.rect], std::slice::from_ref(&card.soft_group_id))
                .unwrap();
        assert_eq!(
            framed, card.rect,
            "the runaway half is not part of the slot"
        );
    }

    // Closing has to be undoable or nobody closes anything, which is how a
    // canvas ends up as bad as a tab bar.
    #[test]
    fn a_closed_card_comes_back_where_it_was() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        let rect = h.m.cards[0].rect;
        h.m.cards[0].cwd = "/tmp/somewhere".into();
        h.run("card.close");
        assert!(h.m.cards.is_empty());
        h.run("card.reopen");
        assert_eq!(h.m.cards.len(), 1);
        assert_eq!(h.m.cards[0].id, id, "the same card, not a new one");
        assert_eq!(h.m.cards[0].rect, rect, "its own space was still free");
        assert_eq!(h.m.cards[0].cwd, "/tmp/somewhere");
        assert_eq!(h.m.selection.focused_id.as_deref(), Some(id.as_str()));
        // The ring is empty again: reopening is not a copy machine.
        h.run("card.reopen");
        assert_eq!(h.m.cards.len(), 1);
        assert_eq!(h.m.notice.as_deref(), Some("nothing to reopen"));
    }

    // A restored card is a fresh shell in the same directory, exactly as it
    // is when the save file is read: nothing resurrects an agent.
    #[test]
    fn a_reopened_card_carries_no_runtime_state() {
        let mut h = Harness::new();
        h.m.cards[0].command = Some("claude".into());
        h.m.cards[0].agent = crate::agent_state::AgentState::Working;
        h.m.cards[0].transcript_path = Some("/s/x.jsonl".into());
        h.m.cards[0].pane_id = Some(7);
        h.run("card.close");
        h.run("card.reopen");
        let back = &h.m.cards[0];
        assert_eq!(back.command, None);
        assert_eq!(back.agent, crate::agent_state::AgentState::None);
        assert_eq!(back.transcript_path, None);
        assert_eq!(back.pane_id, None);
    }

    // Somewhere else is now standing where it was: it comes back beside
    // what is there rather than on top of it.
    #[test]
    fn a_reopened_card_avoids_whatever_took_its_place() {
        let mut h = Harness::new();
        let rect = h.m.cards[0].rect;
        h.run("card.close");
        h.run("card.new.terminal");
        let taken = h.m.cards[0].rect;
        assert_eq!(taken, rect, "the new card took the free slot");
        h.run("card.reopen");
        assert_eq!(h.m.cards.len(), 2);
        assert_ne!(h.m.cards[1].rect, rect);
    }

    // Back and forward reach the PAGE: the model keeps no history of its
    // own, and a card that is not a browser says so rather than doing
    // nothing anybody can see.
    #[test]
    fn back_and_forward_go_to_the_page_and_only_from_a_browser_card() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.set_focus(Some(&id));
        let effects = h.run("browser.back");
        assert_eq!(h.m.notice.as_deref(), Some("not a browser card"));
        assert!(!effects.iter().any(|e| matches!(e, Effect::Browser { .. })));

        h.m.cards[0].kind = CardKind::Browser;
        assert!(h.run("browser.back").contains(&Effect::Browser {
            card_id: id.clone(),
            action: crate::model::BrowserAction::Back,
        }));
        assert!(h.run("browser.forward").contains(&Effect::Browser {
            card_id: id,
            action: crate::model::BrowserAction::Forward,
        }));
    }

    // #625: the page menu's rows are commands. The edit ones go to the page;
    // the link ones act on what the open menu was opened on and, with no
    // menu open (the palette, `ift`), say there is no link.
    #[test]
    fn the_page_menu_commands_are_registered_and_act_on_the_clicked_link() {
        use crate::model::{BrowserAction, PageHit};
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.cards[0].kind = CardKind::Browser;
        h.m.set_focus(Some(&id));
        for (cmd, action) in [
            ("browser.cut", BrowserAction::Cut),
            ("browser.copy", BrowserAction::Copy),
            ("browser.paste", BrowserAction::Paste),
        ] {
            assert!(h.run(cmd).contains(&Effect::Browser {
                card_id: id.clone(),
                action,
            }));
        }
        for cmd in [
            "browser.link.copy",
            "browser.link.newTab",
            "browser.link.newCard",
            "browser.link.external",
        ] {
            let effects = h.run(cmd);
            assert!(h.m.notice.as_deref().unwrap_or("").contains("no link"));
            assert!(effects.is_empty(), "{cmd} without a link does nothing");
        }
        h.m.page_hit = Some(PageHit {
            link_url: Some("https://example.com/x".into()),
            ..Default::default()
        });
        assert!(h
            .run("browser.link.copy")
            .contains(&Effect::Copy("https://example.com/x".into())));
        assert!(h
            .run("browser.link.external")
            .contains(&Effect::OpenUrl("https://example.com/x".into())));
        h.run("browser.link.newTab");
        assert_eq!(
            h.m.cards[0].tabs.last().map(String::as_str),
            Some("https://example.com/x")
        );
    }

    // DevTools needs the page to be inspectable, which the setting decides
    // when the page is made: with the setting off the command says so
    // instead of asking the ui to open an inspector that cannot be reached.
    #[test]
    fn devtools_goes_to_the_page_s_card_and_says_when_it_is_off() {
        use crate::model::BrowserAction;
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.set_focus(Some(&id));
        let effects = h.run("browser.devtools");
        assert_eq!(h.m.notice.as_deref(), Some("not a browser card"));
        assert!(!effects.iter().any(|e| matches!(e, Effect::Browser { .. })));

        h.m.cards[0].kind = CardKind::Browser;
        assert!(h.run("browser.devtools").contains(&Effect::Browser {
            card_id: id.clone(),
            action: BrowserAction::DevTools,
        }));

        h.m.config.browser.devtools = false;
        let effects = h.run("browser.devtools");
        assert!(!effects.iter().any(|e| matches!(e, Effect::Browser { .. })));
        assert!(h
            .m
            .notice
            .as_deref()
            .unwrap_or("")
            .contains("browser.devtools"));
    }

    // Locking a browser card hands Chrome's own tab shortcuts to the page's
    // chrome instead of the app's: Cmd+T stops making a new card and starts
    // a tab on the one that is locked.
    #[test]
    fn a_locked_browser_card_gets_chrome_shortcuts_an_unlocked_one_does_not() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.cards[0].kind = CardKind::Browser;
        h.m.set_focus(Some(&id));

        // Unlocked: cmd+t is the app's "new card", not a tab.
        let before = h.m.cards.len();
        assert!(handle_chord(&mut h.m, &h.r, "cmd+t"));
        assert_eq!(
            h.m.cards.len(),
            before + 1,
            "unlocked cmd+t made a new card"
        );
        h.m.cards.pop(); // undo, keep the harness on the browser card for the next part
        h.m.set_focus(Some(&id));

        // Locked: cmd+t opens a tab on the SAME card instead.
        h.m.cards[0].locked = true;
        assert!(handle_chord(&mut h.m, &h.r, "cmd+t"));
        assert_eq!(h.m.cards.len(), before, "no new card");
        assert_eq!(h.m.card(&id).unwrap().tabs.len(), 2, "a tab instead");
    }

    // Cmd+R redraws the focused terminal (#447). It was the development-only
    // reload; a locked browser card keeps it as the page's reload.
    #[test]
    fn cmd_r_redraws_the_focused_terminal() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.cards[0].pane_id = Some(7);
        h.m.set_focus(Some(&id));
        assert_eq!(
            resolve_chord(&h.m, "cmd+r").as_deref(),
            Some("terminal.redraw")
        );
        h.m.take_effects();
        assert!(handle_chord(&mut h.m, &h.r, "cmd+r"));
        assert!(
            h.m.take_effects()
                .iter()
                .any(|e| matches!(e, Effect::RedrawPane(7))),
            "the focused terminal's pane is asked to repaint"
        );
        // Not a reload any more, even in a development build.
        h.m.dev_build = true;
        h.m.take_effects();
        handle_chord(&mut h.m, &h.r, "cmd+r");
        assert!(!h
            .m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::KillAllPanes | Effect::Reload)));
    }

    #[test]
    fn redraw_on_a_card_that_is_not_a_terminal_says_so() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.cards[0].kind = CardKind::Editor;
        h.m.set_focus(Some(&id));
        h.m.take_effects();
        let effects = h.run("terminal.redraw");
        assert!(!effects.iter().any(|e| matches!(e, Effect::RedrawPane(_))));
        assert!(
            h.m.notice
                .as_deref()
                .is_some_and(|n| n.contains("terminal cards")),
            "a notice names what redraw works on"
        );
    }

    #[test]
    fn a_locked_browser_card_keeps_cmd_r_as_the_pages_reload() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.cards[0].kind = CardKind::Browser;
        h.m.cards[0].locked = true;
        h.m.cards[0].pane_id = Some(7);
        h.m.set_focus(Some(&id));
        assert_eq!(
            resolve_chord(&h.m, "cmd+r").as_deref(),
            Some("browser.reload")
        );
        h.m.take_effects();
        handle_chord(&mut h.m, &h.r, "cmd+r");
        assert!(!h
            .m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::RedrawPane(_))));
    }

    // The keycast labels a chord with what `resolve_chord` says, so on a
    // locked card it must name the tab command, not the keymap's card one.
    #[test]
    fn resolve_chord_names_the_command_a_locked_card_runs() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.set_focus(Some(&id));
        assert_eq!(
            resolve_chord(&h.m, "cmd+t").as_deref(),
            Some("card.new.terminal")
        );
        h.m.cards[0].kind = CardKind::Browser;
        h.m.cards[0].locked = true;
        assert_eq!(
            resolve_chord(&h.m, "cmd+t").as_deref(),
            Some("browser.tab.new")
        );
        h.m.cards[0].kind = CardKind::Editor;
        assert_eq!(
            resolve_chord(&h.m, "cmd+t").as_deref(),
            Some("editor.tab.new")
        );
        // Unknown to every table: the body's.
        assert_eq!(resolve_chord(&h.m, "cmd+shift+alt+ctrl+9"), None);
    }

    // Word wrap per tab (#798): a palette command, and Alt+Z inside a
    // locked editor as in VS Code; on the canvas Alt+Z is not claimed.
    #[test]
    fn toggle_wrap_is_a_command_and_alt_z_in_a_locked_editor() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.set_focus(Some(&id));
        h.m.cards[0].kind = CardKind::Editor;
        assert!(h.run("editor.toggleWrap").iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::ToggleWrap,
                ..
            }
        )));
        h.m.cards[0].locked = true;
        assert_eq!(
            resolve_chord(&h.m, "alt+z").as_deref(),
            Some("editor.toggleWrap")
        );
        h.m.cards[0].locked = false;
        assert_ne!(
            resolve_chord(&h.m, "alt+z").as_deref(),
            Some("editor.toggleWrap")
        );
    }

    // An arrowed-to editor is a card: the canvas's chords are the canvas's
    // until you are in it. Locked, the same chords are the editor's.
    #[test]
    fn an_editor_keeps_its_chords_only_once_you_are_in_it() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.set_focus(Some(&id));
        h.m.cards[0].kind = CardKind::Editor;
        h.m.cards[0].locked = false;
        assert_eq!(
            resolve_chord(&h.m, "cmd+/").as_deref(),
            Some("app.shortcuts")
        );
        assert_eq!(resolve_chord(&h.m, "cmd+z").as_deref(), Some("layout.undo"));
        h.m.cards[0].locked = true;
        assert_eq!(
            resolve_chord(&h.m, "cmd+/").as_deref(),
            Some("editor.toggleComment")
        );
        assert_eq!(resolve_chord(&h.m, "cmd+z"), None, "the buffer's undo");
        assert_eq!(resolve_chord(&h.m, "cmd+s").as_deref(), Some("card.save"));
        assert_eq!(
            resolve_chord(&h.m, "cmd+p").as_deref(),
            Some("editor.goToFile"),
            "go to file works from inside the text"
        );
    }

    // Toggle Comment is a command (#697): the palette runs it, and a chord
    // keybindings.json gives it reaches a locked editor.
    #[test]
    fn toggle_comment_is_a_command_and_a_rebound_chord_reaches_a_locked_editor() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.set_focus(Some(&id));
        h.m.cards[0].kind = CardKind::Editor;
        h.m.cards[0].locked = true;
        // Off the Mac the hint goes through the platform table, which the ui
        // builds before drawing chords; without it no chord shows there.
        h.m.sync_platform_keys();
        assert!(h.run("editor.toggleComment").iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::ToggleComment,
                ..
            }
        )));
        // The palette shows the chord that runs it in here, Cmd+/.
        let labels: Vec<(&str, &str)> =
            h.r.all()
                .iter()
                .map(|c| (c.id.as_str(), c.label.as_str()))
                .collect();
        let items = h.m.palette_items(Source::Commands, &labels);
        let item = items
            .iter()
            .find(|i| i.id == "editor.toggleComment")
            .expect("listed");
        assert!(item.hint.as_deref().is_some_and(|h| h.contains('/')));
        h.m.cards[0].locked = false;
        let items = h.m.palette_items(Source::Commands, &labels);
        let item = items.iter().find(|i| i.id == "editor.toggleComment");
        assert_eq!(
            item.and_then(|i| i.hint.as_deref()),
            None,
            "Cmd+/ is the panel here"
        );
        h.m.cards[0].locked = true;
        assert_eq!(resolve_chord(&h.m, "cmd+alt+/"), None);
        h.m.keymap
            .insert(0, ("cmd+alt+/".into(), "editor.toggleComment".into()));
        assert_eq!(
            resolve_chord(&h.m, "cmd+alt+/").as_deref(),
            Some("editor.toggleComment")
        );
    }

    // The emoji panel opens from a locked editor and a locked browser card
    // (#686), so the emoji can land in the text.
    #[test]
    fn the_emoji_chord_opens_the_panel_from_a_locked_editor_and_browser() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.set_focus(Some(&id));
        for kind in [CardKind::Editor, CardKind::Browser] {
            h.m.cards[0].kind = kind;
            h.m.cards[0].locked = true;
            assert_eq!(
                resolve_chord(&h.m, "cmd+ctrl+space").as_deref(),
                Some("app.emoji"),
                "{kind:?}"
            );
        }
    }

    // A diff card is the editor's body in a read-only mode, so it locks the
    // editor's way (2026-10-20): the find, comment and undo chords are the
    // body's once locked, Cmd+F finds, and with no tabs Cmd+W closes the card
    // and Cmd+T does not become a tab command.
    #[test]
    fn a_diff_card_locks_like_an_editor_without_the_tab_chords() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.set_focus(Some(&id));
        h.m.cards[0].kind = CardKind::Diff;
        h.m.cards[0].locked = false;
        assert_eq!(
            resolve_chord(&h.m, "cmd+/").as_deref(),
            Some("app.shortcuts")
        );
        assert_eq!(resolve_chord(&h.m, "cmd+w").as_deref(), Some("card.close"));
        h.m.cards[0].locked = true;
        assert_eq!(resolve_chord(&h.m, "cmd+/"), None, "read-only: no comment");
        assert_eq!(resolve_chord(&h.m, "cmd+f"), None, "the body's find");
        assert_eq!(resolve_chord(&h.m, "cmd+z"), None);
        assert_eq!(resolve_chord(&h.m, "cmd+w").as_deref(), Some("card.close"));
        assert_eq!(resolve_chord(&h.m, "cmd+s").as_deref(), Some("card.save"));
        assert_eq!(resolve_chord(&h.m, "cmd+t"), None, "no tabs to open");
        assert_eq!(
            resolve_chord(&h.m, "cmd+k").as_deref(),
            Some("editor.explorer"),
            "the list of changed files, locked or not"
        );
        // Cmd+L is the body's select-line, not the omnibox.
        assert_eq!(resolve_chord(&h.m, "cmd+l"), None);
        // The way out is the same.
        assert_eq!(
            resolve_chord(&h.m, "cmd+escape").as_deref(),
            Some("browser.leave")
        );
        // Cmd+F on a diff card opens the editor's find, not the app's bar.
        h.m.take_effects();
        h.m.find_in_card();
        assert!(h.m.take_effects().iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::Find,
                ..
            }
        )));
    }

    // Ctrl+digit is workspace switching, never a Chrome shortcut, so lock
    // does not touch it.
    #[test]
    fn ctrl_digit_still_switches_workspaces_while_locked() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.cards[0].kind = CardKind::Browser;
        h.m.cards[0].locked = true;
        h.m.set_focus(Some(&id));
        assert!(handle_chord(&mut h.m, &h.r, "ctrl+2"));
    }

    // A chord neither table knows falls through to the page instead of
    // being swallowed: `browser_body::key` forwards a Cmd chord to
    // `Surface::edit_chord` (copy, paste, cut, select-all, undo, redo), and
    // that is real Chrome parity for a locked card, matching an unlocked
    // one. `handle_chord` itself has no page to hand it to, so the contract
    // is just that it reports "not consumed" and lets `key_down` carry on
    // to `body.key()`.
    #[test]
    fn a_locked_card_lets_an_unmatched_chord_fall_through_to_the_page() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.cards[0].kind = CardKind::Browser;
        h.m.cards[0].locked = true;
        h.m.set_focus(Some(&id));
        let before = h.m.cards.len();
        assert!(
            !handle_chord(&mut h.m, &h.r, "cmd+shift+z"),
            "not consumed: falls through to the body"
        );
        assert_eq!(h.m.cards.len(), before, "the app's keymap did not run");
    }

    // Cmd+C (and the rest of edit_chord's set) must reach the body the same
    // way on a locked card: `handle_chord` returning true here would mean
    // copy/paste/cut/select-all/undo/redo silently stop working the moment
    // a browser card locks, which is the opposite of "real Chrome".
    #[test]
    fn a_locked_card_lets_edit_chords_fall_through_to_the_page() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.cards[0].kind = CardKind::Browser;
        h.m.cards[0].locked = true;
        h.m.set_focus(Some(&id));
        for chord in ["cmd+c", "cmd+v", "cmd+x", "cmd+a", "cmd+z", "cmd+shift+z"] {
            assert!(
                !handle_chord(&mut h.m, &h.r, chord),
                "{chord} must fall through to the body, not be swallowed"
            );
        }
    }

    // #369: a command the extracted window runs from a chord must exist, or
    // the chord would silently do nothing there.
    #[test]
    fn every_command_an_extracted_window_runs_is_registered() {
        let h = Harness::new();
        for id in crate::extracted_keys::COMMANDS {
            assert!(h.r.get(id).is_some(), "{id} is not a command");
        }
    }

    // #269: a binding with a `when` wins only where its clause holds, the last
    // matching one in the file wins, `command: null` unbinds a chord in a
    // context, and a key without cmd works where the file's reader allowed it.
    #[test]
    fn a_when_binding_wins_where_its_clause_holds_and_the_last_match_wins() {
        let mut h = Harness::new();
        let id = h.focused().id.clone(); // a terminal
        h.m.apply_keymap_text(
            r#"{"cmd+shift+y": [
                {"command": "app.shortcuts", "when": "editorFocus"},
                {"command": "card.new.terminal", "when": "terminalFocus"},
                {"command": "app.palette", "when": "terminalFocus"}
            ]}"#,
        );
        assert_eq!(
            resolve_chord(&h.m, "cmd+shift+y").as_deref(),
            Some("app.palette"),
            "the last match"
        );
        h.m.card_mut(&id).unwrap().kind = CardKind::Editor;
        assert_eq!(
            resolve_chord(&h.m, "cmd+shift+y").as_deref(),
            Some("app.shortcuts")
        );
        h.m.card_mut(&id).unwrap().kind = CardKind::Browser;
        assert_eq!(
            resolve_chord(&h.m, "cmd+shift+y"),
            None,
            "no clause holds, no default"
        );
        // a null command unbinds the DEFAULT chord in that context only
        h.m.card_mut(&id).unwrap().kind = CardKind::Terminal;
        assert_eq!(
            resolve_chord(&h.m, "cmd+t").as_deref(),
            Some("card.new.terminal")
        );
        h.m.apply_keymap_text(r#"{"cmd+t": {"command": null, "when": "terminalFocus"}}"#);
        assert_eq!(resolve_chord(&h.m, "cmd+t"), None, "unbound in a terminal");
        h.m.card_mut(&id).unwrap().kind = CardKind::Editor;
        assert_eq!(
            resolve_chord(&h.m, "cmd+t").as_deref(),
            Some("card.new.terminal"),
            "still bound elsewhere"
        );
        // a broken file leaves the bindings that were in force
        h.m.apply_keymap_text(r#"{"cmd+t": ,}"#);
        assert_eq!(h.m.conditional_keys.len(), 1);
    }

    #[test]
    fn a_key_without_cmd_binds_only_where_the_when_holds_and_the_context_reads_the_model() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.m.apply_keymap_text(
            r#"{"f2": {"command": "app.palette", "when": "editorTextFocus && !suggestWidgetVisible"}}"#,
        );
        assert!(h.m.conditional_keys.len() == 1);
        // a terminal: never
        assert_eq!(h.m.conditional_for("f2"), None);
        h.m.card_mut(&id).unwrap().kind = CardKind::Editor;
        assert_eq!(h.m.conditional_for("f2"), None, "an editor you are not in");
        h.m.card_mut(&id).unwrap().locked = true;
        assert_eq!(h.m.conditional_for("f2"), Some(Some("app.palette".into())));
        // the body's own state, written by the ui
        h.m.ui_context.suggest_widget_visible = true;
        assert_eq!(h.m.conditional_for("f2"), None, "a popup is open");
        h.m.ui_context = Default::default();
        // overlays are named, and the context says what is focused
        let ctx = h.m.key_context();
        assert_eq!(
            (ctx.card_kind, ctx.card_locked, ctx.overlay),
            ("editor", true, "none")
        );
        h.run("app.palette");
        assert_eq!(h.m.key_context().overlay, "palette");
        h.m.close_palette(true);
        h.m.selection.extra = vec!["x".into()];
        assert!(h.m.key_context().multi_selection);
    }

    // Each of the four config files names its reference page at the top (#426).
    #[test]
    fn the_config_files_name_their_docs_page() {
        let settings = "https://infiniterm.app/reference/settings/";
        let commands = "https://infiniterm.app/reference/commands/";
        let top = |text: &str| text.lines().take(6).collect::<Vec<_>>().join("\n");
        assert!(top(settings_in::EMPTY_SETTINGS).contains(settings));
        assert!(top(&crate::settings_doc::default_settings_text()).contains(settings));
        assert!(top(settings_in::EMPTY_KEYBINDINGS).contains(commands));
        let defaults =
            crate::keymap::render_keybindings_default(&crate::keymap::default_keymap(), |_| None);
        assert!(top(&defaults).contains(commands));
    }

    // The examples in a new keybindings.json are commented lines that must
    // work when switched on: they parse with no error and every command in
    // them exists, so they cannot rot as commands are renamed.
    #[test]
    fn the_keybinding_examples_in_a_new_file_parse_and_name_real_commands() {
        let h = Harness::new();
        let lines: Vec<&str> = settings_in::EMPTY_KEYBINDINGS
            .lines()
            .filter_map(|l| l.strip_prefix("//   "))
            .collect();
        assert!(lines.len() >= 8, "the examples are there: {lines:?}");
        let file = format!("{{\n{}\n}}", lines.join("\n"));
        let parsed = crate::keymap::parse_keymap(&crate::jsonc::parse_jsonc(&file).unwrap());
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let ids: Vec<String> = parsed
            .bindings
            .iter()
            .filter_map(|(_, id)| id.clone())
            .chain(parsed.conditional.iter().filter_map(|c| c.command.clone()))
            .collect();
        assert!(ids.len() >= 8);
        for id in ids {
            assert!(h.r.get(&id).is_some(), "{id} is not a command");
        }
        // and the new file itself, as written, has no bindings and no errors
        let mut m = Model::new();
        m.apply_keymap_text(settings_in::EMPTY_KEYBINDINGS);
        assert!(m.conditional_keys.is_empty());
        assert!(m
            .take_effects()
            .iter()
            .all(|e| !matches!(e, Effect::Warn(_))));
    }

    // The way out of a locked editor is a command in the keymap (#265):
    // Cmd+Escape by default, and a rebind in keybindings.json works while the
    // card is locked, or the chord would go to the text.
    #[test]
    fn the_way_out_of_a_locked_editor_is_a_rebindable_command() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.m.card_mut(&id).unwrap().kind = CardKind::Editor;
        h.m.card_mut(&id).unwrap().locked = true;
        // the default chord
        let effects = {
            assert!(handle_chord(&mut h.m, &h.r, "cmd+escape"));
            h.m.take_effects()
        };
        assert!(!h.m.card(&id).unwrap().locked);
        assert!(effects.iter().any(|e| matches!(
            e,
            Effect::Editor { card_id, action: EditorAction::Unlock } if *card_id == id
        )));
        // another chord, once bound to it: claimed while locked
        h.m.card_mut(&id).unwrap().locked = true;
        h.m.apply_keymap_text(r#"{"cmd+escape": null, "cmd+shift+e": "browser.leave"}"#);
        assert_eq!(
            resolve_chord(&h.m, "cmd+shift+e").as_deref(),
            Some("browser.leave")
        );
        assert_eq!(
            resolve_chord(&h.m, "cmd+escape"),
            None,
            "unbound: the text has it"
        );
        let _ = h.m.take_effects();
        assert!(handle_chord(&mut h.m, &h.r, "cmd+shift+e"));
        assert!(!h.m.card(&id).unwrap().locked);
        // an editor that is not locked: nothing to do, nothing happens
        let _ = h.m.take_effects();
        h.run("browser.leave");
        assert!(h
            .m
            .take_effects()
            .iter()
            .all(|e| !matches!(e, Effect::Editor { .. })));
    }

    // Two chords stay the app's even on a locked card: the omnibox (an app
    // overlay, not the page) and the way out of a locked page
    // (`browser.leave`, `cmd+escape` in the default keymap). Neither is in
    // `lock_override` or `browser_override`, so without an explicit
    // carve-out they would fall into the "unmatched, swallowed" branch
    // before this fix and now would fall through to the page instead of
    // running: both wrong, and this is the regression guard for either.
    #[test]
    fn cmd_l_and_browser_leave_stay_the_apps_even_while_locked() {
        let mut h = Harness::new();
        // A second card for `browser.leave` to hand focus back to.
        h.run("card.new.terminal");
        let other = h.focused().id.clone();
        let id = h.m.cards[0].id.clone();
        h.m.cards[0].kind = CardKind::Browser;
        h.m.cards[0].url = Some("https://a.example".into());
        h.m.cards[0].locked = true;
        h.m.set_focus(Some(&id));

        assert!(handle_chord(&mut h.m, &h.r, "cmd+l"), "the omnibox opened");
        assert!(h.m.omni.open);
        h.m.close_omnibox();
        h.m.set_focus(Some(&id));

        let leave_chord = crate::keymap::default_keymap()
            .iter()
            .find(|(_, cmd_id)| cmd_id == "browser.leave")
            .map(|(c, _)| c.clone())
            .expect("browser.leave is bound");
        assert!(
            handle_chord(&mut h.m, &h.r, &leave_chord),
            "browser.leave ran, reaching the app's keymap rather than the page"
        );
        assert_eq!(
            h.m.selection.focused_id.as_deref(),
            Some(other.as_str()),
            "left the locked card's page for the nearest other card"
        );
    }

    #[test]
    fn workspace_switch_detection_is_ctrl_plus_one_digit_only() {
        assert!(is_workspace_switch("ctrl+5"));
        assert!(!is_workspace_switch("ctrl+55"));
        assert!(!is_workspace_switch("cmd+5"));
        assert!(!is_workspace_switch("ctrl+shift+5"));
    }

    // Cmd+T on a browser card opens a blank tab, and a blank page with no way
    // to type was a dead end: the address bar opens on it, empty, and Enter
    // navigates that tab.
    #[test]
    fn a_new_browser_tab_opens_the_address_bar_empty() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.cards[0].kind = CardKind::Browser;
        h.m.cards[0].url = Some("https://a.example/one".into());
        h.m.set_focus(Some(&id));
        h.run("browser.tab.new");
        assert!(h.m.omni.open);
        assert_eq!(h.m.omni.query, "");
        assert_eq!(h.m.omni.target.as_deref(), Some(id.as_str()));
        h.m.omni_type("b.example");
        h.m.omni_enter();
        let card = h.m.card(&id).unwrap();
        assert_eq!(card.tabs.len(), 2);
        assert_eq!(card.url.as_deref(), Some("https://b.example"));
    }

    // The strip's "+" is the mouse's Cmd+T: the same bar on a browser card,
    // aimed at the card clicked even when another one holds the focus. An
    // editor's blank tab is a buffer, so no bar there.
    #[test]
    fn the_strip_plus_opens_the_address_bar_on_a_browser_only() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.cards[0].kind = CardKind::Browser;
        h.m.cards[0].url = Some("https://a.example/one".into());
        h.m.set_focus(None);
        h.m.tab_open_blank(&id);
        assert!(h.m.omni.open);
        assert_eq!(h.m.omni.query, "");
        assert_eq!(h.m.omni.target.as_deref(), Some(id.as_str()));
        assert_eq!(h.m.card(&id).unwrap().tabs.len(), 2);

        h.m.close_omnibox();
        h.m.cards[0].kind = CardKind::Editor;
        h.m.tab_open_blank(&id);
        assert!(!h.m.omni.open);
    }

    #[test]
    fn the_zoom_chords_zoom_a_browser_page_locked_or_not() {
        for locked in [false, true] {
            let mut h = Harness::new();
            let id = h.m.cards[0].id.clone();
            h.m.cards[0].kind = CardKind::Browser;
            h.m.cards[0].locked = locked;
            h.m.set_focus(Some(&id));
            for (chord, up) in [("cmd+=", true), ("cmd+-", false)] {
                assert_eq!(
                    resolve_chord(&h.m, chord).as_deref(),
                    Some(if up {
                        "browser.zoom.in"
                    } else {
                        "browser.zoom.out"
                    })
                );
            }
            h.run("browser.zoom.in");
            assert!(
                h.m.card(&id).unwrap().zoom.unwrap() > 1.0,
                "locked={locked}"
            );
        }
    }

    // Cmd+L on a browser card edits THAT card's address; anywhere else it
    // makes a card. The prefill is the whole reason the field is not empty.
    #[test]
    fn the_omnibox_prefills_from_a_browser_card_and_navigates_it() {
        let mut h = Harness::new();
        let id = h.m.cards[0].id.clone();
        h.m.cards[0].kind = CardKind::Browser;
        h.m.cards[0].url = Some("https://a.example/one".into());
        h.m.set_focus(Some(&id));
        h.run("card.omnibox");
        assert!(h.m.omni.open);
        assert_eq!(h.m.omni.query, "https://a.example/one");
        assert_eq!(h.m.omni.target.as_deref(), Some(id.as_str()));
        h.m.omni_type("b.example");
        h.m.omni_enter();
        assert!(!h.m.omni.open);
        assert_eq!(h.m.cards.len(), 1, "the focused browser card was navigated");
        assert_eq!(
            h.m.card(&id).unwrap().url.as_deref(),
            Some("https://b.example")
        );
    }

    #[test]
    fn alt_enter_opens_a_new_tab_instead_of_navigating_in_place() {
        let mut m = Model::new();
        m.home = "/h".into();
        m.start_dir = "/h".into();
        let id = m.add_card(
            "/h",
            NewCard {
                kind: CardKind::Browser,
                url: Some("https://a.example".into()),
                ..Default::default()
            },
        );
        m.set_focus(Some(&id));
        m.open_omnibox();
        m.omni_type("https://b.example");
        m.omni_enter_new_tab();
        assert!(!m.omni.open);
        assert_eq!(
            m.card(&id).unwrap().tabs.len(),
            2,
            "opened as a tab, not navigated in place"
        );
        assert_eq!(
            m.card(&id).unwrap().url.as_deref(),
            Some("https://b.example")
        );
    }

    #[test]
    fn the_omnibox_makes_a_card_when_no_browser_is_focused() {
        let mut h = Harness::new();
        h.run("card.omnibox");
        assert_eq!(h.m.omni.query, "", "nothing to prefill from a terminal");
        assert!(h.m.omni.target.is_none());
        h.m.omni_type("example.com");
        h.m.omni_enter();
        assert_eq!(h.m.cards.len(), 2);
        let made = h.m.cards.last().unwrap();
        assert_eq!(made.kind, CardKind::Browser);
        assert_eq!(made.url.as_deref(), Some("https://example.com"));
    }

    // The placement menu's "browser" always makes a NEW card, even when a
    // browser card is the one focused: `card.omnibox` (Cmd+L) would edit it
    // in place, which is the wrong thing here, so this is its own command
    // rather than `card.omnibox` reused with different state.
    #[test]
    fn card_new_browser_never_edits_the_focused_browser_card() {
        let mut h = Harness::new();
        let editing = h.m.cards[0].id.clone();
        h.m.cards[0].kind = CardKind::Browser;
        h.m.cards[0].url = Some("https://a.example".into());
        h.m.set_focus(Some(&editing));
        h.run("card.new.browser");
        assert!(h.m.omni.open);
        assert_eq!(h.m.omni.query, "");
        assert!(h.m.omni.target.is_none());
        assert!(!h.m.omni.phantom);
        h.m.omni_type("b.example");
        h.m.omni_enter();
        assert_eq!(h.m.cards.len(), 2, "a second card, the first left alone");
        assert_eq!(
            h.m.card(&editing).unwrap().url.as_deref(),
            Some("https://a.example")
        );
        assert_eq!(h.focused().url.as_deref(), Some("https://b.example"));
    }

    // A card result focuses, it does not navigate: the page is already open.
    #[test]
    fn choosing_an_open_card_focuses_it() {
        let mut h = Harness::new();
        let first = h.m.cards[0].id.clone();
        h.m.new_beside_active(
            CardKind::Browser,
            None,
            Some("https://news.ycombinator.com".into()),
        );
        let browser = h.m.cards.last().unwrap().id.clone();
        h.m.card_mut(&browser).unwrap().title = "Hacker News".into();
        h.m.set_focus(Some(&first));
        h.run("card.omnibox");
        h.m.omni_type("hacker");
        let response = h.m.omni_response();
        let cards = response
            .sections
            .iter()
            .find(|s| s.heading == "cards")
            .expect("a cards section");
        assert_eq!(
            cards.results[0].action,
            crate::omni::OmniAction::FocusCard(browser.clone())
        );
    }

    // #679: the palette folds British spellings (`spelling.rs`). A new label
    // or setting key with another British word must come with a fold entry, or
    // "color" and "colour" stop finding each other. The scan is a heuristic:
    // -isation/-ise/-ising/-ised words and -our words, minus a short list of
    // ordinary English words that end the same way.
    #[test]
    fn labels_and_setting_keys_hold_no_unfolded_british_spelling() {
        let mut r = crate::commands::CommandRegistry::<Model>::new(|_| {});
        crate::model::register::register_commands(&mut r);
        const ENGLISH: &[&str] = &[
            "otherwise",
            "exercise",
            "promise",
            "raised",
            "revised",
            "advise",
            "advised",
            "precise",
            "premise",
            "likewise",
            "rise",
            "arise",
            "arised",
            "wise",
            "noise",
            "surprise",
            "surprised",
            "praised",
            "supervised",
            "devised",
            "comprise",
            "comprised",
            "compromise",
            "disguise",
            "franchise",
            "expertise",
            "your",
            "hour",
            "four",
            "our",
            "pour",
            "tour",
            "sour",
            "flour",
            "scour",
            "devour",
            "detour",
            "contour",
            "ourselves",
            "yours",
            "hours",
            "tours",
            "pours",
            "fours",
            "sourcing",
            "course",
            "source",
            "resource",
            "resources",
            "discourse",
            "bourbon",
            "journal",
            "journey",
            "courier",
            "courtesy",
            "tourist",
            "advertise",
            "supervise",
            "revise",
            "revising",
            "rising",
            "arising",
            "promising",
            "advising",
            "surprising",
            "raising",
            "exercising",
            "praising",
            "poised",
            "noised",
            "wised",
            "paradise",
            "cruise",
            "bruise",
            "chaise",
            "treatise",
            "demise",
            "merchandise",
            "enterprise",
            "disguised",
        ];
        let suspicious = |word: &str| -> bool {
            if ENGLISH.contains(&word) || word.len() < 5 {
                return false;
            }
            let british_ending = [
                "isation", "isations", "ising", "ised", "ises", "ise", "yse", "ysed",
            ]
            .iter()
            .any(|e| word.ends_with(e));
            let our_word =
                word.ends_with("our") || word.ends_with("ours") || word.ends_with("oured");
            (british_ending || our_word) && crate::spelling::fold(word) == word
        };
        // The scan itself: a word with no fold entry is caught, one that has
        // an entry, an American one and an ordinary English one are not.
        assert!(suspicious("prioritise") && suspicious("honour") && suspicious("synthesise"));
        assert!(!suspicious("organisation"), "has an entry");
        assert!(!suspicious("colour") && !suspicious("color") && !suspicious("otherwise"));
        let mut words: Vec<(String, String)> = Vec::new();
        for c in r.all() {
            words.push((c.id.clone(), c.label.clone()));
        }
        for (key, _) in crate::settings_doc::SETTINGS_DOC {
            words.push(((*key).to_string(), (*key).to_string()));
        }
        let mut found: Vec<String> = Vec::new();
        for (id, text) in &words {
            for w in text
                .to_lowercase()
                .split(|c: char| !c.is_ascii_alphabetic())
                .filter(|w| !w.is_empty())
            {
                if suspicious(w) {
                    found.push(format!("{id}: {w}"));
                }
            }
        }
        assert!(
            found.is_empty(),
            "British spellings with no fold entry in spelling.rs: {found:?}"
        );
    }

    // #666: the address bar opens a file or folder that exists, tried before a
    // search or a domain guess, and leaves what does not exist as it was.
    #[test]
    fn the_address_bar_opens_an_existing_local_path_as_a_file_address() {
        use crate::omni::OmniAction;
        let dir = std::env::temp_dir().join(format!("ift-omni-path-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("my site")).unwrap();
        std::fs::write(dir.join("my site").join("index.html"), "<p>hi</p>").unwrap();
        // Without the verbatim `\\?\` prefix `canonicalize` gives on Windows:
        // a folder the shell reports is `C:\...`, and a `/` joined after the
        // prefix is not a separator there.
        let real = std::path::PathBuf::from(
            std::fs::canonicalize(&dir)
                .unwrap()
                .to_string_lossy()
                .trim_start_matches(r"\\?\"),
        );
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.m.card_mut(&id).unwrap().cwd = real.to_string_lossy().into_owned();
        h.m.home = real.to_string_lossy().into_owned();
        h.run("card.omnibox");
        let top = |m: &mut Model, q: &str| {
            m.omni_type(q);
            m.omni_response().sections[0].results[0].clone()
        };

        // An absolute path with a space in it.
        // Joined as a path: after the verbatim `\\?\` prefix Windows takes no
        // `/` as a separator.
        let abs = real
            .join("my site")
            .join("index.html")
            .to_string_lossy()
            .into_owned();
        let r = top(&mut h.m, &abs);
        assert_eq!(r.subtitle.as_deref(), Some("Open file"));
        assert_eq!(
            r.action,
            OmniAction::Navigate(crate::omni::address::file_url(&abs))
        );
        // `~` is the home folder; a relative name reads from the focused
        // terminal's folder.
        assert_eq!(
            top(&mut h.m, "~/my site/index.html").subtitle.as_deref(),
            Some("Open file")
        );
        assert_eq!(
            top(&mut h.m, "my site/index.html").subtitle.as_deref(),
            Some("Open file")
        );
        // A folder is an address too; a name that is not there is not.
        assert_eq!(
            top(&mut h.m, "my site").subtitle.as_deref(),
            Some("Open file")
        );
        assert_eq!(
            top(&mut h.m, "index.html").action,
            OmniAction::Navigate("https://index.html".into()),
            "no such file in this folder: a domain guess, as before"
        );
        assert!(matches!(
            top(&mut h.m, "/no/such/place now").action,
            OmniAction::Search(_)
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tab_scopes_and_unscoping_leaves() {
        let mut h = Harness::new();
        h.run("card.omnibox");
        h.m.omni_type("git");
        assert_eq!(
            h.m.omni_response().offer,
            Some(("github.com".into(), "GitHub".into()))
        );
        h.m.omni_tab();
        assert_eq!(h.m.omni.scope.as_deref(), Some("github.com"));
        assert_eq!(h.m.omni.query, "", "the field clears for the query");
        h.m.omni_unscope();
        assert!(h.m.omni.scope.is_none());
    }

    // A response for a query that has moved on must never reach the screen.
    #[test]
    fn a_stale_suggestion_response_is_dropped() {
        let mut h = Harness::new();
        h.m.config.browser.suggestions = true;
        h.run("card.omnibox");
        h.m.omni_type("ru");
        let first = h.m.omni.query_id;
        h.m.omni_type("rus");
        h.m.omni_suggestions(first, vec!["stale".into()]);
        assert!(h.m.omni.suggestions.is_empty());
        let current = h.m.omni.query_id;
        h.m.omni_suggestions(current, vec!["rust book".into()]);
        assert_eq!(h.m.omni.suggestions, vec!["rust book".to_string()]);
    }

    #[test]
    fn typing_asks_for_suggestions_only_when_the_setting_is_on() {
        let mut h = Harness::new();
        h.run("card.omnibox");
        h.m.omni_type("rust");
        assert!(!h
            .m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::FetchSuggestions { .. })));
        h.m.config.browser.suggestions = true;
        h.m.omni_type("rust h");
        assert!(h
            .m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::FetchSuggestions { .. })));
    }

    // Palette: the theme picker previews as the selection moves and puts the
    // old theme back on dismissal; use is recorded on run only.
    #[test]
    fn the_theme_picker_previews_and_restores() {
        let mut h = Harness::new();
        h.m.theme_names = vec!["A".into(), "B".into(), "Current".into()];
        h.m.theme_current = Some("Current".into());
        h.run("theme.pick");
        assert_eq!(h.m.palette.source, Some(Source::Themes));
        let items = h.m.palette_items(Source::Themes, &[]);
        assert_eq!(items[0].id, "Current", "the theme in force is listed first");
        assert_eq!(items[0].hint.as_deref(), Some("active"), "and says so");
        assert!(items[1..].iter().all(|i| i.hint.is_none()));
        h.m.palette_preview(Source::Themes, Some("A"));
        assert!(h.m.take_effects().contains(&Effect::LoadTheme("A".into())));
        // The preview makes A the theme in force; the rows must not move
        // under the highlight because of it (#67).
        h.m.theme_current = Some("A".into());
        let ids: Vec<String> =
            h.m.palette_items(Source::Themes, &[])
                .into_iter()
                .map(|i| i.id)
                .collect();
        assert_eq!(
            ids,
            ["Current", "A", "B"],
            "the order holds while previewing"
        );
        h.m.close_palette(false);
        assert!(h
            .m
            .take_effects()
            .contains(&Effect::LoadTheme("Current".into())));
        assert!(h.m.usage.is_empty());
        h.m.note_use(Source::Themes, "A");
        h.m.palette_run(Source::Themes, "A");
        assert!(h
            .m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::SaveSetting { path, .. } if path == "theme")));
        assert!(
            h.m.usage.is_empty(),
            "the theme list keeps its order, so a pick is not recorded (#72)"
        );
    }

    // A menu is muscle memory. The placement menu and the phantom's kind
    // picker keep the order they were designed in, and using them leaves
    // no record that could reorder them next time.
    #[test]
    fn menus_keep_their_order_and_record_no_use() {
        let mut h = Harness::new();
        assert!(Source::Placement.keeps_its_order());
        assert!(Source::SlotKind.keeps_its_order());
        assert!(
            !Source::Commands.keeps_its_order(),
            "hundreds of commands: recency helps"
        );
        assert!(
            Source::Themes.keeps_its_order(),
            "the active theme on top, then A to Z (#72)"
        );
        h.m.note_use(Source::Placement, "claude");
        h.m.note_use(Source::SlotKind, "browser");
        assert!(h.m.usage.is_empty(), "a menu choice is not remembered");
        h.m.note_use(Source::Commands, "canvas.zoom.in");
        assert_eq!(h.m.usage.len(), 1, "a command choice still is");
    }

    #[test]
    fn the_command_source_lists_every_command_but_the_palette_with_its_chord() {
        let mut h = Harness::new();
        // The ui syncs the platform table each frame; off the Mac the hint
        // is read through it (`Model::shown_chord`).
        h.m.sync_platform_keys();
        let labels: Vec<(&str, &str)> =
            h.r.all()
                .iter()
                .map(|c| (c.id.as_str(), c.label.as_str()))
                .collect();
        let items = h.m.palette_items(Source::Commands, &labels);
        assert!(items.iter().all(|i| i.id != "app.palette"));
        let close = items.iter().find(|i| i.id == "card.close").unwrap();
        // Spelled through the same labels and chord the app would show,
        // because what the key is CALLED is per platform and per setting
        // (`shortcuts::ModifierLabels`, `platform_keys.rs`); the question
        // here is that the hint is the chord for this command.
        let shown = h.m.shown_chord("cmd+w").unwrap();
        let expected = crate::shortcuts::format_chord(&shown, h.m.modifier_labels());
        assert_eq!(close.hint.as_deref(), Some(expected.as_str()));
    }

    // The emoji panel has one owner: our chord, our command, one effect
    // the frame turns into the call. Not a gpui binding, not macOS's own
    // handling, which between them made it work sometimes.
    #[test]
    fn the_emoji_panel_is_a_command_with_its_chord() {
        let mut h = Harness::new();
        let effects = h.run("app.emoji");
        assert!(effects
            .iter()
            .any(|e| matches!(e, Effect::ShowCharacterPalette)));
        assert_eq!(
            crate::keymap::default_keymap()
                .iter()
                .find(|(_, id)| id == "app.emoji")
                .map(|(c, _)| c.as_str()),
            Some("cmd+ctrl+space")
        );
    }

    #[test]
    fn full_screen_is_a_command_on_the_systems_chord() {
        let mut h = Harness::new();
        let effects = h.run("app.fullscreen");
        assert!(effects
            .iter()
            .any(|e| matches!(e, Effect::ToggleFullScreen)));
        assert_eq!(
            crate::keymap::default_keymap()
                .iter()
                .find(|(_, id)| id == "app.fullscreen")
                .map(|(c, _)| c.as_str()),
            Some("cmd+ctrl+f")
        );
    }

    // Switching back to a workspace lands on the card you were working
    // in there, not on whichever card was made first.
    #[test]
    fn a_workspace_remembers_which_card_was_focused() {
        let mut h = Harness::new();
        let ws1 = h.m.active_workspace.clone().unwrap();
        let first = h.focused().id.clone();
        h.run("card.new.terminal");
        let second = h.focused().id.clone();
        assert_ne!(first, second);
        // Working in the second card, leave for a new workspace.
        h.run("workspace.new");
        let ws2 = h.m.active_workspace.clone().unwrap();
        assert_ne!(ws1, ws2);
        assert_ne!(h.focused().id, second, "the new workspace has its own card");
        // And come back.
        h.m.show_workspace(&ws1);
        assert_eq!(
            h.focused().id,
            second,
            "back where we were, not on the first card"
        );
        // A remembered card that has since closed falls back to the first.
        h.m.show_workspace(&ws2);
        h.m.workspaces
            .iter_mut()
            .find(|w| w.id == ws1)
            .unwrap()
            .focused = Some("gone".into());
        h.m.show_workspace(&ws1);
        assert_eq!(h.focused().id, first);
    }

    // The palette is also the way to a card by name, across workspaces:
    // every card is a row, a card elsewhere says where, and Enter switches
    // there, focuses it and fits it, which is Cmd+1 once you have arrived.
    #[test]
    fn the_palette_lists_cards_and_workspaces_and_enter_goes_there() {
        use super::super::palette_state::{CARD_ROW, WORKSPACE_ROW};
        let mut h = Harness::new();
        let home_ws = h.m.active_workspace.clone().unwrap();
        let first = h.focused().id.clone();
        h.m.card_mut(&first).unwrap().title = "embers".into();
        h.run("workspace.new");
        let other_ws = h.m.active_workspace.clone().unwrap();
        assert_ne!(other_ws, home_ws);
        h.m.workspaces
            .iter_mut()
            .find(|w| w.id == other_ws)
            .unwrap()
            .name = "side".into();

        let labels: Vec<(&str, &str)> =
            h.r.all()
                .iter()
                .map(|c| (c.id.as_str(), c.label.as_str()))
                .collect();
        let items = h.m.palette_items(Source::Commands, &labels);
        let row = items
            .iter()
            .find(|i| i.id == format!("{CARD_ROW}{first}"))
            .expect("the card is a row");
        assert!(row.label.starts_with("Card: #1 embers"), "{}", row.label);
        assert!(
            row.label.contains("workspace 1") || row.label.contains("\u{b7}"),
            "a card elsewhere says which workspace: {}",
            row.label
        );
        assert!(
            items
                .iter()
                .any(|i| i.id == format!("{WORKSPACE_ROW}{home_ws}")),
            "the other workspace is a row"
        );
        assert!(
            !items
                .iter()
                .any(|i| i.id == format!("{WORKSPACE_ROW}{other_ws}")),
            "the one you are in is not: choosing it would do nothing"
        );

        h.m.palette_run(Source::Commands, &format!("{CARD_ROW}{first}"));
        assert_eq!(
            h.m.active_workspace.as_deref(),
            Some(home_ws.as_str()),
            "switched back"
        );
        assert_eq!(h.focused().id, first, "and focused it");
        assert!(
            h.m.take_effects()
                .iter()
                .any(|e| matches!(e, Effect::RunCommand(c) if c == "canvas.zoom.fitCard")),
            "and fitted it, as Cmd+1 would"
        );

        h.m.palette_run(Source::Commands, &format!("{WORKSPACE_ROW}{other_ws}"));
        assert_eq!(h.m.active_workspace.as_deref(), Some(other_ws.as_str()));
    }

    // An untitled editor's save asks where; the answer names the card and
    // the save then runs. Relative to the card's directory, `~` allowed.
    #[test]
    fn saving_an_untitled_editor_asks_for_a_path_then_saves() {
        let mut h = Harness::new();
        h.run("card.new.editor");
        let id = h.focused().id.clone();
        assert_eq!(h.focused().kind, crate::saved_layout::CardKind::Editor);
        assert!(h.focused().path.is_none());
        h.run("card.save");
        assert_eq!(h.m.prompt.label, "save as");
        assert!(!h
            .m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::Editor { .. })));
        let (pending, text) = h.m.prompt.settle(Some("notes/todo.md")).unwrap();
        // The directory is there, the file is not: a plain save.
        h.m.answer(pending, text, |p: &str| p.ends_with("/notes"));
        let card = h.m.card(&id).unwrap();
        assert!(card.path.as_deref().unwrap().ends_with("/notes/todo.md"));
        assert!(card.cwd.ends_with("/notes"));
        assert!(h.m.take_effects().iter().any(|e| matches!(
            e,
            Effect::Editor { card_id, action: EditorAction::Save } if card_id == &id
        )));
        // Named now: the next save goes straight through.
        h.run("card.save");
        assert!(!h.m.prompt.is_open());
    }

    #[test]
    fn go_to_line_asks_and_puts_the_number_on_the_card() {
        let mut h = Harness::new();
        h.run("card.new.editor");
        let id = h.focused().id.clone();
        h.run("editor.goToLine");
        assert_eq!(h.m.prompt.label, "go to line");
        let (pending, text) = h.m.prompt.settle(Some(" 42 ")).unwrap();
        h.m.answer(pending, text, |_| true);
        assert_eq!(h.m.card(&id).unwrap().line, Some(42));
        assert!(h.m.take_effects().iter().any(|e| matches!(
            e,
            Effect::Editor {
                action: EditorAction::GoToLine,
                ..
            }
        )));
        // Not a number: nothing happens.
        h.run("editor.goToLine");
        let (pending, text) = h.m.prompt.settle(Some("abc")).unwrap();
        h.m.answer(pending, text, |_| true);
        assert!(!h
            .m
            .take_effects()
            .iter()
            .any(|e| matches!(e, Effect::Editor { .. })));
    }

    // ----- resize to window (#585) -----------------------------------------

    /// Six portrait cards (the harness card is 69x80 cells), in a 3x2 block,
    /// all selected; the first stays focused.
    fn six_selected(h: &mut Harness) -> Vec<String> {
        for _ in 0..5 {
            h.run("card.new.terminal");
        }
        let ids: Vec<String> = h.m.cards.iter().map(|c| c.id.clone()).collect();
        h.m.set_focus(Some(&ids[0]));
        h.m.selection.extra = ids[1..].to_vec();
        ids
    }

    fn rect_of(h: &Harness, id: &str) -> crate::grid::Rect {
        h.m.card(id).unwrap().rect
    }

    fn none_overlap(h: &Harness) -> bool {
        let rs: Vec<_> = h.m.here().iter().map(|c| c.rect).collect();
        (0..rs.len())
            .all(|i| (i + 1..rs.len()).all(|j| !crate::layout::rects_overlap(rs[i], rs[j])))
    }

    #[test]
    fn resize_to_window_takes_the_windows_shape_for_one_card_and_keeps_its_corner() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        let before = h.focused().rect;
        h.run("card.size.window");
        let after = rect_of(&h, &id);
        assert_eq!((after.x, after.y), (before.x, before.y));
        assert_eq!((after.w, after.h), (1725., 1075.), "same width, 1.6 aspect");
        assert!((after.w / after.h - 1.6).abs() < 0.05);
    }

    #[test]
    fn resize_to_window_reflows_six_portrait_cards_into_a_grid_with_one_undo() {
        let mut h = Harness::new();
        let ids = six_selected(&mut h);
        let before: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        h.run("card.size.window");
        assert!(none_overlap(&h));
        // Three columns, two rows still: same row, same y; same column, same x.
        let r: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        for c in &r {
            assert_eq!((c.w, c.h), (1725., 1075.));
        }
        for i in 0..6 {
            for j in 0..6 {
                let (bi, bj) = (before[i], before[j]);
                if bi.y == bj.y {
                    assert_eq!(r[i].y, r[j].y, "same row stays a row");
                }
                if bi.x == bj.x {
                    assert_eq!(r[i].x, r[j].x, "same column stays a column");
                }
            }
        }
        // One Cmd+Z puts all six back.
        h.run("layout.undo");
        let back: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        assert_eq!(back, before);
    }

    #[test]
    fn resize_to_window_pushes_the_selection_clear_of_a_card_outside_it() {
        let mut h = Harness::new();
        let ids = six_selected(&mut h);
        let outsider = ids[5].clone();
        h.m.selection.extra = ids[1..5].to_vec();
        let kept = rect_of(&h, &outsider);
        h.run("card.size.window");
        assert!(none_overlap(&h));
        assert_eq!(rect_of(&h, &outsider), kept, "the outsider stays");
    }

    #[test]
    fn resize_to_window_keeps_a_group_frame_around_its_cards_and_clear_of_others() {
        let mut h = Harness::new();
        let ids = six_selected(&mut h);
        let g = h.m.add_group("pair");
        for i in [0, 1] {
            h.m.card_mut(&ids[i]).unwrap().group_id = Some(g.clone());
        }
        // Known ceiling: a selection that is only PART of the canvas can leave
        // a group's bounding frame around an outsider (the sweep reads cards,
        // not frames); with everything selected the frame stays clear.
        h.run("card.size.window");
        assert!(none_overlap(&h));
        let ws = h.m.card(&ids[0]).unwrap().workspace_id.clone();
        let frame = h.m.group_frame(&g, &ws).unwrap();
        for i in [0, 1] {
            let c = rect_of(&h, &ids[i]);
            assert!(frame.x <= c.x && frame.y <= c.y);
            assert!(frame.x + frame.w >= c.x + c.w && frame.y + frame.h >= c.y + c.h);
        }
        for id in &ids[2..] {
            assert!(
                !crate::layout::rects_overlap(frame, rect_of(&h, id)),
                "frame {frame:?} is clear of {:?}; a {:?}, b {:?}",
                rect_of(&h, id),
                rect_of(&h, &ids[0]),
                rect_of(&h, &ids[1])
            );
        }
    }

    #[test]
    fn resize_to_window_never_touches_another_workspace_or_a_maximised_card() {
        let mut h = Harness::new();
        let first = h.focused().id.clone();
        h.run("workspace.new");
        h.run("card.new.terminal");
        let there = h.focused().id.clone();
        let there_rect = rect_of(&h, &there);
        h.run("workspace.prev");
        h.m.set_focus(Some(&first));
        h.run("card.size.window");
        assert_eq!(rect_of(&h, &there), there_rect);
        // Maximised: refused with a reason, nothing changes.
        let at = rect_of(&h, &first);
        h.m.selection.maximized = true;
        h.run("card.size.window");
        assert_eq!(rect_of(&h, &first), at);
        assert!(h
            .m
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("maximised")));
    }

    #[test]
    fn resize_to_window_is_a_row_of_the_size_picker_and_says_when_nothing_changes() {
        let mut h = Harness::new();
        let ids = six_selected(&mut h);
        h.run("card.size");
        let rows = h.m.palette_items(Source::Sizes, &[]);
        let ids_in_menu: Vec<_> = rows.iter().map(|r| r.id.as_str()).collect();
        assert!(ids_in_menu.contains(&"window"));
        h.m.palette_run(Source::Sizes, "window");
        assert!(none_overlap(&h));
        assert_eq!(rect_of(&h, &ids[0]).h, 1075.);
        h.m.notice = None;
        h.m.palette_run(Source::Sizes, "window");
        assert!(h.m.notice.as_deref().is_some_and(|n| n.contains("already")));
    }

    // ----- default size for the selection ----------------------------------

    #[test]
    fn default_size_takes_the_whole_selection_back_in_one_undo_step() {
        let mut h = Harness::new();
        let ids = six_selected(&mut h);
        let start: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        h.run("card.size.window");
        let shaped: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        assert_ne!(shaped, start);
        h.run("card.size.default");
        let back: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        assert_eq!(back, start, "the lattice and the 69x80 size return");
        assert!(none_overlap(&h));
        h.run("layout.undo");
        let undone: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        assert_eq!(undone, shaped, "one step");
        // Already there: says so.
        h.run("card.size.default");
        h.m.notice = None;
        h.run("card.size.default");
        assert!(h
            .m
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("already the default size")));
    }

    // The picker's "Full: the default size" (and the other fraction rows)
    // acted on the one active card, so with several selected only one grew.
    #[test]
    fn a_size_row_of_the_picker_takes_every_selected_card_in_one_undo_step() {
        let mut h = Harness::new();
        let ids = six_selected(&mut h);
        h.m.palette_run(Source::Sizes, "quarter");
        let quarter: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        let default = h.m.default_size();
        assert!(quarter.iter().all(|r| r.w < default.w && r.h < default.h));
        assert!(none_overlap(&h));
        h.m.palette_run(Source::Sizes, "full");
        for id in &ids {
            let r = rect_of(&h, id);
            assert_eq!((r.w, r.h), (default.w, default.h), "{id}");
        }
        assert!(none_overlap(&h));
        h.run("layout.undo");
        let back: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        assert_eq!(back, quarter, "one step");
    }

    #[test]
    fn default_size_works_for_one_card_and_is_a_picker_row() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.m.palette_run(Source::Sizes, "quarter");
        assert!(rect_of(&h, &id).w < 1725.);
        h.run("card.size");
        let rows = h.m.palette_items(Source::Sizes, &[]);
        let row = rows.iter().find(|r| r.id == "default").expect("the row");
        assert_eq!(row.label, super::super::window_fit_cmd::DEFAULT_ROW.1);
        h.m.palette_run(Source::Sizes, "default");
        let r = rect_of(&h, &id);
        assert_eq!((r.w, r.h), (1725., 2000.));
    }

    #[test]
    fn default_size_keeps_clear_of_outsiders_groups_other_workspaces_and_maximise() {
        let mut h = Harness::new();
        let ids = six_selected(&mut h);
        // The outsider is the last card; the pair is a group.
        let outsider = ids[5].clone();
        h.m.selection.extra = ids[1..5].to_vec();
        let g = h.m.add_group("pair");
        for i in [0, 1] {
            h.m.card_mut(&ids[i]).unwrap().group_id = Some(g.clone());
        }
        h.run("card.size.window");
        let kept = rect_of(&h, &outsider);
        h.run("card.size.default");
        assert!(none_overlap(&h));
        assert_eq!(rect_of(&h, &outsider), kept);
        // Maximised refuses.
        let at = rect_of(&h, &ids[0]);
        h.m.selection.maximized = true;
        h.m.notice = None;
        h.run("card.size.window");
        h.run("card.size.default");
        assert_eq!(rect_of(&h, &ids[0]), at);
        assert!(h
            .m
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("maximised")));
        h.m.selection.maximized = false;
        // Another workspace is never touched.
        h.run("workspace.new");
        h.run("card.new.terminal");
        let there = h.focused().id.clone();
        h.m.palette_run(Source::Sizes, "quarter");
        let there_rect = rect_of(&h, &there);
        h.run("workspace.prev");
        h.m.set_focus(Some(&ids[0]));
        h.run("card.size.default");
        assert_eq!(rect_of(&h, &there), there_rect);
    }

    // ----- custom size ------------------------------------------------------

    /// Enter in the open prompt with `text`.
    fn answer_prompt(h: &mut Harness, text: &str) {
        let (pending, answer) = h.m.prompt.settle(Some(text)).expect("a prompt was open");
        h.m.answer(pending, answer, |_| true);
    }

    // #668: a page that sends a browser card to `slack://...` is asked about,
    // and the app opens only after a yes. A web link, and the same link twice
    // in a row, are not a second question.
    #[test]
    fn an_app_link_is_asked_about_and_opens_only_after_a_yes() {
        let mut h = Harness::new();
        let url = "slack://T03NP0LMH7D/magic-login/1?id=2".to_string();
        h.m.queue_app_link(url.clone());
        h.m.queue_app_link(url.clone());
        h.m.queue_app_link("https://example.com".into());
        assert_eq!(h.m.app_links.len(), 1, "one link, not a web one, not twice");
        h.m.tick(1.);
        assert!(h.m.prompt.is_open());
        assert!(h.m.prompt.label.starts_with("open slack://T03NP0LMH7D"));
        assert!(
            !h.m.effects
                .iter()
                .any(|e| matches!(e, Effect::OpenAppLink(_))),
            "nothing opens before the answer"
        );
        answer_prompt(&mut h, "");
        assert!(h.m.effects.contains(&Effect::OpenAppLink(url)));
    }

    #[test]
    fn a_no_opens_nothing_and_a_second_link_waits_for_the_first_question() {
        let mut h = Harness::new();
        h.m.queue_app_link("mailto:a@b.c".into());
        h.m.queue_app_link("tel:+905551112233".into());
        h.m.tick(1.);
        assert!(h.m.prompt.label.contains("mailto:a@b.c"));
        h.m.tick(2.);
        assert!(
            h.m.prompt.label.contains("mailto:a@b.c"),
            "the open question stays until it is answered"
        );
        let (pending, answer) = h.m.prompt.settle(None).expect("a prompt was open");
        h.m.answer(pending, answer, |_| true);
        assert!(!h
            .m
            .effects
            .iter()
            .any(|e| matches!(e, Effect::OpenAppLink(_))));
        h.m.tick(3.);
        assert!(
            h.m.prompt.label.contains("tel:+905551112233"),
            "the next one is asked"
        );
    }

    #[test]
    fn custom_size_opens_a_prompt_that_starts_from_the_default_then_the_last_value() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.run("card.size.custom");
        assert!(h.m.prompt.is_open());
        assert_eq!(
            h.m.prompt.label,
            "Custom size: width x height in grid squares"
        );
        assert_eq!(h.m.prompt.value, "69x80", "the default size from settings");
        answer_prompt(&mut h, "60 x 90");
        let r = rect_of(&h, &id);
        assert_eq!((r.w, r.h), (1500., 2250.));
        let note = h.m.notice.clone().unwrap();
        assert!(
            note.contains("60x90") && note.contains("1500 x 2250 px"),
            "{note}"
        );
        h.run("card.size.custom");
        assert_eq!(h.m.prompt.value, "60x90", "the last custom value");
        // Also reached from the picker row.
        h.m.prompt.settle(None);
        h.run("card.size");
        let rows = h.m.palette_items(Source::Sizes, &[]);
        let row = rows.iter().find(|r| r.id == "custom").expect("the row");
        assert_eq!(row.label, super::super::window_fit_cmd::CUSTOM_ROW.1);
        h.m.palette_run(Source::Sizes, "custom");
        assert!(h.m.prompt.is_open());
    }

    #[test]
    fn custom_size_escape_changes_nothing_and_bad_input_keeps_the_prompt_with_the_reason() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        let before = rect_of(&h, &id);
        h.run("card.size.custom");
        h.m.prompt.settle(None);
        assert_eq!(rect_of(&h, &id), before);
        assert!(h.m.custom_size_last.is_none(), "a cancel remembers nothing");
        for (typed, why) in [
            ("sixty", "not a number"),
            ("60", "two numbers"),
            ("0x80", "more than zero"),
            ("-3 80", "more than zero"),
            ("500x80", "at most 400"),
        ] {
            h.run("card.size.custom");
            answer_prompt(&mut h, typed);
            assert!(h.m.prompt.is_open(), "{typed}: asks again");
            assert_eq!(
                h.m.prompt.value, typed,
                "the typed text is kept for the fix"
            );
            assert!(
                h.m.notice.as_deref().is_some_and(|n| n.contains(why)),
                "{typed}"
            );
            assert_eq!(rect_of(&h, &id), before);
            h.m.prompt.settle(None);
        }
    }

    #[test]
    fn custom_size_below_the_minimum_is_clamped_with_a_notice_and_the_same_size_says_so() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        h.run("card.size.custom");
        answer_prompt(&mut h, "2,2");
        let r = rect_of(&h, &id);
        assert_eq!(
            (r.w, r.h),
            (crate::resize::MIN_CARD_W, crate::resize::MIN_CARD_H)
        );
        assert!(h.m.notice.as_deref().is_some_and(|n| n.contains("minimum")));
        h.run("card.size.custom");
        answer_prompt(&mut h, "8x4");
        assert!(h
            .m
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("already that size")));
    }

    #[test]
    fn custom_size_reflows_the_selection_in_one_undo_step_and_keeps_the_rules() {
        let mut h = Harness::new();
        let ids = six_selected(&mut h);
        let start: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        h.run("card.size.custom");
        answer_prompt(&mut h, "60x30");
        assert!(none_overlap(&h));
        for i in &ids {
            let r = rect_of(&h, i);
            assert_eq!((r.w, r.h), (1500., 750.));
        }
        h.run("layout.undo");
        let back: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        assert_eq!(back, start, "one step");
        // An unselected card stays; a maximised card refuses before asking.
        let outsider = ids[5].clone();
        h.m.selection.extra = ids[1..5].to_vec();
        let kept = rect_of(&h, &outsider);
        h.run("card.size.custom");
        answer_prompt(&mut h, "100x80");
        assert!(none_overlap(&h));
        assert_eq!(rect_of(&h, &outsider), kept);
        h.m.selection.maximized = true;
        h.m.prompt.settle(None);
        h.m.notice = None;
        h.run("card.size.custom");
        assert!(!h.m.prompt.is_open());
        assert!(h
            .m
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("maximised")));
    }

    /// Three cards, the first sized by "Custom size…" to `squares`; returns
    /// the ids with the first focused and alone in the selection.
    fn three_with_first_sized(h: &mut Harness, squares: &str) -> Vec<String> {
        h.run("card.new.terminal");
        h.run("card.new.terminal");
        let ids: Vec<String> = h.m.cards.iter().map(|c| c.id.clone()).collect();
        h.m.set_focus(Some(&ids[0]));
        h.m.selection.extra.clear();
        h.run("card.size.custom");
        answer_prompt(h, squares);
        ids
    }

    #[test]
    fn copy_size_then_paste_on_another_card_gives_it_the_width_and_height() {
        let mut h = Harness::new();
        let ids = three_with_first_sized(&mut h, "40x30");
        h.run("card.size.copy");
        assert_eq!(
            h.m.copied_size,
            Some(crate::grid::Size { w: 1000., h: 750. })
        );
        h.m.set_focus(Some(&ids[1]));
        let before = rect_of(&h, &ids[1]);
        h.run("card.size.paste");
        let after = rect_of(&h, &ids[1]);
        assert_eq!((after.w, after.h), (1000., 750.));
        // The resize rows' rule (`window_fit.rs`): one gap right of the card
        // on its left, which shrank first, so it is pulled in; same row.
        let left = rect_of(&h, &ids[0]);
        assert_eq!(after.x, left.x + left.w + h.m.gap());
        assert_eq!(after.y, before.y);
        assert!(none_overlap(&h));
    }

    #[test]
    fn paste_size_sizes_every_card_of_a_selection_and_undoes_in_one_step() {
        let mut h = Harness::new();
        let ids = six_selected(&mut h);
        h.m.selection.extra.clear();
        h.run("card.size.custom");
        answer_prompt(&mut h, "30x20");
        h.run("card.size.copy");
        let start: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        h.m.set_focus(Some(&ids[1]));
        h.m.selection.extra = ids[2..].to_vec();
        h.run("card.size.paste");
        for i in &ids[1..] {
            let r = rect_of(&h, i);
            assert_eq!((r.w, r.h), (750., 500.), "{i}");
        }
        assert!(none_overlap(&h));
        h.run("layout.undo");
        let back: Vec<_> = ids.iter().map(|i| rect_of(&h, i)).collect();
        assert_eq!(back, start, "one undo step restores every card");
    }

    #[test]
    fn paste_size_with_nothing_copied_does_nothing_and_is_greyed() {
        let mut h = Harness::new();
        let id = h.focused().id.clone();
        let before = rect_of(&h, &id);
        assert!(!h.m.command_enabled("card.size.paste"));
        assert!(h.m.command_enabled("card.size.copy"));
        assert!(
            h.m.command_enabled("card.new.terminal"),
            "unlisted: enabled"
        );
        h.run("card.size.paste");
        assert_eq!(rect_of(&h, &id), before);
        assert!(h.m.notice.is_none(), "silent");
        // A palette pick of the greyed row runs nothing.
        h.m.effects.clear();
        h.m.palette_run(Source::Commands, "card.size.paste");
        assert!(!h
            .m
            .effects
            .iter()
            .any(|e| matches!(e, Effect::RunCommand(_))));
        h.run("card.size.copy");
        assert!(h.m.command_enabled("card.size.paste"));
        assert!(h.m.key_context().size_copied);
        h.m.palette_run(Source::Commands, "card.size.paste");
        assert!(h
            .m
            .effects
            .iter()
            .any(|e| matches!(e, Effect::RunCommand(c) if c == "card.size.paste")));
    }

    #[test]
    fn paste_size_that_would_overlap_a_card_reflows_the_pasted_card_only() {
        let mut h = Harness::new();
        let ids = three_with_first_sized(&mut h, "200x160");
        h.run("card.size.copy");
        h.m.set_focus(Some(&ids[1]));
        let others: Vec<_> = [&ids[0], &ids[2]].iter().map(|i| rect_of(&h, i)).collect();
        h.run("card.size.paste");
        let r = rect_of(&h, &ids[1]);
        assert_eq!((r.w, r.h), (5000., 4000.));
        assert!(none_overlap(&h), "never lands over another card");
        let kept: Vec<_> = [&ids[0], &ids[2]].iter().map(|i| rect_of(&h, i)).collect();
        assert_eq!(kept, others, "the cards not pasted on stay where they are");
    }

    #[test]
    fn copy_and_paste_size_labels_ask_for_nothing_more() {
        let h = Harness::new();
        for (id, label) in [
            ("card.size.copy", "Card: copy size"),
            ("card.size.paste", "Card: paste size"),
        ] {
            assert_eq!(h.r.get(id).map(|c| c.label.as_str()), Some(label));
        }
    }
}
