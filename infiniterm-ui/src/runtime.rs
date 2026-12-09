//! Startup and the per-frame plumbing: the config directory read and its
//! defaults rewritten, themes seeded and listed, the layout loaded, the
//! backend started; then, every frame, the backend's channels drained into
//! the model, the effects performed, the layout saved on a debounce, the
//! staleness sweep. Port of the async parts of `App.svelte`,
//! `settings.svelte.ts`, `theme.svelte.ts` and `persistence.svelte.ts`.
use crate::{now_ms, AppView, Glide, SAVE_DEBOUNCE_MS};
use gpui::FocusHandle;
use infiniterm_core::app::Backend;
use infiniterm_core::commands::CommandRegistry;
use infiniterm_core::config_files::{config_migrate, config_read, config_write, ConfigFile};
use infiniterm_core::grid::Size;
use infiniterm_core::itermcolors::{is_complete_theme, parse_iterm_colors};
use infiniterm_core::keymap::{default_keymap, render_keybindings_default};
use infiniterm_core::model::register::{describe_context, register_commands, run_with_effects};
use infiniterm_core::model::settings_in::{EMPTY_KEYBINDINGS, EMPTY_SETTINGS};
use infiniterm_core::model::Effect;
use infiniterm_core::paths::{home_dir, socket_path};

/// Something dropped or pasted into a joined card that has to reach the host
/// before its program can read it (#556).
pub enum HostItem {
    /// A file or folder on this Mac.
    Path(std::path::PathBuf),
    /// A clipboard image: its bytes and the extension its format has.
    Image { ext: String, bytes: Vec<u8> },
}

/// A transfer that ended: the host's paths in the order sent, or why not.
/// Joining is unix-only, so nothing makes one elsewhere.
#[cfg(unix)]
pub struct HostDrop {
    pub card: String,
    pub result: Result<Vec<String>, String>,
}
use infiniterm_core::settings_doc::default_settings_text;
use infiniterm_core::themes_files::{ensure_themes_dir, list_themes, read_theme};
use std::path::PathBuf;

/// Every five seconds: frequent enough for a sixty-second window.
const SWEEP_MS: f64 = 5000.;

impl AppView {
    pub fn new(focus: FocusHandle, scale_factor: f32) -> AppView {
        let mut registry = CommandRegistry::new(|line| {
            eprintln!("[infiniterm] {line}");
            // Every command that runs, however it was asked for, for
            // `ift usage` (usage_log.rs). Local only.
            if let Some(id) = line.strip_prefix("cmd ").and_then(|r| r.split(' ').next()) {
                let _ = infiniterm_core::usage_log::record(
                    &infiniterm_core::paths::usage_log_path(),
                    id,
                    crate::now_ms() as u64,
                );
            }
        });
        register_commands(&mut registry);
        registry.set_context(describe_context);
        // The settings are read here rather than in `startup`, which runs
        // later: the backend has to exist before the first card does, and
        // which backend it is cannot be changed afterwards.
        let (term_backend, session_buffer_mib) = startup_terminal();
        let mut model = infiniterm_core::model::Model::new();
        model.host_label = computer_name();
        AppView {
            model,
            registry,
            backend: Backend::start(&socket_path(), term_backend, session_buffer_mib),
            animator: crate::Animator::new(),
            chrome: crate::Chrome::default_chrome(),
            bodies: Default::default(),
            decoys: Default::default(),
            focus,
            composing: None,
            updater: None,
            build: None,
            reveal_on_release: None,
            label_hits: Vec::new(),
            on_screen: Default::default(),
            show_character_palette: false,
            pan: None,
            scroll_nav: Default::default(),
            left_on_canvas: false,
            middle_press: None,
            marquee: None,
            crowded: false,
            gesture: None,
            tab_bounds: Default::default(),
            drop_tab: None,
            tabs_scroll: gpui::ScrollHandle::new(),
            tabs_scrolled_to: Default::default(),
            body_drag: None,
            hover_body: None,
            hover_edge: None,
            context_menu: None,
            download_readout: None,
            prompt_field: Default::default(),
            query_field: Default::default(),
            shortcuts_field: Default::default(),
            shortcuts_index: 0,
            pick_request: None,
            join: None,
            last_agents: String::new(),
            join_updates: None,
            join_sizes: None,
            viewer_sizes: Default::default(),
            #[cfg(unix)]
            host_files: None,
            #[cfg(unix)]
            host_config: None,
            #[cfg(unix)]
            join_opens: None,
            #[cfg(unix)]
            uplink: None,
            #[cfg(unix)]
            host_drops: std::sync::mpsc::channel(),
            join_results: std::sync::mpsc::channel(),
            viewer: false,
            viewer_poke: false,
            #[cfg(unix)]
            canvas_rx: None,
            read_requests: vec![],
            shortcuts_scroll: gpui::ScrollHandle::new(),
            whats_new_body: None,
            omni_field: crate::field::Field::default(),
            find_field: crate::field::Field::default(),
            redraw: false,
            window_bg: None,
            window_titled: false,
            keycast_on: false,
            keycasts: Vec::new(),
            last_paint_ms: 0.,
            clipboard_out: None,
            live_sessions: vec![],
            prompt_was_open: false,
            prompt_serial: 0,
            suggestions: std::sync::mpsc::channel(),
            samples: vec![],
            mouse: infiniterm_core::grid::Point { x: 0., y: 0. },
            seeded: false,
            save_due: None,
            history_due: None,
            last_sweep: now_ms(),
            glides: Default::default(),
            marked: Default::default(),
            body_sizes: Default::default(),
            icon_files: Default::default(),
            timing: (0., 0., 0, 0.),
            window_seen: None,
            window_save_due: None,
            frame_rate: Default::default(),
            themes_dir: PathBuf::new(),
            backgrounds_dir: AppView::bundled_backgrounds(),
            paste_request: None,
            extracted: Default::default(),
            extracted_size: Default::default(),
            extract_request: None,
            settings_window: None,
            settings_request: false,
            settings_gen: 0,
            settings_gen_drawn: 0,
            #[cfg(not(target_os = "macos"))]
            title_press: None,
            menu_anchor: (0., 0.),
            menu_pending: None,
            background: Default::default(),
            scale_factor,
            reduce_motion: false,
            scheduler: Default::default(),
            ledger: Default::default(),
            palette: infiniterm_term::palette::Palette::default_palette(),
        }
    }

    pub fn run_command(&mut self, id: &str) {
        run_with_effects(&mut self.model, &self.registry, id);
        self.perform_effects();
    }

    /// Something to draw a theme's colours from, in the order a build is
    /// most likely to have one: where this build ships them, then the
    /// reference checkout somebody developing has beside this repo.
    ///
    /// The 521 schemes live in the archived Tauri app
    /// (`ekinertac/infiniterm-tauri`), not in this repo, which is why the
    /// second rung is a path into a sibling checkout rather than an asset
    /// directory. `tools/bundle.sh` copies them into the Mac bundle from
    /// there; a Windows release will put them beside the exe, which is the
    /// first rung's Windows half and is also why a debug build on Windows
    /// finds nothing until that checkout exists.
    fn bundled_themes() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let shipped = infiniterm_core::paths::shipped_resource(
            exe.parent()?,
            "themes",
            cfg!(target_os = "macos"),
        );
        if shipped.is_dir() {
            return Some(shipped);
        }
        let dev = home_dir().join("Code/infiniterm-tauri/src-tauri/resources/themes");
        dev.is_dir().then_some(dev)
    }

    /// The release's `backgrounds` (the Mac bundle's, or beside the binary
    /// in the Windows folder and the Linux tarball), else this checkout's
    /// while developing.
    fn bundled_backgrounds() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let shipped = infiniterm_core::paths::shipped_resource(
            exe.parent()?,
            "backgrounds",
            cfg!(target_os = "macos"),
        );
        if shipped.is_dir() {
            return Some(shipped);
        }
        let dev = home_dir().join("Code/infiniterm/assets/backgrounds");
        dev.is_dir().then_some(dev)
    }

    fn load_theme(&mut self, name: &str) {
        match read_theme(&self.themes_dir, name) {
            Ok(xml) => {
                let theme = parse_iterm_colors(&xml);
                if !is_complete_theme(&theme) {
                    eprintln!("[infiniterm] theme \"{name}\" is missing colours; ignoring");
                    return;
                }
                self.chrome.apply_theme(&theme);
                self.refresh_palette();
                self.model.theme_current = Some(name.to_string());
                // With hundreds of schemes installed, the name is the only way
                // to know which one you just landed on.
                self.model.notify(name);
            }
            Err(e) => eprintln!("[infiniterm] could not load theme \"{name}\": {e}"),
        }
    }

    /// The terminal palette: the theme with the editor's selection colours,
    /// so terminals and editors select alike.
    pub fn refresh_palette(&mut self) {
        let hex3 = |s: &str| {
            crate::chrome::hex(s).map(|_| {
                let h = s.trim_start_matches('#');
                let v = u32::from_str_radix(h, 16).unwrap_or(0);
                [(v >> 16) as u8, (v >> 8) as u8, v as u8]
            })
        };
        self.palette = match &self.chrome.theme {
            Some(theme) => infiniterm_term::palette::Palette::from_theme(
                theme,
                hex3(&self.model.config.editor.selection_color),
                hex3(&self.model.config.editor.selection_text_color),
                hex3(&self.model.config.terminal.cursor_color),
            ),
            None => infiniterm_term::palette::Palette::default_palette(),
        };
    }

    pub fn terminal_for_pane(
        &mut self,
        pane: infiniterm_core::backend::PaneId,
    ) -> Option<&mut crate::terminal_body::TerminalBody> {
        let Some(id) = self
            .model
            .cards
            .iter()
            .find(|c| c.pane_id == Some(pane))
            .map(|c| c.id.clone())
        else {
            return self.decoy_for_pane(pane);
        };
        self.bodies
            .get_mut(&id)?
            .as_any_mut()
            .downcast_mut::<crate::terminal_body::TerminalBody>()
    }

    fn refresh_themes(&mut self) {
        self.model.theme_names = list_themes(&self.themes_dir);
    }

    /// Reads `ui-themes/<name>.json` into the model and redraws what the look
    /// drives. A missing file is told to the model, which keeps the look you
    /// had unless the name is `default`.
    pub fn load_ui_theme(&mut self, name: &str) {
        let text = infiniterm_core::config_files::ui_theme_read(name);
        self.model.apply_ui_theme_text(name, text.as_deref());
        self.after_look_change();
    }

    /// What follows a change of the look: the chrome's typeface and canvas
    /// colour (the rest of the look is read from the model each frame).
    fn after_look_change(&mut self) {
        self.chrome.apply_ui_typography(&self.model.config.ui);
        self.chrome
            .apply_ui_canvas(self.model.ui_theme.canvas.as_deref());
        self.redraw = true;
    }

    /// The snippets folder into the model, as the picker opens. A missing
    /// folder is made and seeded: with the entries of the day-old
    /// `snippets.json` when there is one (left in place, never rewritten),
    /// else with the examples, so "Edit snippets…" opens files that show
    /// the shape. A file that cannot be read as text is skipped and logged.
    fn refresh_snippets(&mut self) {
        use infiniterm_core::config_files::{config_read, snippets_dir, ConfigFile};
        use infiniterm_core::snippets;
        let dir = snippets_dir();
        if !dir.is_dir() {
            let seed: Vec<(String, String)> =
                match config_read(ConfigFile::Snippets).map(|json| snippets::from_json(&json)) {
                    Some(Ok(files)) => files,
                    Some(Err(e)) => {
                        self.model
                            .log(format!("[snippets] snippets.json not moved: {e}"));
                        vec![]
                    }
                    None => snippets::EXAMPLES
                        .iter()
                        .map(|(n, t)| (n.to_string(), t.to_string()))
                        .collect(),
                };
            let written = std::fs::create_dir_all(&dir).and_then(|()| {
                seed.iter()
                    .try_for_each(|(name, text)| std::fs::write(dir.join(name), text))
            });
            if let Err(e) = written {
                self.model
                    .log(format!("[snippets] could not seed {}: {e}", dir.display()));
            }
        }
        let mut files = vec![];
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            match std::fs::read_to_string(&path) {
                Ok(text) => files.push((name, text)),
                Err(e) => self.model.log(format!("[snippets] {name} skipped: {e}")),
            }
        }
        self.model.snippets = snippets::collect(files);
    }

    /// A snippet into a card the way Cmd+V goes: the terminal's paste path
    /// (bracketed when the program asked), any other body's `insert_text`.
    /// A masked or displaced card has no live body and gets nothing.
    pub(crate) fn paste_text(&mut self, card_id: &str, text: &str) {
        let Some(body) = self.live_body(card_id) else {
            return;
        };
        match body
            .as_any_mut()
            .downcast_mut::<crate::terminal_body::TerminalBody>()
        {
            Some(t) => t.paste_text(text),
            None => body.insert_text(text),
        }
        self.flush_writes();
        self.redraw = true;
    }

    /// The one-shot work the model queued. `RunCommand` never reaches here:
    /// `run_with_effects` consumes it.
    pub fn perform_effects(&mut self) {
        let now = now_ms();
        for effect in self.model.take_effects() {
            match effect {
                Effect::AnimatePan { x, y } => self.animator.pan(
                    &mut self.model.viewport,
                    infiniterm_core::grid::Point { x, y },
                    now,
                ),
                Effect::AnimateZoom {
                    scale,
                    anchor_world,
                    anchor_screen,
                } => self.animator.zoom(
                    &mut self.model.viewport,
                    scale,
                    anchor_world,
                    anchor_screen,
                    now,
                ),
                Effect::AnimateFit(to) => self.animator.fit(&mut self.model.viewport, to, now),
                Effect::CancelAnimation => self.animator.cancel(),
                Effect::FetchSuggestions { query_id, query } => {
                    let tx = self.suggestions.0.clone();
                    // Off the UI thread: curl's worst case is the timeout,
                    // and a frame must never wait on a name lookup.
                    std::thread::spawn(move || {
                        let items = fetch_suggestions(&query);
                        let _ = tx.send((query_id, items));
                    });
                }
                Effect::KillPane(pane) => self.backend.pty.kill(pane),
                // A parked card reopened: the session keeps running and is
                // listed as live, so its new body adopts it and the ring's
                // replay redraws what it missed (`reconcile_terminals`).
                Effect::ReleasePane(pane) => {
                    let session = self.backend.pty.session_id(pane);
                    if self.backend.pty.release(pane) {
                        if let Some(s) = session {
                            self.live_sessions.push(s);
                        }
                    }
                }
                Effect::KillAllPanes => self.backend.pty.kill_all(),
                Effect::ClearPane(pane) => {
                    if let Some(body) = self.terminal_for_pane(pane) {
                        body.grid.clear();
                    }
                }
                Effect::RedrawPane(pane) => {
                    let (cols, rows) = self
                        .terminal_for_pane(pane)
                        .map(|b| (b.cols(), b.rows()))
                        .unwrap_or((0, 0));
                    if self.backend.pty.redraw(pane, cols, rows)
                        == infiniterm_core::backend::Redraw::Rejoin
                    {
                        // A viewer's card: its connection is gone on purpose.
                        // The card is read as one waiting for a session (no
                        // pane), the grid stays as it is until the new
                        // join's replay resets it (`reconcile_terminals`).
                        let id = self
                            .model
                            .cards
                            .iter()
                            .find(|c| c.pane_id == Some(pane))
                            .map(|c| c.id.clone());
                        if let Some(id) = id {
                            if let Some(c) = self.model.card_mut(&id) {
                                c.pane_id = None;
                            }
                            if let Some(body) = self.bodies.get_mut(&id).and_then(|b| {
                                b.as_any_mut()
                                    .downcast_mut::<crate::terminal_body::TerminalBody>()
                            }) {
                                body.pane = None;
                                body.lost =
                                    Some(crate::terminal_body::LostLink::redraw(crate::now_ms()));
                                body.mark_dirty();
                            }
                        }
                    }
                }
                Effect::WritePane(pane, bytes) => self.backend.pty.write(pane, &bytes),
                Effect::DraftDelete(id) => {
                    let _ = infiniterm_core::files::draft_delete(&id);
                }
                Effect::WindowColor { color, save } => {
                    // The title bar reads the model; the Dock tile is ours.
                    match color {
                        Some(c) => crate::instance_icon::set_badge(c),
                        None => crate::instance_icon::clear_badge(),
                    }
                    // A remote window keeps its colour in its folder; a local
                    // one was saved by the model, as a setting.
                    if self.model.remote.is_some() {
                        use infiniterm_core::model::WindowColorSave as Save;
                        let dir = infiniterm_core::paths::app_support_dir();
                        let saved = match (save, color) {
                            (Save::Save, Some(c)) => {
                                infiniterm_core::remote_identity::save_color(&dir, Some(c))
                            }
                            (Save::Forget, _) => {
                                infiniterm_core::remote_identity::save_color(&dir, None)
                            }
                            _ => Ok(()),
                        };
                        if let Err(e) = saved {
                            self.model.notify(format!("could not save the colour: {e}"));
                        }
                    }
                }
                // `ui.icon`: the Dock picture; the badge stays over it.
                Effect::AppIcon(icon) => crate::instance_icon::set_base(icon),
                Effect::ReadCard {
                    request_id,
                    card_id,
                    last,
                    scrollback,
                    ansi,
                } => {
                    // Answered by the poll timer after the card's pending
                    // output is parsed (`answer_reads`), not here: a window
                    // that is not drawing has not parsed it.
                    self.read_requests.push(crate::terminals::ReadRequest {
                        request_id,
                        card_id,
                        last,
                        scrollback,
                        ansi,
                    });
                }
                Effect::CliReply { id, ok, text } => {
                    self.backend.cli.reply(id, ok, text);
                }
                Effect::MarkSwap(rects) => {
                    for (id, from) in rects {
                        self.marked.insert(id, from);
                    }
                }
                Effect::OpenUrl(url) => {
                    if let Err(e) = infiniterm_core::links_fs::open_url(&url) {
                        self.model.notify(format!("could not open {url}"));
                        eprintln!("[infiniterm] {e}");
                    }
                }
                // An app link the person said yes to (#668). `open` is waited
                // for, so a scheme no app owns is said, not silent.
                Effect::OpenSettingsWindow => self.settings_request = true,
                Effect::OpenAppLink(url) => {
                    let scheme = infiniterm_core::app_link::scheme(&url).unwrap_or_default();
                    if let Err(e) = infiniterm_core::links_fs::open_app_link(&url) {
                        self.model
                            .notify(format!("no app on this Mac opens {scheme} links"));
                        eprintln!("[infiniterm] {url}: {e}");
                    }
                }
                // The settings in a joined window are the host's, shown
                // read only for now: writing one here would put a file in the
                // viewer's own folder that nothing reads.
                // `ui.theme` is the exception: the look is per client (#511),
                // so a viewer's choice is written to its own settings.json.
                Effect::SaveSetting { path, .. } if self.viewer && path != "ui.theme" => {
                    self.model.notify(format!(
                        "{path}: the settings in this window are the host's; change them on the host"
                    ));
                }
                Effect::SaveSetting { path, value } => {
                    let existing = config_read(ConfigFile::Settings);
                    if let Some(patched) = infiniterm_core::model::Model::patched_settings(
                        existing.as_deref(),
                        &path,
                        &value,
                    ) {
                        if let Err(e) = config_write(ConfigFile::Settings, &patched) {
                            eprintln!("[infiniterm] could not write settings: {e}");
                        }
                    }
                }
                // A look key goes into the ui theme in force, text patched like
                // settings.json is. The watcher reads it back a second later.
                Effect::SaveLook { path, value } => {
                    let name = if self.model.ui_theme_name.is_empty() {
                        infiniterm_core::ui_theme::DEFAULT_NAME.to_string()
                    } else {
                        self.model.ui_theme_name.clone()
                    };
                    let existing = infiniterm_core::config_files::ui_theme_read(&name)
                        .unwrap_or_else(infiniterm_core::settings_doc::default_ui_theme_text);
                    if let Some(patched) =
                        infiniterm_core::jsonc::patch_json_text(&existing, &path, &value)
                    {
                        if let Err(e) =
                            infiniterm_core::config_files::ui_theme_write(&name, &patched)
                        {
                            eprintln!("[infiniterm] could not write ui theme {name}: {e}");
                        }
                    }
                }
                Effect::LoadUiTheme(name) => self.load_ui_theme(&name),
                Effect::RefreshUiThemes => {
                    self.model.ui_theme_names = infiniterm_core::config_files::list_ui_themes();
                }
                Effect::LoadTheme(name) => self.load_theme(&name),
                Effect::AskHostConfig { keybindings } => self.ask_host_config(keybindings),
                Effect::RefreshThemes => self.refresh_themes(),
                Effect::RefreshSnippets => self.refresh_snippets(),
                // The workspaces saved under a name (#715): the model makes
                // and reads the text, this moves the bytes.
                Effect::SaveWorkspaceFile { name, text } => {
                    let dir = infiniterm_core::paths::saved_workspaces_dir();
                    if let Err(e) = infiniterm_core::saved_workspace::write(&dir, &name, &text) {
                        self.model
                            .notify(format!("could not save workspace \"{name}\""));
                        eprintln!("[infiniterm] could not save workspace {name}: {e}");
                    }
                }
                Effect::RefreshSavedWorkspaces => {
                    self.model.saved_workspace_names = infiniterm_core::saved_workspace::list(
                        &infiniterm_core::paths::saved_workspaces_dir(),
                    );
                }
                Effect::LoadSavedWorkspace(name) => {
                    let text = infiniterm_core::saved_workspace::read(
                        &infiniterm_core::paths::saved_workspaces_dir(),
                        &name,
                    );
                    self.model.open_saved_workspace(&name, text.as_deref());
                    self.redraw = true;
                }
                Effect::DeleteSavedWorkspaceFile(name) => {
                    let dir = infiniterm_core::paths::saved_workspaces_dir();
                    match infiniterm_core::saved_workspace::remove(&dir, &name) {
                        Ok(stem) => self
                            .model
                            .notify(format!("deleted saved workspace \"{stem}\"")),
                        Err(e) => self.model.notify(e),
                    }
                    self.model.saved_workspace_names = infiniterm_core::saved_workspace::list(&dir);
                    self.redraw = true;
                }
                // The hosts this Mac has joined (#891): the viewer folders
                // `ift join` makes, so the list is read where it writes them.
                Effect::RefreshJoinedHosts => {
                    self.model.joined_hosts = infiniterm_core::joined_hosts::list(&joins_root());
                }
                Effect::JoinHost(args) => self.join_host(args),
                Effect::ForgetJoinedHost(folder) => {
                    let root = joins_root();
                    match infiniterm_core::joined_hosts::forget(&root, &folder) {
                        Ok(()) => self.model.notify(format!("forgot {folder}")),
                        Err(e) => self.model.notify(e),
                    }
                    self.model.joined_hosts = infiniterm_core::joined_hosts::list(&root);
                    self.redraw = true;
                }
                // "Git: switch branch…" (#750). On the UI thread like Go to
                // File's `git ls-files`: one short git run a person asked for.
                Effect::ListBranches(dir) => {
                    match infiniterm_core::git_branches::list(
                        std::path::Path::new(&dir),
                        !self.model.config.ui.hide_remote_branches,
                    ) {
                        Ok((repo, rows)) => self.model.open_branches(&repo, rows),
                        Err(e) => self.model.notify(e),
                    }
                    self.redraw = true;
                }
                Effect::SwitchBranch { repo, refname } => {
                    match infiniterm_core::git_branches::switch(&repo, &refname) {
                        Ok(()) => self
                            .model
                            .notify(infiniterm_core::git_branches::switched_notice(&refname)),
                        Err(e) => self.model.notify(e),
                    }
                    self.redraw = true;
                }
                // The terminal menu's Git Init (#754): as short a run as the
                // switch above.
                Effect::GitInit(dir) => {
                    match infiniterm_core::git_branches::init(std::path::Path::new(&dir)) {
                        Ok(line) => self.model.notify(line),
                        Err(e) => self.model.notify(e),
                    }
                    self.redraw = true;
                }
                Effect::PasteText { card_id, text } => self.paste_text(&card_id, &text),
                // The right-click menu's terminal acts (#278). The clipboard is
                // read in the poll task, where there is an app context.
                Effect::Terminal { card_id, action } => {
                    use infiniterm_core::model::TerminalAction;
                    match action {
                        TerminalAction::Copy => {
                            if let Some(text) = self
                                .terminal_body(&card_id)
                                .and_then(|b| b.grid.selection_text())
                            {
                                self.clipboard_out = Some(text);
                            }
                        }
                        TerminalAction::Paste => self.paste_request = Some(card_id),
                        TerminalAction::SearchSelection => {
                            if let Some(text) = self
                                .terminal_body(&card_id)
                                .and_then(|b| b.grid.selection_text())
                            {
                                self.model.open_web_search(&text);
                            }
                        }
                    }
                }
                Effect::Editor { card_id, action } => self.editor_effect(&card_id, action),
                Effect::Browser { card_id, action } => self.browser_effect(&card_id, action),
                // A terminal's scrollback is ours to search; a page is
                // the web view's (browsers.rs).
                Effect::Find { card_id, request } => {
                    if self.terminal_body(&card_id).is_some() {
                        self.terminal_find(&card_id, request);
                    } else {
                        self.find_effect(&card_id, request);
                    }
                }
                Effect::FindSelection(card_id) => {
                    // The first line of the selection: a query is one line.
                    let text = self
                        .terminal_body(&card_id)
                        .and_then(|b| b.grid.selection_text())
                        .and_then(|t| t.lines().next().map(str::to_string))
                        .filter(|t| !t.trim().is_empty());
                    match text {
                        Some(t) => {
                            self.find_field = crate::field::Field::open(&t, false);
                            self.model.find_with(&t);
                        }
                        None => self.model.notify("select some text first"),
                    }
                }
                // Held rather than written: perform_effects has no App to
                // write through, and threading one into sixteen call sites
                // for a clipboard is the wrong trade. The frame flushes it,
                // the same way a terminal's OSC 52 text is flushed.
                Effect::Copy(text) => self.clipboard_out = Some(text),
                Effect::RevealInFinder(path) => {
                    if let Err(e) = infiniterm_core::links_fs::reveal_in_finder(&path) {
                        self.model.notify(format!("could not reveal {path}"));
                        eprintln!("[infiniterm] {e}");
                    }
                }
                Effect::PickFile { from, into } => self.pick_request = Some((from, into)),
                Effect::Visual(card_id) => {
                    if let Some(b) = self.terminal_body(&card_id) {
                        b.grid.visual_enter();
                        b.dirty = true;
                    }
                }
                Effect::Log(line) => eprintln!("[infiniterm] {line}"),
                Effect::Warn(line) => eprintln!("[infiniterm/warn] {line}"),
                Effect::AgentLog(line) => append_agent_log(&line),
                Effect::PushNotify { server, pushes } => send_pushes(server, pushes),
                Effect::PushRelay { host, alert, cards } => send_relay_pushes(host, alert, cards),
                Effect::Reload => {
                    self.flush_save();
                    leave_now();
                }
                // Needs the Window, which effects do not have; the frame
                // makes the call. Same shape as the owed-frame flag.
                Effect::ShowCharacterPalette => self.show_character_palette = true,
                Effect::ToggleFullScreen => crate::fullscreen::toggle(),
                Effect::ToggleKeycast => {
                    self.keycast_on = !self.keycast_on;
                    self.keycasts.clear();
                    self.model.notify(if self.keycast_on {
                        "showing pressed shortcuts"
                    } else {
                        "pressed shortcuts hidden"
                    });
                    self.redraw = true;
                }
                Effect::CheckForUpdate => match &self.updater {
                    Some(u) => {
                        u.check_now();
                        self.model.update_state = infiniterm_core::update::UpdateState::Checking;
                        self.model.notify("checking for updates…");
                    }
                    None => self
                        .model
                        .notify("updates are for the app installed in Applications"),
                },
                Effect::InstallUpdate => {
                    if self.updater.as_ref().is_some_and(|u| u.staged.is_some()) {
                        self.install_update_and_restart();
                    } else {
                        self.model.notify(
                            "no update is downloaded yet; App: check for updates looks now",
                        );
                    }
                }
                // A restart with an update waiting installs it: the notice
                // says "restart to install", and this is that restart.
                Effect::Restart if self.updater.as_ref().is_some_and(|u| u.staged.is_some()) => {
                    self.install_update_and_restart();
                }
                Effect::Restart => {
                    self.flush_save();
                    match relaunch_after_exit() {
                        // The waiter is running and holds our pid; nothing
                        // left to do but go, and it opens the bundle once
                        // we are gone. Cards come back to their sessions
                        // and the frame comes back from window.json.
                        Ok(()) => {
                            self.announce_restart("");
                            leave_now()
                        }
                        // Still here, so say why rather than quitting into
                        // nothing and looking like a crash.
                        Err(e) => self.model.notify(format!("could not restart: {e}")),
                    }
                }
                Effect::RunCommand(id) => self.run_command(&id),
                Effect::LogFps(n) => eprintln!(
                    "[infiniterm] stress zoom {n}: {:.0} fps",
                    self.frame_rate.shown(now_ms()).unwrap_or(0.)
                ),
                Effect::LogDims => {
                    for (id, body) in self.bodies.iter_mut() {
                        if let Some(t) = body
                            .as_any_mut()
                            .downcast_mut::<crate::terminal_body::TerminalBody>()
                        {
                            eprintln!(
                                "[infiniterm] pane {:?} card {} grid {}x{} cell {:.2}x{:.2} font {} {}px",
                                t.pane,
                                &id[..id.len().min(8)],
                                t.cols(),
                                t.rows(),
                                t.cell_w,
                                t.font_px * t.line_height,
                                t.font_family,
                                t.font_px
                            );
                        }
                    }
                }
            }
        }
    }

    /// A body that the last frame drew (or that paints in its own window)
    /// has something new to show. A body off screen is never painted, so
    /// its dirty flag never clears: counting it kept the window drawing 120
    /// frames a second for as long as any hidden card had printed anything
    /// (38% CPU on a copy of Ekin's canvas with nothing on screen moving).
    /// It is drawn when it comes into view, by the zoom, pan, drag or switch
    /// that brings it there.
    fn shown_bodies_want_frame(&self, now: f64) -> bool {
        let shown = |id: &String| self.on_screen.contains(id) || self.extracted.contains_key(id);
        crate::body::shown_wants_frame(
            self.bodies
                .iter()
                .map(|(id, b)| (shown(id), b.wants_frame(now)))
                .chain(
                    self.decoys
                        .iter()
                        .map(|(id, d)| (shown(id), crate::body::CardBody::wants_frame(d, now))),
                ),
        )
    }

    /// Whether anything is moving or arriving: an animation, a gesture, output
    /// waiting to be parsed, a body with unpainted output. When nothing is,
    /// no frame is requested and the window idles; the poll task wakes it.
    /// Which of `needs_frame`'s conditions holds, for the `[paint]` log line.
    pub fn frame_reason(&self) -> &'static str {
        let now = crate::now_ms();
        if self.animator.is_running() {
            "animator"
        } else if self.pan.is_some() {
            "pan"
        } else if self.gesture.is_some() {
            "gesture"
        } else if self.scheduler.pending() {
            "scheduler"
        } else if !self.glides.is_empty() {
            "glides"
        } else if self.shown_bodies_want_frame(now) {
            "body"
        } else if self.model.whats_new_wants_frame(now) {
            "whats-new"
        } else if self.model.notice_expired(now) {
            "notice"
        } else if self.model.done_seen_due(now) {
            "seen"
        } else {
            "idle"
        }
    }

    /// Whether content frames are rationed (`chrome::FAR_REFRESH_MS`): only
    /// while the last frame was over its glyph budget and drew bars.
    pub fn far(&self) -> bool {
        self.crowded
    }

    pub fn needs_frame(&self) -> bool {
        self.redraw
            || crate::glyph_size::zoom_settling()
            || self.animator.is_running()
            || self.pan.is_some()
            || self.gesture.is_some()
            || !self.glides.is_empty()
            || self.background.needs_frame(crate::now_ms())
            || {
                let now = crate::now_ms();
                // Content frames (output, blink) are gated when far: at
                // most one every FAR_REFRESH_MS. The output waits in the
                // scheduler meanwhile, under its usual backpressure.
                let content = self.scheduler.pending() || self.shown_bodies_want_frame(now);
                let due = !self.far() || now - self.last_paint_ms >= crate::chrome::FAR_REFRESH_MS;
                (content && due)
                    || self.model.notice_expired(now)
                    || self.model.whats_new_wants_frame(now)
                    || self.model.done_seen_due(now)
                    || self.frame_rate.expired(now)
                    || self
                        .keycasts
                        .iter()
                        .any(|k| crate::keycast::keycast_alpha(k.at, now) > 0.)
            }
    }

    /// Drains the backend's channels into the model, once per frame.
    pub fn drain_backend(&mut self) {
        while let Ok((pane, event)) = self.backend.pane_events.try_recv() {
            use infiniterm_core::backend::PaneEvent;
            match &event {
                PaneEvent::Output(bytes) => self.scheduler.enqueue(pane, bytes.clone()),
                // A replay is a known, finite bulk that arrives once, at
                // adopt, before any live output. Through the scheduler it
                // took a full canvas about 170 frames (11 cards, 4 MiB each,
                // 64 KiB a frame for four panes) and the history could be
                // WATCHED scrolling past on every launch. The budget exists
                // to bound a flood; this is not one. Fed whole, so it lands
                // in one frame, and acked whole, or the daemon's credit
                // stalls it. The body is always mapped by now: adopt sets
                // the pane and this runs on the same thread, after; the
                // fallback exists so a byte is never dropped, not because
                // it is expected to run.
                PaneEvent::Replay(bytes) => {
                    let host_size = self.backend.pty.viewer_pane_size(pane);
                    let fed = match self.terminal_for_pane(pane) {
                        Some(body) => {
                            if let Some((c, r)) = host_size {
                                body.fit_host_cells(c as usize, r as usize);
                            }
                            body.feed_replay(bytes);
                            true
                        }
                        None => false,
                    };
                    if fed {
                        self.backend.pty.ack_now(pane, bytes.len());
                    } else {
                        self.scheduler.enqueue(pane, bytes.clone());
                    }
                }
                _ => {}
            }
            self.model.apply_pane_event(pane, &event);
        }
        while let Ok((query_id, items)) = self.suggestions.1.try_recv() {
            let before = self.model.omni.suggestions.clone();
            self.model.omni_suggestions(query_id, items);
            self.redraw |= self.model.omni.suggestions != before;
        }
        while let Ok(report) = self.backend.hook_reports.try_recv() {
            // Logged around the model, which is the only place that knows
            // what the state WAS: "the card went colourless and I do not
            // know which event did it" is not answerable from a screenshot.
            let before = self.model.card(&report.card_id).map(|c| c.agent);
            let waiting = self.model.waiting_parked().map(|c| c.id.clone());
            self.model.apply_hook(&report);
            let after = self.model.card(&report.card_id).map(|c| c.agent);
            log_agent_event(&report, before, after);
            // A closed card's agent starting to wait changes the status bar.
            self.redraw |=
                before != after || waiting != self.model.waiting_parked().map(|c| c.id.clone());
        }
        while let Ok(statuses) = self.backend.pane_status.try_recv() {
            self.model.apply_pane_statuses(&statuses);
        }
        while let Ok(change) = self.backend.config_changes.try_recv() {
            // A joined window runs on the HOST's files, which arrive on the
            // canvas stream (#433); its own folder is empty and stays so,
            // except for the look, which is per client (#511): `ui.theme` in
            // its own settings.json and the ui theme files.
            if self.viewer {
                match change.file {
                    ConfigFile::Settings => {
                        let name =
                            infiniterm_core::model::settings_in::ui_theme_name_in(&change.contents)
                                .unwrap_or_else(|| infiniterm_core::ui_theme::DEFAULT_NAME.into());
                        self.model.note_ui_theme_setting(&name);
                    }
                    ConfigFile::UiTheme => {
                        if let Some(name) = &change.name {
                            self.model.ui_theme_file_changed(name, &change.contents);
                            self.after_look_change();
                        }
                    }
                    _ => {}
                }
                self.redraw = true;
                continue;
            }
            match change.file {
                ConfigFile::Settings => {
                    self.apply_settings_text(&change.contents);
                    self.settings_gen += 1;
                    if let Some(hub) = &self.join {
                        hub.publish_config(
                            infiniterm_core::backend::join::KIND_SETTINGS,
                            &change.contents,
                        );
                    }
                }
                // A ui theme is this window's own look (#425, #511): the look
                // stays per client, so it is never published to a joined viewer.
                ConfigFile::UiTheme => {
                    if let Some(name) = &change.name {
                        self.model.ui_theme_file_changed(name, &change.contents);
                        self.after_look_change();
                        // The settings window's UI Theme page reads it again.
                        self.settings_gen += 1;
                    }
                }
                _ => {
                    self.model.apply_keymap_text(&change.contents);
                    if let Some(hub) = &self.join {
                        hub.publish_config(
                            infiniterm_core::backend::join::KIND_KEYBINDINGS,
                            &change.contents,
                        );
                    }
                }
            }
            // An edit made outside the app arrives while the window idles:
            // without this the new settings were applied and never drawn
            // until something else asked for a frame (#216).
            self.redraw = true;
        }
        self.drain_updates();
        while let Ok(req) = self.backend.cli_requests.try_recv() {
            let commands: Vec<(&str, &str)> = self
                .registry
                .all()
                .iter()
                .map(|c| (c.id.as_str(), c.label.as_str()))
                .collect();
            let reply = self.model.run_ift(&req, &commands);
            // An `edit` is answered when its in-place editor closes
            // (Effect::CliReply), which is what the `ift` is waiting for.
            if !std::mem::take(&mut self.model.reply_deferred) {
                self.backend.cli.reply(req.id, reply.ok, reply.text);
            }
            // An ift verb arrives from the socket, after the element tree
            // for this frame was built, and several of them change chrome
            // rather than anything that draws itself: `ift name` sets a
            // card's title, `ift group` its group. Without owing a frame
            // the model changed and the screen did not, and the card kept
            // its old label until something unrelated repainted the canvas.
            // Claude Code renames its card at the END of a turn, which is
            // exactly when the card stops producing the output that would
            // have forced a frame, so it looked like the rename was refused.
            self.redraw = true;
        }
        // Folders sent by Finder's service: a terminal card each, the last
        // focused. A refused one (gone since) is a notice, not a card.
        for dir in crate::finder_service::take() {
            if let Err(e) = self.model.open_terminal_at(&dir) {
                self.model.notify(e);
            }
            self.redraw = true;
        }
        self.perform_effects();
    }

    /// A MarkSwap'd card whose rect changed since the mark starts a glide.
    pub fn start_glides(&mut self, now: f64) {
        let marked = std::mem::take(&mut self.marked);
        for (id, from) in marked {
            if let Some(c) = self.model.card(&id) {
                if c.rect != from {
                    if std::env::var_os("INFINITERM_KEYLOG").is_some() {
                        eprintln!("[glide] {} from {:?} to {:?}", &id[..8], from, c.rect);
                    }
                    self.glides.insert(id, Glide { from, started: now });
                }
            }
        }
        self.glides.retain(|_, g| now - g.started < crate::SWAP_MS);
    }

    /// The saved layout, 500 ms after the last change: a drag is one write,
    /// not sixty. Nothing before `loaded`, nothing while `read_only`.
    pub fn schedule_save(&mut self, now: f64) {
        if self.model.dirty_layout && self.save_due.is_none() {
            self.save_due = Some(now + SAVE_DEBOUNCE_MS);
        }
        if self.save_due.is_some_and(|due| now >= due) {
            self.save_due = None;
            self.write_layout();
        }
    }

    /// The omnibox's history, on the same debounce as the layout: a page
    /// that redirects three times is one write, not three.
    pub fn schedule_history(&mut self, now: f64) {
        if self.model.history.is_dirty() && self.history_due.is_none() {
            self.history_due = Some(now + SAVE_DEBOUNCE_MS);
        }
        if self.history_due.is_some_and(|due| now >= due) {
            self.history_due = None;
            self.model.history.clear_dirty();
            self.model
                .history
                .save(&infiniterm_core::paths::history_path());
        }
    }

    /// The frame changed: write it half a second after it stops changing.
    pub fn note_window(&mut self, bounds: gpui::WindowBounds, now: f64) {
        let mut state = crate::window_state::WindowState::of(bounds);
        // Covering, gpui sees a window the size of the screen. What is kept
        // is the frame from before, marked full screen, so a quit reopens
        // covered at launch and un-covering has somewhere to return.
        if crate::fullscreen::covering() {
            match &self.window_seen {
                Some(before) => {
                    state = crate::window_state::WindowState {
                        mode: "fullscreen".into(),
                        ..before.clone()
                    }
                }
                None => return,
            }
        }
        if self.window_seen.as_ref() != Some(&state) {
            let first = self.window_seen.is_none();
            self.window_seen = Some(state);
            // The first frame is the restore itself, not a change.
            if !first {
                self.window_save_due = Some(now + SAVE_DEBOUNCE_MS);
            }
        }
    }

    pub fn schedule_window_save(&mut self, now: f64) {
        if self.window_save_due.is_some_and(|due| now >= due) {
            self.window_save_due = None;
            if let Some(state) = &self.window_seen {
                state.save();
            }
        }
    }

    fn write_layout(&mut self) {
        // A viewer saves nothing of its own: what it edited goes up to the
        // host, which makes it so (#423).
        if self.viewer {
            self.send_up();
            return;
        }
        if let Some(text) = self.model.save_text() {
            if let Err(e) = infiniterm_core::layout_file::write_layout(&text) {
                eprintln!("[infiniterm] could not save the layout: {e}");
            }
            // The same text, to every viewer that joined, with the revision
            // it is. The viewer keeps its own viewport and focus; nothing is
            // stripped here.
            if let Some(hub) = &self.join {
                // Remembered by revision, so a viewer's edit can be compared
                // with the canvas it started from and merged field by field.
                // Viewers also get the in-place editors, which the file
                // leaves out (#566).
                let text = self.model.publish_text().unwrap_or(text);
                let rev = self.model.record_published(&text);
                hub.publish_layout(&text, rev);
            }
        }
    }

    /// Sends what was dropped or pasted into a joined card to the host and
    /// types the host's paths into it when they have arrived (#556). The
    /// shell is on the host: a path on this Mac is one its program cannot read.
    #[cfg(windows)]
    pub fn send_to_host(&mut self, _card: &str, _items: Vec<HostItem>) {}

    #[cfg(unix)]
    pub fn send_to_host(&mut self, card: &str, items: Vec<HostItem>) {
        let Some(host) = infiniterm_core::backend::remote::join_from_env() else {
            return;
        };
        if items.is_empty() {
            return;
        }
        self.model.notify(match items.len() {
            1 => "sending 1 item to the host...".to_string(),
            n => format!("sending {n} items to the host..."),
        });
        // Sent over the file connection (one request each, no login of its
        // own); a folder, a file too big for it or an older host go over ssh.
        let source = self.file_source();
        let (tx, card) = (self.host_drops.0.clone(), card.to_string());
        std::thread::spawn(move || {
            use infiniterm_core::backend::host_drop::{new_id, send_image_via, send_path_via};
            // One folder on the host for the whole drop.
            let id = new_id();
            let mut paths = Vec::new();
            let mut failure = None;
            for item in &items {
                let sent = match item {
                    HostItem::Path(p) => send_path_via(&*source, &host, p, &id),
                    HostItem::Image { ext, bytes } => {
                        send_image_via(&*source, &host, bytes, ext, &id)
                    }
                };
                match sent {
                    Ok(p) => paths.push(p),
                    Err(e) => {
                        failure = Some(e);
                        break;
                    }
                }
            }
            let _ = tx.send(HostDrop {
                card,
                result: match failure {
                    Some(e) => Err(e),
                    None => Ok(paths),
                },
            });
        });
    }

    /// A host picked from "Join: connect to host…" (#891): the bundled `ift
    /// join` with the flags it was joined with, exactly as if typed. It waits
    /// on ssh (and on a password dialog through `ift askpass`, since it has
    /// no terminal), so it runs on a thread and its last line comes back
    /// through `join_results` for the status bar.
    #[cfg(unix)]
    fn join_host(&mut self, args: Vec<String>) {
        let tx = self.join_results.0.clone();
        let ift = bundled_ift();
        std::thread::spawn(move || {
            let out = std::process::Command::new(&ift)
                .arg("join")
                .args(&args)
                .stdin(std::process::Stdio::null())
                .output();
            let _ = tx.send(join_outcome(out));
        });
    }

    #[cfg(windows)]
    fn join_host(&mut self, _args: Vec<String>) {
        self.model.notify("ift join needs a Mac or Linux machine");
    }

    /// Joins that ended: what `ift join` said last, shown as a status.
    /// True when something was shown.
    pub fn drain_join_results(&mut self) -> bool {
        let mut shown = false;
        while let Ok(line) = self.join_results.1.try_recv() {
            self.model.notify(line);
            shown = true;
        }
        shown
    }

    /// Transfers that ended: the host's paths are typed into the card the
    /// way a local drop's are (quoted, one line), or the reason is shown.
    #[cfg(windows)]
    pub fn drain_host_drops(&mut self) {}

    #[cfg(unix)]
    pub fn drain_host_drops(&mut self) {
        while let Ok(done) = self.host_drops.1.try_recv() {
            match done.result {
                Ok(paths) => {
                    // The host's shell, not this Mac's: POSIX quoting.
                    let text = paths
                        .iter()
                        .map(|p| {
                            infiniterm_core::drop::quote_for(
                                p,
                                infiniterm_core::shell_cmd::ShellKind::Posix,
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    self.model.set_focus(Some(&done.card));
                    if let Some(body) = self.live_body(&done.card).and_then(|b| {
                        b.as_any_mut()
                            .downcast_mut::<crate::terminal_body::TerminalBody>()
                    }) {
                        body.paste_text(&text);
                    }
                    self.flush_writes();
                    self.model.notify("sent to the host");
                }
                Err(why) => self.model.notify(why),
            }
            self.redraw = true;
        }
    }

    /// A viewer's canvas, to the host, on the revision it was edited on.
    /// Joining is unix-only, so there is no host to send to elsewhere.
    #[cfg(windows)]
    fn send_up(&mut self) {}

    #[cfg(unix)]
    fn send_up(&mut self) {
        // Nothing to say before the host's own canvas has arrived.
        if !self.model.snapshot_seen {
            return;
        }
        let Some(up) = &self.uplink else {
            return;
        };
        let layout = self.model.layout_snapshot();
        let _ = up.send(infiniterm_core::backend::join_client::Uplink::Edit(
            infiniterm_core::backend::join::RemoteUpdate {
                base: self.model.layout_rev,
                layout,
                closed: self.model.closed_ids(),
            },
        ));
    }

    /// A Cmd+click on a path in a joined terminal (#555): the path is the
    /// HOST's, so the host is asked to open it. Said in a notice when it
    /// cannot be sent.
    #[cfg(windows)]
    pub fn send_open_request(&mut self, _card: &str, _path: String, _line: Option<u64>) {}

    #[cfg(unix)]
    pub fn send_open_request(&mut self, card: &str, path: String, line: Option<u64>) {
        let cwd = self
            .model
            .card(card)
            .map(|c| c.cwd.clone())
            .unwrap_or_default();
        let sent = self.uplink.as_ref().is_some_and(|up| {
            up.send(infiniterm_core::backend::join_client::Uplink::Open(
                infiniterm_core::backend::join::OpenRequest {
                    card: card.to_string(),
                    cwd,
                    path,
                    line,
                },
            ))
            .is_ok()
        });
        if sent {
            self.model.await_host_open();
        } else {
            self.model.notify("could not ask the host to open it");
        }
    }

    /// A viewer's click on a path, found on this disk by the join server: an
    /// editor or folder card beside the card it came from, as a Cmd+click in
    /// this window is. True when a card was made.
    #[cfg(windows)]
    pub fn apply_remote_opens(&mut self) -> bool {
        false
    }

    #[cfg(unix)]
    pub fn apply_remote_opens(&mut self) -> bool {
        let Some(rx) = &self.join_opens else {
            return false;
        };
        let opens: Vec<_> = rx.try_iter().collect();
        let mut changed = false;
        for o in opens {
            let kind = if o.directory {
                infiniterm_core::ift::PathKind::Directory
            } else {
                infiniterm_core::ift::PathKind::File
            };
            let plan = infiniterm_core::ift::open_plan(&o.path, kind, o.line.map(|l| l as f64));
            changed |= self.model.open_in_card(plan, Some(&o.card)).is_some();
        }
        if changed {
            self.perform_effects();
        }
        changed
    }

    /// What the viewers sent up since the last tick (#423), applied to this
    /// canvas in place. An edit made on an old canvas is dropped and the host
    /// republishes its own, which is how that viewer finds out. True when the
    /// canvas changed, so the next frame starts any shell it now needs.
    pub fn apply_remote_updates(&mut self) -> bool {
        use infiniterm_core::model::persist::RemoteApply;
        let Some(rx) = &self.join_updates else {
            return false;
        };
        let updates: Vec<_> = rx.try_iter().collect();
        let mut changed = false;
        for u in updates {
            match self.model.apply_remote_layout(&u.layout, u.base, &u.closed) {
                Ok(RemoteApply::Applied) => changed = true,
                Ok(RemoteApply::Stale) => {
                    self.write_layout();
                    changed = true;
                }
                Err(why) => eprintln!("[infiniterm] a viewer's canvas was refused: {why}"),
            }
        }
        changed
    }

    /// Immediately, for a quit: anything done in the last half second would
    /// otherwise be lost.
    pub fn flush_save(&mut self) {
        self.save_due = None;
        self.write_layout();
        if self.window_save_due.take().is_some() {
            if let Some(state) = &self.window_seen {
                state.save();
            }
        }
    }

    /// A settings file's text applied to the model and the chrome that
    /// follows it. The same for the app's own file and, in a joined window,
    /// the host's.
    fn apply_settings_text(&mut self, text: &str) {
        self.model.apply_settings_text(text);
        self.after_settings();
    }

    /// The host's file in a joined window: everything but the look (#511).
    /// Joining is unix-only, so nothing on Windows calls it.
    #[cfg(unix)]
    fn apply_host_settings_text(&mut self, text: &str) {
        self.model.apply_host_settings_text(text);
        self.after_settings();
    }

    fn after_settings(&mut self) {
        self.chrome.apply_ui_typography(&self.model.config.ui);
        self.animator.animations_on = self.model.config.ui.animations && !self.reduce_motion;
    }

    /// What the host's canvas said since the last tick (a viewer, #423): a
    /// layout is applied in place, agent states on top of it, and a status
    /// (joined, lost, refused) is shown as a notice.
    #[cfg(windows)]
    pub fn drain_canvas(&mut self) {}

    /// A viewer's open-settings needs the host's config folder: asked of the
    /// file service on a thread (`home`), answered in `drain_canvas`.
    #[cfg(windows)]
    pub fn ask_host_config(&mut self, _keybindings: bool) {}

    #[cfg(unix)]
    pub fn ask_host_config(&mut self, keybindings: bool) {
        let source = self.file_source();
        if source.is_local() {
            self.model.notify("this window has no host to ask");
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.host_config = Some(rx);
        std::thread::spawn(move || {
            let answer = source
                .home()
                .map(|h| h.config_dir)
                .map_err(|e| e.to_string());
            let _ = tx.send((keybindings, answer));
        });
        self.model
            .notify("asking the host where its settings are...");
    }

    #[cfg(unix)]
    pub fn drain_canvas(&mut self) {
        self.take_host_config();
        self.drain_canvas_events();
    }

    /// The host said where its config folder is (or could not): the settings
    /// the command asked for open there.
    #[cfg(unix)]
    fn take_host_config(&mut self) {
        let Some(rx) = &self.host_config else {
            return;
        };
        let Ok((keybindings, answer)) = rx.try_recv() else {
            return;
        };
        self.host_config = None;
        match answer {
            Ok(dir) => self.model.host_config_known(&dir, keybindings),
            Err(why) => self
                .model
                .notify(format!("could not ask the host for its settings: {why}")),
        }
        self.redraw = true;
    }

    #[cfg(unix)]
    fn drain_canvas_events(&mut self) {
        use infiniterm_core::backend::join_client::CanvasEvent;
        let Some(rx) = &self.canvas_rx else {
            return;
        };
        let events: Vec<CanvasEvent> = rx.try_iter().collect();
        for event in events {
            match event {
                CanvasEvent::Layout(text) => {
                    // An edit still waiting for its debounce would be
                    // overwritten by this snapshot (a closed card comes
                    // back, a move is undone) and the next send would carry
                    // the host's own state. Send it first, on the revision
                    // it was made on; the host's next canvas has it applied.
                    if self.save_due.is_some() || self.model.dirty_layout {
                        self.flush_save();
                    }
                    if let Err(why) = self.model.apply_snapshot(&text) {
                        self.model.notify(&why);
                    }
                }
                CanvasEvent::Revision(rev) => {
                    self.model.note_host_revision(rev);
                }
                CanvasEvent::Agents(text) => self.model.apply_agent_states(&text),
                CanvasEvent::Connected => {
                    // Forgotten until this host says it again: a rejoin may
                    // reach a host with no app (#787).
                    self.backend.pty.set_host_answers(false);
                    self.viewer_poke = true;
                    self.redraw = true;
                }
                CanvasEvent::HostAnswers => self.backend.pty.set_host_answers(true),
                CanvasEvent::Settings(text) => {
                    self.apply_host_settings_text(&text);
                    self.redraw = true;
                }
                CanvasEvent::Keybindings(text) => {
                    self.model.apply_keymap_text(&text);
                    self.redraw = true;
                }
                CanvasEvent::Status(text) => self.model.notify(&text),
                CanvasEvent::Fatal(text) => {
                    eprintln!("[infiniterm] {text}");
                    self.model.notify(&text);
                }
            }
        }
    }

    /// The host sends viewers the agent states when they change (#423).
    pub fn publish_agents(&mut self) {
        let Some(hub) = &self.join else {
            return;
        };
        let text = self.model.agent_states_text();
        if text != self.last_agents {
            hub.publish_agents(&text);
            self.last_agents = text;
        }
    }

    /// The host is about to quit to restart: viewers are told first (#708),
    /// `version` the update it restarts into or empty.
    fn announce_restart(&self, version: &str) {
        if let Some(hub) = &self.join {
            hub.announce_restart(version);
        }
    }

    pub fn maybe_sweep(&mut self, now: f64) {
        // A viewer's states are the host's; a local sweep would end a working
        // card the host still has working.
        if self.viewer {
            return;
        }
        if now - self.last_sweep >= SWEEP_MS {
            self.last_sweep = now;
            self.model.sweep_stale();
        }
    }
}

/// Reads the config directory, rewrites the generated files, seeds and lists
/// the themes, loads the saved canvas. Order matters: the settings decide
/// the start directory and the theme before the first card is seeded.
/// The backend (and its buffer size) the settings file asks for, read
/// straight from disk because the model does not exist yet. A malformed or
/// missing file means the defaults, which is what `merge_config` already
/// does for everything else.
fn startup_terminal() -> (infiniterm_core::config::TerminalBackend, usize) {
    let text = config_read(ConfigFile::Settings).unwrap_or_default();
    let value = infiniterm_core::jsonc::parse_jsonc(&text).unwrap_or(serde_json::Value::Null);
    let terminal = infiniterm_core::config::merge_config(&value).terminal;
    (terminal.backend, terminal.session_buffer as usize)
}

/// Opens the socket `ift join` viewers reach through ssh, and gives them the
/// canvas as it is now (#423). A failure is said and costs nothing else: the
/// app runs without joining. The hub rides on a unix socket, and on Windows on
/// the join pipe (`pipe.rs`); only a backend with sessions a viewer could
/// join answers `join_parts`: the daemon, and the local backend on Windows.
fn start_join(app: &mut AppView) {
    // A viewer is a window onto the host's canvas, never a host: it would
    // relay sessions that are not its own (found in the #423 drive, which
    // showed a viewer binding its own j.sock).
    let Some((relay, write, nudge)) = app.backend.pty.join_parts() else {
        return;
    };
    if !app.model.config.join.enabled || app.viewer {
        // No server, so nothing is kept for one.
        relay.lock().unwrap().set_enabled(false);
        return;
    }
    let hub = infiniterm_core::backend::join::JoinHub::new(relay, write)
        .with_nudge(nudge)
        // This app's terminal cards answer programs' queries (#787).
        .with_host_answers();
    // The host's files as they are now, for a viewer that joins before the
    // first change (#433).
    for (file, kind) in [
        (
            ConfigFile::Settings,
            infiniterm_core::backend::join::KIND_SETTINGS,
        ),
        (
            ConfigFile::Keybindings,
            infiniterm_core::backend::join::KIND_KEYBINDINGS,
        ),
    ] {
        if let Some(text) = config_read(file) {
            hub.publish_config(kind, &text);
        }
    }
    match hub.serve(&infiniterm_core::paths::join_socket()) {
        Ok(()) => {
            app.join_updates = hub.take_updates();
            app.join_sizes = Some(hub.take_sizes());
            #[cfg(unix)]
            {
                app.join_opens = hub.take_opens();
            }
            // A viewer's Cmd+click on a path is looked up on THIS disk, and a
            // Windows host's paths are not the posix ones the viewer sends:
            // not served yet. The receiver is dropped so the hub does not
            // queue clicks nobody will read.
            #[cfg(windows)]
            drop(hub.take_opens());
            app.join = Some(hub);
        }
        Err(e) => eprintln!("[infiniterm/warn] ift join is off: {e}"),
    }
    // Viewers that join before the first save still get a canvas.
    app.write_layout();
}

/// Where `ift join` keeps its viewer folders, read with the same rule it
/// writes them by (#891): under `INFINITERM_DATA_DIR` for a scratch run.
fn joins_root() -> PathBuf {
    let data = std::env::var_os("INFINITERM_DATA_DIR").map(PathBuf::from);
    infiniterm_core::joined_hosts::joins_root(data.as_deref(), &home_dir())
}

/// The `ift` beside this binary (`tools/bundle.sh` puts it there), else the
/// one on PATH. `ift join` itself needs the one inside the bundle to find
/// the app it opens.
#[cfg(unix)]
fn bundled_ift() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("ift")))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("ift"))
}

/// The status line for a finished `ift join` run.
#[cfg(unix)]
fn join_outcome(out: std::io::Result<std::process::Output>) -> String {
    match out {
        Ok(o) => infiniterm_core::joined_hosts::outcome_line(
            o.status.success(),
            &String::from_utf8_lossy(&o.stdout),
            &String::from_utf8_lossy(&o.stderr),
        ),
        Err(e) => format!("could not run ift join: {e}"),
    }
}

pub fn startup(app: &mut AppView) {
    let now = now_ms();
    app.model.tick(now);
    app.model.home = home_dir().to_string_lossy().into_owned();
    app.model.start_dir = app.model.home.clone();
    app.model.view_size = Size { w: 0., h: 0. };

    if let Some(moved) = config_migrate() {
        eprintln!(
            "[infiniterm] moved your old ~/.config/infiniterm.json to {}",
            moved.display()
        );
    }
    // The zsh integration every new card's shell loads (command marks for
    // program_state.rs), rewritten so an update's version wins.
    if let Err(e) = infiniterm_core::shell_integration::install(
        &infiniterm_core::paths::shell_integration_dir(),
    ) {
        eprintln!("[infiniterm/warn] could not write the zsh integration: {e}");
    }
    // Always rewritten, which is what makes them read-only in practice; also
    // how a new setting reaches an existing install.
    let labels: Vec<(String, String)> = app
        .registry
        .all()
        .iter()
        .map(|c| (c.id.clone(), c.label.clone()))
        .collect();
    let label_for = |id: &str| labels.iter().find(|(i, _)| i == id).map(|(_, l)| l.clone());
    let _ = config_write(ConfigFile::SettingsDefault, &default_settings_text());
    let _ = config_write(
        ConfigFile::KeybindingsDefault,
        &render_keybindings_default(&default_keymap(), label_for),
    );
    // The look keys an older settings.json holds move into
    // ui-themes/default.json BEFORE the settings are read (#511), and that
    // file is created when missing. A joined viewer has no files of its own
    // to move (its look is whatever its folder holds).
    // (There is no joined viewer on Windows, so the move always runs there.)
    #[cfg(unix)]
    let is_viewer = infiniterm_core::backend::remote::join_from_env().is_some();
    #[cfg(windows)]
    let is_viewer = false;
    if !is_viewer {
        match infiniterm_core::config_files::migrate_look_keys() {
            Ok(keys) if !keys.is_empty() => eprintln!(
                "[infiniterm] moved {} look settings from settings.json to ui-themes/default.json: {}",
                keys.len(),
                keys.join(", ")
            ),
            Ok(_) => {}
            Err(e) => eprintln!("[infiniterm/warn] could not move the look settings: {e}"),
        }
    }
    let settings = config_read(ConfigFile::Settings).unwrap_or_else(|| {
        let _ = config_write(ConfigFile::Settings, EMPTY_SETTINGS);
        EMPTY_SETTINGS.to_string()
    });
    let keys = config_read(ConfigFile::Keybindings).unwrap_or_else(|| {
        let _ = config_write(ConfigFile::Keybindings, EMPTY_KEYBINDINGS);
        EMPTY_KEYBINDINGS.to_string()
    });
    app.themes_dir = ensure_themes_dir(AppView::bundled_themes().as_deref());
    app.refresh_themes();
    app.model.apply_settings_text(&settings);
    // The look, now, so the first frame wears it; the effect that the
    // settings queued for the same file would only load it twice.
    let ui_theme = app.model.config.ui.theme.clone();
    app.load_ui_theme(&ui_theme);
    app.model
        .effects
        .retain(|e| !matches!(e, Effect::LoadUiTheme(_)));
    app.chrome.apply_ui_typography(&app.model.config.ui);
    app.model.apply_keymap_text(&keys);
    // The "Start here" card's file, rewritten every launch like the defaults
    // so its keys follow the keymap in force and its agent list follows what
    // is installed now. A first launch opens it (`seed_first_card`).
    {
        use infiniterm_core::welcome;
        // The keys it names are the platform's (`Model::shown_keymap`).
        app.sync_platform_keys();
        let env_path = |k: &str| std::env::var_os(k).map(std::path::PathBuf::from);
        let home = infiniterm_core::paths::home_dir();
        let agents = welcome::agents_on_this_mac(
            &home,
            env_path("XDG_CONFIG_HOME").as_deref(),
            env_path("CODEX_HOME").as_deref(),
        );
        let path = welcome::welcome_path();
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                std::fs::write(
                    &path,
                    welcome::render(
                        &app.model.shown_keymap(),
                        &agents,
                        app.model.modifier_labels(),
                    ),
                )
            });
        if let Err(e) = written {
            eprintln!("[infiniterm/warn] could not write {}: {e}", path.display());
        }
        // The changelog card's file (`help.changelog`), this build's own text.
        let path = infiniterm_core::changelog::changelog_path();
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, infiniterm_core::changelog::text()));
        if let Err(e) = written {
            eprintln!("[infiniterm/warn] could not write {}: {e}", path.display());
        }
        // The first launch after an update shows what changed (#402): the
        // overlay's file is this build's released changelog, and it opens
        // when the version last run is older than this one. A first install,
        // a scratch data dir and a remote window have no stored version, or
        // none worth showing, and only record it.
        let whats_new = infiniterm_core::changelog::whats_new_path();
        let written = whats_new
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&whats_new, infiniterm_core::changelog::released_text()));
        if let Err(e) = written {
            eprintln!(
                "[infiniterm/warn] could not write {}: {e}",
                whats_new.display()
            );
        }
        let running = env!("CARGO_PKG_VERSION");
        let updated = infiniterm_core::changelog::read_last_version()
            .is_some_and(|stored| infiniterm_core::changelog::version_newer(&stored, running));
        if updated && app.model.config.ui.show_whats_new && app.model.remote.is_none() {
            app.model.open_whats_new();
        }
        if let Err(e) = infiniterm_core::changelog::write_last_version(running) {
            eprintln!("[infiniterm/warn] could not record the version: {e}");
        }
        // The in-app docs (`help.docs`), the same pages as infiniterm.app,
        // rewritten every launch so they match this build.
        let dir = infiniterm_core::help_docs::docs_dir();
        let written = std::fs::create_dir_all(&dir).and_then(|()| {
            infiniterm_core::help_docs::files()
                .into_iter()
                .try_for_each(|(name, text)| std::fs::write(dir.join(name), text))
        });
        if let Err(e) = written {
            eprintln!(
                "[infiniterm/warn] could not write the docs to {}: {e}",
                dir.display()
            );
        }
    }
    app.animator.animations_on = app.model.config.ui.animations && !app.reduce_motion;
    // Before any card exists: which sessions the last launch left running.
    // A remote instance (`ift connect`): what it is called, its colour, and
    // a Dock icon badged with it. Before any card, since the model refuses
    // browser cards once this is set.
    app.model.remote = infiniterm_core::remote_identity::RemoteIdentity::from_env();
    crate::instance_icon::init();
    if let Some(r) = &app.model.remote {
        crate::instance_icon::set_badge(r.color);
        // The settings were applied before this, with the Mac's folder.
        app.model.start_dir = "~".into();
    }
    #[cfg(unix)]
    let join_host = infiniterm_core::backend::remote::join_from_env();
    // No joining on Windows (unix sockets and ssh), so never a viewer.
    #[cfg(windows)]
    let join_host: Option<()> = None;
    app.viewer = join_host.is_some();
    // A viewer asks the host nothing at launch: the canvas arrives from the
    // client thread, and every session on it is adoptable through the host.
    app.live_sessions = if app.viewer {
        vec![]
    } else {
        app.backend.pty.live_sessions()
    };
    app.model.can_park = app.backend.pty.can_park();
    if let Some(host) = join_host {
        // An empty, read-only canvas; the first snapshot fills it in place.
        app.model.load_layout(None);
        app.model.first_run = false;
        app.model.read_only = true;
        #[cfg(unix)]
        {
            let (tx, rx) = std::sync::mpsc::channel();
            let (edit_tx, edit_rx) = std::sync::mpsc::channel();
            app.canvas_rx = Some(rx);
            app.uplink = Some(edit_tx);
            std::thread::spawn(move || {
                infiniterm_core::backend::join_client::run_canvas_client(host, tx, edit_rx)
            });
        }
        #[cfg(windows)]
        let _ = host;
    } else {
        app.model
            .load_layout(infiniterm_core::layout_file::read_layout().as_deref());
    }
    // The omnibox ranks against this; a missing file is an empty history.
    app.model.history =
        infiniterm_core::omni::history::History::load(&infiniterm_core::paths::history_path());
    // Sessions this app left running that no card came back for: a crash's
    // litter. Only when the canvas actually loaded, because a save file that
    // failed to parse claims nothing and would make every session an orphan.
    if app.model.loaded {
        let claimed: Vec<String> = app
            .model
            .cards
            .iter()
            .filter_map(|c| c.session.clone())
            .collect();
        app.backend.pty.kill_orphans(&claimed);
    }
    // Drafts belong to cards; one whose card is gone is a leak, not a backup.
    if !app.model.read_only {
        let keep: Vec<String> = app.model.cards.iter().map(|c| c.id.clone()).collect();
        infiniterm_core::files::draft_prune(&keep);
    }
    start_updater(app);
    start_join(app);
    app.perform_effects();
    if !app.backend.socket_ok {
        app.model
            .notify("could not bind the socket: hooks and ift are off");
    } else if let Some(why) = app.backend.fell_back.clone() {
        app.model.notify(&why);
    }
}

/// One instance, as the reference's single-instance plugin enforced it:
/// the endpoint is the lock (`infiniterm-core`'s `transport`, a unix socket
/// or a named pipe). A second launch on the same data dir activates the
/// first and exits before it could race it for the save file.
#[cfg(not(windows))]
pub fn another_instance_holds_the_socket() -> bool {
    infiniterm_core::transport::is_live(&infiniterm_core::paths::socket_path())
}

/// Two questions on Windows, not one: something is listening AND the process
/// that claimed the endpoint still exists.
///
/// A terminated process is not reaped while a thread of it is stuck in the
/// kernel, and CEF leaves one that is, so the pipe goes on accepting
/// connections for about forty seconds after the app has gone. A relaunch
/// inside that window was told the endpoint was held and exited, which reads
/// as "infiniterm will not start" (measured 2026-09-25). See
/// `infiniterm_core::instance` for why this cannot let two instances onto
/// one save file, which an earlier attempt at the same problem did.
#[cfg(windows)]
pub fn another_instance_holds_the_socket() -> bool {
    let data = infiniterm_core::paths::app_support_dir();
    infiniterm_core::instance::holds_the_endpoint(
        infiniterm_core::transport::is_live(&infiniterm_core::paths::socket_path()),
        infiniterm_core::instance::owner(&data),
        infiniterm_core::instance::process_alive,
    )
}

/// curl, not an HTTP crate: one endpoint, off by default, and this app
/// already shells out to git, ps, lsof and open. `-s` keeps the progress
/// meter off stderr; `--max-time` is why a DNS stall cannot hold a frame.
fn suggest_args(query: &str) -> Vec<String> {
    vec![
        "-s".into(),
        "--max-time".into(),
        infiniterm_core::omni::suggest::SUGGEST_TIMEOUT_S.into(),
        infiniterm_core::omni::suggest::suggest_url(query),
    ]
}

/// Anything that goes wrong is no suggestions: the omnibox's local results
/// are already on screen and must not be disturbed by this.
fn fetch_suggestions(query: &str) -> Vec<String> {
    let Ok(out) = std::process::Command::new("curl")
        .args(suggest_args(query))
        .output()
    else {
        return vec![];
    };
    infiniterm_core::omni::suggest::parse_suggest(&String::from_utf8_lossy(&out.stdout))
}

/// Every hook event and what it did to the card's state, appended to
/// `agent.log` beside the save file. EVERY event, not only the ones that
/// changed something: a card that flickers is usually being told the same
/// thing repeatedly, and a log of changes alone hides that.
///
/// Truncated when it passes AGENT_LOG_MAX_BYTES at a write, so it cannot
/// grow without bound in a long-running app.
fn log_agent_event(
    report: &infiniterm_core::hooks::HookReport,
    before: Option<infiniterm_core::agent_state::AgentState>,
    after: Option<infiniterm_core::agent_state::AgentState>,
) {
    let (Some(before), Some(after)) = (before, after) else {
        return;
    };
    let short: String = report.card_id.chars().take(8).collect();
    let arrow = if before == after {
        format!("{:<7} (unchanged)", after.name())
    } else {
        format!("{:<7} -> {}", before.name(), after.name())
    };
    append_agent_log(&format!("{short}  {:<18} {arrow}", report.event));
}

/// One line, stamped, appended. Truncated when it passes the cap so it
/// cannot grow without bound in an app that runs for weeks.
fn append_agent_log(line: &str) {
    use std::io::Write;
    let path = infiniterm_core::paths::agent_log_path();
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > AGENT_LOG_MAX_BYTES) {
        let _ = std::fs::remove_file(&path);
    }
    let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    else {
        return;
    };
    let _ = writeln!(
        file,
        "{}  {line}",
        infiniterm_core::transcript::clock_ms(crate::now_ms())
    );
}

/// Enough for days of turns, small enough to open in an editor.
const AGENT_LOG_MAX_BYTES: u64 = 512 * 1024;

/// How long one ntfy request may take before it is given up (#616).
const PUSH_TIMEOUT_SECS: &str = "5";

/// Posts the pushes to ntfy from a background thread, with `curl` like the
/// omnibox suggestions and the updater (no HTTP crate). The topic file is
/// read now, so changing it needs no restart; with no topic nothing leaves
/// the machine. A failure is one line in `agent.log`, never a notice.
fn send_pushes(server: String, pushes: Vec<infiniterm_core::push_notify::Push>) {
    use infiniterm_core::push_notify as pn;
    let path = infiniterm_core::paths::config_dir().join(pn::TOPIC_FILE);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let topic = match pn::parse_topic_file(&text) {
        Ok(Some(topic)) => topic,
        Ok(None) => return,
        Err(why) => {
            append_agent_log(&format!("[push] {why}"));
            return;
        }
    };
    if !(server.starts_with("https://") || server.starts_with("http://")) {
        append_agent_log(&format!("[push] notify.ntfy.server is not a URL: {server}"));
        return;
    }
    std::thread::spawn(move || {
        for push in &pushes {
            if let Err(why) = post_json(&server, &pn::json_body(&topic, push)) {
                append_agent_log(&format!("[push] {}: {why}", push.title));
            }
        }
    });
}

/// The Mac's name for the phone, read once at startup (two short commands).
fn computer_name() -> String {
    let run = |cmd: &str, args: &[&str]| {
        std::process::Command::new(cmd)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    };
    let scutil = run("scutil", &["--get", "ComputerName"]);
    let hostname = if scutil.trim().is_empty() {
        run("hostname", &[])
    } else {
        String::new()
    };
    infiniterm_core::push_notify::host_label(&scutil, &hostname)
}

/// The first six characters of a push id: enough to tell devices apart in a
/// log line without writing the id, which is what addresses a phone.
fn short_id(id: &str) -> String {
    format!("{}…", id.chars().take(6).collect::<String>())
}

struct RelayJob {
    host: String,
    alert: Option<infiniterm_core::push_notify::RelayAlert>,
    cards: Vec<infiniterm_core::push_notify::ColouredCard>,
}

/// Queues a relay push for the one sender thread. One thread, not one per
/// effect: the card list is state, so an older list must never reach the
/// relay after a newer one. The thread also keeps the file reads and the
/// clean-up writes off the UI thread and one at a time.
fn send_relay_pushes(
    host: String,
    alert: Option<infiniterm_core::push_notify::RelayAlert>,
    cards: Vec<infiniterm_core::push_notify::ColouredCard>,
) {
    use std::sync::{mpsc, OnceLock};
    static SENDER: OnceLock<mpsc::Sender<RelayJob>> = OnceLock::new();
    let tx = SENDER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<RelayJob>();
        std::thread::spawn(move || {
            for job in rx {
                run_relay_job(job);
            }
        });
        tx
    });
    let _ = tx.send(RelayJob { host, alert, cards });
}

/// Posts to the relays in the devices file, one request per url (split at
/// the relay's id cap). Ids the relay reports gone are dropped from the
/// file. The file is read per job, so `ift push add` needs no restart; with
/// no file nothing leaves the machine. A failure is one line in
/// `agent.log`, never a notice.
fn run_relay_job(job: RelayJob) {
    use infiniterm_core::push_notify as pn;
    let RelayJob { host, alert, cards } = job;
    let path = infiniterm_core::paths::config_dir().join(pn::DEVICES_FILE);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let devices = match pn::parse_devices_file(&text) {
        Ok(devices) => devices,
        Err(why) => {
            append_agent_log(&format!("[push] {why}"));
            return;
        }
    };
    let mut gone: Vec<String> = Vec::new();
    for (url, ids) in &pn::group_by_url(&devices) {
        let endpoint = format!("{}/v1/push", url.trim_end_matches('/'));
        for chunk in ids.chunks(pn::RELAY_IDS_MAX) {
            let sent: Vec<&str> = chunk.iter().map(String::as_str).collect();
            let body = pn::relay_body(&sent, &host, alert.as_ref(), &cards);
            let result = post_json_reply(&endpoint, &body)
                .and_then(|(status, reply)| pn::relay_gone(status, &reply));
            match result {
                Ok(ids) => gone.extend(ids),
                Err(why) => {
                    let first = sent.first().map(|s| short_id(s)).unwrap_or_default();
                    // The host only: a url may carry `user:pass@`.
                    let host = pn::url_host(url);
                    append_agent_log(&format!("[push] relay {host} ({first}): {why}"));
                }
            }
        }
    }
    if gone.is_empty() {
        return;
    }
    // Read again: `ift push add` may have changed the file meanwhile. An add
    // from another process between this read and the rename is lost, and the
    // phone does not add itself again, so it needs `ift push add` once more.
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Ok(current) = pn::parse_devices_file(&text) else {
        return;
    };
    let kept = pn::remove_gone(&current, &gone);
    if kept.len() == current.len() {
        return;
    }
    // Private: the ids address phones.
    match infiniterm_core::files::write_private_atomically(&path, &pn::devices_file_text(&kept)) {
        Ok(()) => append_agent_log(&format!(
            "[push] dropped {} device(s) the relay no longer knows",
            current.len() - kept.len()
        )),
        Err(e) => append_agent_log(&format!("[push] cannot update {}: {e}", pn::DEVICES_FILE)),
    }
}

/// Like `post_json`, but returns the HTTP status and the body, because the
/// relay answers 404 and 429 with meaning. No `-f`: only a transport
/// failure (timeout, DNS) is an `Err`.
fn post_json_reply(url: &str, body: &str) -> Result<(u16, String), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("curl")
        .args(["-sS", "--max-time", PUSH_TIMEOUT_SECS])
        .args(["-w", "\n%{http_code}"])
        .args([
            "-H",
            "Content-Type: application/json",
            "--data-binary",
            "@-",
        ])
        .args(["--url", url])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(body.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.lines().last().unwrap_or("failed").trim().to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let (reply, code) = text.rsplit_once('\n').unwrap_or(("", &text));
    let status = code
        .trim()
        .parse::<u16>()
        .map_err(|_| "curl: no status".to_string())?;
    Ok((status, reply.to_string()))
}

fn post_json(url: &str, body: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("curl")
        .args(["-fsS", "--max-time", PUSH_TIMEOUT_SECS])
        .args([
            "-H",
            "Content-Type: application/json",
            "--data-binary",
            "@-",
        ])
        .args(["--url", url])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(body.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| format!("curl: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(err.lines().last().unwrap_or("failed").trim().to_string())
}

/// The `.app` an executable lives in: `.../x.app/Contents/MacOS/x` is three
/// ancestors up. `None` for a bare binary, which is what `cargo run` and
/// every test is, and which must not be "restarted" into anything. Linux
/// has no bundle: its restart and update go through `current` instead.
#[cfg(target_os = "macos")]
fn bundle_of(exe: &std::path::Path) -> Option<&std::path::Path> {
    exe.ancestors()
        .nth(3)
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
}

/// What an update replaces on Windows: the folder the exe sits in, which is
/// what `tools/dist.ps1` produces and what somebody unpacks. There is no
/// bundle to walk up to and no install location to insist on; whether that
/// folder may be updated at all is `update::applies_to`.
#[cfg(windows)]
fn bundle_of(exe: &std::path::Path) -> Option<&std::path::Path> {
    exe.parent()
}

/// Arranges for this app bundle to be reopened once this process is gone.
///
/// Nothing inside a process can outlive it, so the waiting is done by a
/// detached `/bin/sh` that polls our pid and then runs `open`. `open` and
/// not `exec`: the relauncher must not become the app, or the new instance
/// inherits a shell's environment and every card claims to be running under
/// whatever started it (the trap `local_pty::terminal_identity` exists for).
///
/// The wait is a poll rather than a signal because the child cannot wait on
/// a process that is not its own. 100 ms is below noticing and costs a few
/// wakeups at most: a quit takes well under a second.
/// The updater, for the app installed in an Applications folder and never
/// for a scratch instance or a development bundle (`update::applies_to`).
/// The staging dir from the last run is emptied first: it holds the bundle
/// the last update moved aside, or a download nobody installed.
fn start_updater(app: &mut AppView) {
    // The status bar's build number, which is the whole of the updater that
    // Windows has so far. It is stamped into the binary there rather than
    // read back out of a bundle, so there is nothing to find first; see
    // `updater::build_of`.
    #[cfg(not(target_os = "macos"))]
    {
        app.build = crate::updater::build_of(std::path::Path::new(""));
    }
    #[cfg(target_os = "macos")]
    {
        app.build = std::env::current_exe()
            .ok()
            .and_then(|exe| bundle_of(&exe).and_then(crate::updater::build_of));
    }
    if std::env::var_os("INFINITERM_DATA_DIR").is_some() {
        return;
    }
    // Linux (#840): an install.sh install stages a newer build beside the
    // running one and a restart moves `current` to it; a Homebrew install
    // learns a newer build is out and `brew upgrade` (`updater.rs`).
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use infiniterm_core::update::{linux_install, linux_method, LinuxInstall};
        let exe = std::env::current_exe()
            .ok()
            .and_then(|exe| infiniterm_core::paths::canonical(exe).ok());
        let install = exe
            .as_deref()
            .and_then(|exe| linux_install(exe.parent()?, &home_dir()));
        if let (Some(install), Some(running)) = (install, app.build) {
            // `<root>/<version>/infiniterm`: the root is two folders up.
            let root = match install {
                LinuxInstall::Script => exe
                    .as_deref()
                    .and_then(|e| e.parent()?.parent())
                    .map(std::path::Path::to_path_buf),
                LinuxInstall::Brew => None,
            };
            app.updater = Some(crate::updater::start_linux(running, install, root));
            app.model.update_state = infiniterm_core::update::UpdateState::Current;
            app.model.update_method = linux_method(install);
        }
    }
    // macOS and Windows: download, check, stage, swap at the next restart.
    #[cfg(any(target_os = "macos", windows))]
    {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let Some(bundle) = bundle_of(&exe) else {
            return;
        };
        if !infiniterm_core::update::applies_to(bundle, &home_dir()) {
            return;
        }
        let dir = infiniterm_core::paths::app_support_dir().join("update");
        crate::updater::clean(&dir);
        let Some(running) = crate::updater::build_of(bundle) else {
            // Windows stamps this at compile time, so a build without one is
            // a `cargo build` rather than a release; macOS reads it from the
            // bundle's plist.
            eprintln!("[infiniterm] no build number in this build; updates are off");
            return;
        };
        app.updater = Some(crate::updater::start(bundle.to_path_buf(), running, dir));
        app.model.update_state = infiniterm_core::update::UpdateState::Current;
        app.model.update_method = infiniterm_core::update::METHOD_APP;
    }
}

impl AppView {
    /// What the updater thread found, into the chrome: a staged update
    /// gets a notice and the status bar's hint; a check somebody asked for
    /// says how it went.
    fn drain_updates(&mut self) {
        let Some(u) = &mut self.updater else { return };
        let mut said: Option<String> = None;
        while let Ok(e) = u.events.try_recv() {
            said = Some(match e {
                crate::updater::UpdateEvent::Ready(s) => {
                    let text = format!(
                        "infiniterm {} ({}) is ready: restart to install (Cmd+Ctrl+Shift+R)",
                        s.version, s.build
                    );
                    self.model.update_state = infiniterm_core::update::UpdateState::Ready {
                        version: s.version.clone(),
                        build: s.build,
                    };
                    u.staged = Some(s);
                    text
                }
                crate::updater::UpdateEvent::Available {
                    version,
                    build,
                    hint,
                } => {
                    u.available = Some((build, hint));
                    self.model.update_state = infiniterm_core::update::UpdateState::Available {
                        version: version.clone(),
                        build,
                    };
                    format!("infiniterm {version} ({build}) is out. To install it: {hint}")
                }
                crate::updater::UpdateEvent::UpToDate => {
                    self.model.update_state = infiniterm_core::update::UpdateState::Current;
                    "infiniterm is up to date".into()
                }
                crate::updater::UpdateEvent::Failed(e) => {
                    self.model.update_state =
                        infiniterm_core::update::UpdateState::Failed(e.clone());
                    format!("update check failed: {e}")
                }
            });
        }
        if let Some(text) = said {
            // After the "checking for updates…" line, which a fast answer
            // would otherwise wipe before it could be read.
            self.model.notify_after_read(text);
            self.redraw = true;
        }
    }

    /// Linux, an install.sh install (#840): `current` moves to the staged
    /// version in one rename, the version folders other than the new and the
    /// running one go (install.sh keeps two), and a waiter starts the app
    /// through `current` once this process is gone. The running binary stays
    /// mapped until the exit, and the `iftd` daemons it started keep running
    /// for the new app to adopt. If the waiter cannot start, `current` goes
    /// back and the app keeps running.
    #[cfg(all(unix, not(target_os = "macos")))]
    fn install_linux_update(&mut self) {
        use infiniterm_core::linux_update::{current_version, prune, repoint_current};
        let Some(u) = &self.updater else { return };
        let Some(staged) = u.staged.clone() else {
            return;
        };
        let root = u.dir.clone();
        let Some(new) = staged
            .app
            .file_name()
            .and_then(|n| n.to_str())
            .map(String::from)
        else {
            return;
        };
        let old = current_version(&root);
        if let Err(e) = repoint_current(&root, &new) {
            self.model
                .notify(format!("could not install the update: {e}"));
            return;
        }
        let exe = root.join("current").join("infiniterm");
        self.flush_save();
        let script =
            infiniterm_core::update::relaunch_script(std::process::id(), &exe.to_string_lossy());
        match spawn_waiter(&script) {
            Ok(()) => {
                let keep: Vec<&str> = std::iter::once(new.as_str())
                    .chain(old.as_deref())
                    .collect();
                prune(&root, &keep);
                self.announce_restart(&staged.version);
                leave_now()
            }
            Err(e) => {
                if let Some(old) = old {
                    let _ = repoint_current(&root, &old);
                }
                self.model
                    .notify(format!("could not start the update: {e}"));
            }
        }
    }

    /// Hands the swap to a waiter that runs once this process is gone
    /// (`update::swap_script`), then quits. The Applications folder must be
    /// writable by this user, or the move would fail after we had already
    /// gone; checked first, and said.
    fn install_update_and_restart(&mut self) {
        #[cfg(all(unix, not(target_os = "macos")))]
        self.install_linux_update();
        #[cfg(any(target_os = "macos", windows))]
        self.install_bundle_update();
    }

    /// The Mac's and Windows's half of `install_update_and_restart`.
    #[cfg(any(target_os = "macos", windows))]
    fn install_bundle_update(&mut self) {
        let Some(u) = &self.updater else { return };
        let Some(staged) = u.staged.clone() else {
            return;
        };
        // The app on disk may be newer than what was staged (installed
        // since): then this is a plain restart, and the stale download goes.
        let on_disk = std::fs::read_to_string(u.bundle.join("Contents/Info.plist"))
            .ok()
            .and_then(|t| infiniterm_core::update::plist_build(&t));
        if !infiniterm_core::update::staged_is_newer(staged.build, on_disk) {
            let _ = std::fs::remove_dir_all(&staged.app);
            if let Some(u) = self.updater.as_mut() {
                u.staged = None;
            }
            self.flush_save();
            if relaunch_after_exit().is_ok() {
                self.announce_restart("");
                std::process::exit(0);
            }
            return;
        }
        let parent = u.bundle.parent().unwrap_or(std::path::Path::new("/"));
        let probe = parent.join(".infiniterm-update-probe");
        if std::fs::write(&probe, b"").is_err() {
            self.model.notify(format!(
                "cannot replace the app: {} is not writable; install the DMG from the releases page",
                parent.display()
            ));
            return;
        }
        let _ = std::fs::remove_file(&probe);
        // The old app moved out of the way, deleted at the next launch by
        // `updater::clean`. A bundle on macOS; on Windows the release is a
        // plain folder, and a `.app` suffix there would only be confusing.
        let aside = if cfg!(windows) {
            u.dir.join(format!("old-{}", std::process::id()))
        } else {
            u.dir.join(format!("old-{}.app", std::process::id()))
        };
        // The joined windows running now restart after the swap too (#658):
        // each is another process of this bundle, with no updater of its own.
        #[cfg(unix)]
        let viewers: Vec<String> = infiniterm_core::update::live_viewer_dirs(
            &home_dir().join(".infiniterm").join("joins"),
        )
        .iter()
        .map(|d| d.to_string_lossy().into_owned())
        .collect();
        #[cfg(not(windows))]
        let script = infiniterm_core::update::swap_script_with_viewers(
            std::process::id(),
            &u.bundle.to_string_lossy(),
            &staged.app.to_string_lossy(),
            &aside.to_string_lossy(),
            // The new app starts as this one is (a viewer stays a viewer).
            &infiniterm_core::update::relaunch_env(),
            &viewers,
        );
        // Windows' waiter inherits the environment and needs nothing; it has
        // no joined windows.
        #[cfg(windows)]
        let script = infiniterm_core::update::swap_script(
            std::process::id(),
            &u.bundle.to_string_lossy(),
            &staged.app.to_string_lossy(),
            &aside.to_string_lossy(),
        );
        self.flush_save();
        // `spawn_waiter`, not a bare `/bin/sh`, which is what this used to
        // be on both platforms: Windows has no /bin/sh, so every Windows
        // update got as far as downloading, verifying and staging and then
        // failed at the last step with "could not start the update". It
        // also has to break away from the job, or it would be killed by the
        // exit below before it could do anything.
        match spawn_waiter(&script) {
            // After the waiter is running, so viewers are never told of a
            // restart that failed to start.
            Ok(()) => {
                self.announce_restart(&staged.version);
                leave_now()
            }
            Err(e) => self
                .model
                .notify(format!("could not start the update: {e}")),
        }
    }
}

/// End the app, from anywhere that means to.
///
/// Four callers: the window closing, Reload, Restart, and installing an
/// update. They all have the same two obligations and it is not obvious
/// that they do, which is why this is one function and not four exits.
///
/// Give up the endpoint claim, because the named pipe outlives the process
/// by about half a minute on Windows and the claim file is what tells the
/// next launch nobody is behind it (`infiniterm_core::instance`).
///
/// Then leave WITHOUT running teardown. `std::process::exit` runs every
/// DLL's detach and libcef's does not return, which hung a Restart with the
/// waiter already running and the app still on screen (2026-09-26). The job
/// object takes the subprocesses; see `infiniterm_core::job::exit_now`.
///
/// Callers must have flushed anything they care about first: this does not
/// come back.
pub fn leave_now() -> ! {
    #[cfg(windows)]
    {
        infiniterm_core::instance::release(&infiniterm_core::paths::app_support_dir());
        infiniterm_core::job::exit_now()
    }
    #[cfg(not(windows))]
    std::process::exit(0)
}

/// Starts a script that must OUTLIVE this process: the waiter that reopens
/// the app, or the one that swaps an update in once the exe is unlocked.
///
/// The one place that knowledge lives, because getting it wrong is silent
/// on both platforms — the waiter dies and Restart simply does nothing.
#[cfg(not(windows))]
fn spawn_waiter(script: &str) -> Result<(), String> {
    std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// PowerShell, the only shell Windows is sure to have.
///
/// CREATE_BREAKAWAY_FROM_JOB is what makes this work at all: every process
/// infiniterm starts is in the job that kills the tree when the app ends
/// (`infiniterm_core::job`), and a waiter for the app's exit that dies with
/// the app is a waiter that never runs. The job allows the breakaway; this
/// asks for it. CREATE_NO_WINDOW keeps the console from flashing over
/// whatever is on screen, which `-WindowStyle Hidden` alone does not.
#[cfg(windows)]
fn spawn_waiter(script: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(infiniterm_core::shell_cmd::default_shell())
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
        .creation_flags(CREATE_BREAKAWAY_FROM_JOB | CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Linux: the same binary again once this process is gone, through
/// `current` for an install.sh install (`paths::stable_install_path`), so a
/// restart after an install.sh run starts the version it installed. There
/// is no bundle and no `open`; the waiter is a child, so the environment
/// carries over by itself.
#[cfg(all(unix, not(target_os = "macos")))]
fn relaunch_after_exit() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = infiniterm_core::paths::canonical(&exe).unwrap_or(exe);
    let stable = infiniterm_core::paths::stable_install_path(&exe);
    let exe = if stable.is_file() { stable } else { exe };
    spawn_waiter(&infiniterm_core::update::relaunch_script(
        std::process::id(),
        &exe.to_string_lossy(),
    ))
}

#[cfg(target_os = "macos")]
fn relaunch_after_exit() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let bundle = bundle_of(&exe).ok_or("not running from an .app bundle")?;
    // `open` does not pass this process's environment on, so a viewer (or a
    // scratch instance) would come back as a plain app: its variables go as
    // `--env` (#583).
    spawn_waiter(&format!(
        "while kill -0 {pid} 2>/dev/null; do sleep 0.1; done; exec {open}",
        pid = std::process::id(),
        open = infiniterm_core::update::open_command(
            &bundle.to_string_lossy(),
            &infiniterm_core::update::relaunch_env()
        ),
    ))
}

#[cfg(windows)]
fn relaunch_after_exit() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    spawn_waiter(&format!(
        "Wait-Process -Id {pid} -ErrorAction SilentlyContinue; Start-Process -FilePath {exe}",
        pid = std::process::id(),
        exe = infiniterm_core::drop::quote_for(
            &exe.to_string_lossy(),
            infiniterm_core::shell_cmd::ShellKind::PowerShell
        ),
    ))
}

#[cfg(test)]
mod tests {
    /// Manual: hits the live relay with a made-up id and expects the empty
    /// 404, which `relay_gone` must not turn into "gone". Run with `--ignored`.
    #[test]
    #[ignore]
    fn live_relay_unknown_id_is_not_dropped() {
        let id = "A".repeat(43);
        let body = infiniterm_core::push_notify::relay_body(&[&id], "Mac", None, &[]);
        let url = "https://infiniterm-push.tarik-kavaz.workers.dev/v1/push";
        let (status, reply) = super::post_json_reply(url, &body).unwrap();
        eprintln!("status {status} body {reply:?}");
        assert_eq!(status, 404);
        assert!(infiniterm_core::push_notify::relay_gone(status, &reply).is_err());
    }

    // What an update replaces on Windows: the folder somebody unpacked,
    // whatever it is called and wherever it is.
    #[cfg(windows)]
    #[test]
    fn the_folder_is_the_one_the_executable_sits_in() {
        use std::path::Path;
        assert_eq!(
            bundle_of(Path::new(r"C:\Program Files\infiniterm\infiniterm.exe")),
            Some(Path::new(r"C:\Program Files\infiniterm"))
        );
        assert_eq!(bundle_of(Path::new("infiniterm.exe")), Some(Path::new("")));
    }
    use super::*;

    // Three up and it must be the bundle, or `open` gets handed a path
    // that is not an app and the restart quits into nothing. macOS only:
    // Windows has no bundle to walk up to and `bundle_of` is the exe's own
    // folder there.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_bundle_is_three_above_the_executable() {
        use std::path::Path;
        assert_eq!(
            bundle_of(Path::new(
                "/Applications/infiniterm.app/Contents/MacOS/infiniterm"
            )),
            Some(Path::new("/Applications/infiniterm.app"))
        );
        // cargo's own binary, which is what every test and `cargo run` is.
        assert_eq!(
            bundle_of(Path::new(
                "/Users/x/Code/infiniterm/target/debug/infiniterm"
            )),
            None
        );
        assert_eq!(bundle_of(Path::new("/infiniterm")), None);
    }

    // The argument list is the part that can be wrong: without --max-time a
    // DNS stall would keep a thread alive for the system's timeout.
    #[test]
    fn the_suggest_command_is_bounded_and_quiet() {
        let args = suggest_args("rust");
        assert!(args.contains(&"--max-time".to_string()));
        assert!(args.contains(&infiniterm_core::omni::suggest::SUGGEST_TIMEOUT_S.to_string()));
        assert!(args.contains(&"-s".to_string()), "no progress meter");
        assert!(args.last().unwrap().contains("q=rust"));
    }
}
