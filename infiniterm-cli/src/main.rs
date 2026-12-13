//! `ift` — the terminal as a way into the canvas.
//!
//! Every card has a terminal in it, and a terminal is the best command interface
//! anyone has built. Typing a path should be enough to open it; that is what this
//! is for. It is NOT agent integration — hooks already solved reporting, one-way,
//! which is the right shape for state.
//!
//! Every verb here that performs an action is also a command in the app, so it
//! shows up in the palette. The reverse is deliberately not true: zoom, fit and
//! maximise stay palette-only, because nobody zooms a canvas by typing into a
//! terminal, and a CLI that accepted them would double the surface that has to
//! keep working in exchange for nothing.
//!
//! That is what keeps the verb set FIXED rather than a fuzzy-matched view of the
//! command registry: no ranking here, no ambiguity to report, and no matcher that
//! could drift from the palette's.
//!
//! Exit codes are API once anything scripts against them: 0 success, 1 infiniterm
//! is not running, 2 bad usage; `ift licence` adds 3 (rejected) and 4 (Lemon
//! Squeezy unreachable) for itself only.

mod attach;
mod claude_hooks;
mod antigravity_hooks;
mod cursor_hooks;
mod completion;
// Remote instances, join, serve and the proxy behind them ride on unix
// sockets, ssh stdio and `iftd`; none of it exists on Windows. The verbs stay
// in the table and answer with one line (`unix_only_verb`).
#[cfg(unix)]
mod connect;
#[cfg(unix)]
mod install;
#[cfg(unix)]
mod join;
mod licence_cmd;
mod push_cmd;
#[cfg(unix)]
mod phone_cmd;
mod update_sign_cmd;
#[cfg(unix)]
mod proxy;
// What the unix and the Windows proxy share, and the Windows half: only
// `proxy join` exists there.
mod proxy_join;
#[cfg(windows)]
mod proxy_win;
#[cfg(unix)]
mod serve;
mod skill;
mod socket;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
ift — drive infiniterm from a shell

  ift                        launch infiniterm, or focus it if it is running
  ift <path>                 open a directory as a terminal card, a file as an
                             editor card; file:42 or file:42:7 opens at a line.
                             Run inside a card, a file opens IN PLACE over it
                             and ift waits until you close it, like vim, so
                             EDITOR=ift works for git commit. A file that
                             does not exist opens empty and the first save
                             creates it (any word that is not a command
                             below is taken as one); its directory must
                             exist
  ift -n <path>              a file in a card of its own, returning at once
  ift -t <path> [card]       a file as a tab of an editor card: the card's
                             number (2 or #2) or id, else the focused editor
                             card, else a card of its own
  ift diff [path]            changes against git HEAD, as a card: a tree of the
                             changed files under path (the current directory
                             without one) and each file's diff
  ift ls                     cards: id, group, directory, state, remote, number
                             (the #7 on the card's label); a table on a
                             terminal, tab separated without a header into a pipe
  ift ls --agents            the cards with an agent: number, agent, session
                             id, state, directory, tab separated; the session
                             id is what `claude --resume` takes
  ift sessions [--full]      session daemons still running, app or no app:
                             card number and label (or directory) on a
                             terminal, every column with --full (id, pid,
                             cwd, command, started, card, label); into a
                             pipe always every column, tab separated, no
                             header
  ift attach <id|#N>         connect a session's shell to this terminal, by
                             its id or by the card's number (#7 on its
                             label, the same after a reboot; the id is not);
                             Ctrl-\\ (0x1c) detaches, leaving it running
  ift --version              the version of this ift
  ift connect <[user@]host> [--name N] [--color RRGGBB] [--check] [--install]
  ift serve [--detach|--stop]
                             hold this Mac's saved canvas and its cards for
                             viewers (ift join) with the app closed; --detach
                             runs it in the background, --stop ends it (the
                             cards keep running; the app takes over at its
                             next launch)
  ift join <[user@]host> [--name N] [--color RRGGBB] [--check]
                             a viewer window on the canvas running on host
                             open a second infiniterm for a host: its own
                             window, Dock icon and canvas, with terminal cards
                             that run on that host over ssh (key login; ift
                             and iftd installed there). Connecting again
                             brings the same cards back. --check only tests
                             the host. --install first puts ift and iftd on
                             a Linux host (this version's package, sent over
                             ssh; --from <file> uses a file, --platform
                             linux-x86_64|linux-aarch64 skips asking the
                             host). For a user other than root it also
                             appends one line to ~/.profile (and to
                             ~/.bash_profile or ~/.zprofile if they exist)
                             that puts ~/.local/bin on the PATH; a file that
                             already names it or is a symlink is left alone.
                             Settings start with the defaults.
  ift workspaces             workspaces left to right: id, name, cards, and *
                             on the one on screen; a table on a terminal,
                             tab separated without a header into a pipe
  ift terminal [--workspace <id|name|new>] [--name <text>] [--] <dir>...
                             a terminal card whose shell starts in each folder,
                             on the workspace on screen, the last one
                             focused; starts infiniterm first when it is not
                             running (what Finder's Services > Open in
                             infiniterm does). --workspace opens them on that
                             workspace (an id or an exact name) and shows it;
                             new makes one, named by --name
  ift send <card> [text] [--enter] [--key NAME]...
                             type into a card's shell, without moving the
                             focus; the card is its number (#7) or its id;
                             keys: enter esc tab backspace ctrl-c ctrl-d
                             ctrl-l ctrl-z up down left right
  ift read <card> [--lines N] [--all] [--ansi]
                             print what a card's terminal shows (the last N
                             lines of it; --all reaches into the history;
                             --ansi keeps the screen's colours as escape
                             sequences, and does not go with --all)
  ift focus <card>           go to a card as the palette does: show its
                             workspace, focus it and fit it; needs a running
                             app, and does not bring its window to the front
                             (bare `ift` does that)
  ift browse <file|address>...
                             open each in a browser card, beside this card:
                             an address as it is, a path that exists as a
                             file:// address (relative to the shell's folder);
                             a missing path is refused; returns at once
  ift close <card>           close a card like Cmd+W; a locked card refuses
  ift clear-state <card>     clear a card's state colour (done, waiting,
                             failed) without focusing it
  ift move <card> <workspace>
                             move a card to another workspace (an id or an
                             exact name) into its first free slot, as the
                             palette's move does; the view stays
  ift card protect <card> on|off
                             lock a card against closing, or unlock it,
                             without focusing it
  ift card reopen            reopen the last closed card on the workspace it
                             was closed from, without focusing it; prints
                             its id
  ift workspace saved [--nul]
                             the saved workspaces' names, one per line (each
                             ended by a NUL byte with --nul); needs no app
  ift workspace save <workspace> <name> [--replace]
                             save a workspace (an id or an exact name) under
                             a name; a name already saved needs --replace;
                             prints the name the file got
  ift workspace open <name>  open a saved workspace as a new workspace and
                             print its id
  ift workspace delete <name>
                             delete a saved workspace and print the name its
                             file had; needs no app
  ift run <command-id>       run a registered command as the palette would,
                             on the card in focus (ift commands lists them)
  ift usage [days]           the commands and mouse gestures you used in the
                             last 30 days (or [days]), then the ones you
                             never did; from a log kept only on this Mac
  ift update status          the app's update state, one line: off, checking,
                             current, ready (a download waits for a restart),
                             available or failed, then version and build or
                             the reason, tab separated. app.update.check asks
                             for a check, app.update.install restarts into it.
                             --method adds how this install updates: app,
                             install.sh, brew or none
  ift push add <id> --server <url>
                             give a phone companion app's push id to this
                             Mac, with its relay url (https only)
  ift push remove <id>       forget a phone; ift push list shows the phones
                             with the first 6 characters of each id
  ift phone add <name>       pair a phone: make it a key restricted to this
                             Mac's own ssh, and print a QR code to scan with
                             the infiniterm app. The code holds the phone's
                             private key, so anyone who sees it can use it.
                             The address in it is --host, else the
                             Tailscale name, else the bare hostname (which
                             it warns about); --port when sshd is not on 22
  ift phone list            the paired phones, one name per line
  ift phone remove <name>    unpair a phone: its key stops working
  ift commands               every command the app registers: id, label,
                             key; the palette's list as text (the default
                             keybindings file has only the bound ones)
  ift omni <term>            what the omnibox (Cmd+L) would show for a term,
                             ranked against the real history and open cards
  ift name <text>            name the card this is run from
  ift group <name>           put this card in a group, creating it if needed
  ift licence [<email> <key>]
                             register this Mac with its commercial licence
                             key (optional; asks Lemon Squeezy once, then
                             the About window says who it is licensed to);
                             bare, says whether it is registered
  ift update-key new <file>  make the key that signs Windows releases: the
                             private half goes to <file> (never over an
                             existing one), the public half is printed;
                             update-key public <file> prints it again
  ift update-sign <manifest> --key <file>
                             sign a release manifest's tag, build and hash
                             and write the signature into it (the key file
                             can also be named by INFINITERM_UPDATE_KEY)
  ift install                put ift on $PATH (a symlink in ~/.local/bin) and
                             its zsh completion on fpath
  ift completion zsh         print the zsh completion function
  ift install-claude-hooks   wire infiniterm into ~/.claude/settings.json
  ift install-codex-hooks    wire infiniterm into ~/.codex/hooks.json (or
                             $CODEX_HOME); approve them once with /hooks
  ift install-opencode-hooks install the OpenCode plugin into
                             ~/.config/opencode/plugins (or $XDG_CONFIG_HOME)
  ift install-pi-hooks [DIR] install the Pi extension into ~/.pi/agent (or
                             $PI_CODING_AGENT_DIR, or DIR: a wrapper that
                             runs Pi against its own agent dir needs its own)
  ift install-cursor-hooks   wire infiniterm into ~/.cursor/hooks.json
                             (Cursor Agent CLI and IDE agent)
  ift install-antigravity-hooks
                             wire infiniterm into ~/.gemini/config/hooks.json
                             (Antigravity CLI, `agy`)
  ift install-extension      no longer used: browser cards load no extensions
                             (exit 2)
  ift skill                  print the guide a coding agent follows to drive
                             infiniterm with ift
  ift install-skill [--dry-run]
                             install the infiniterm agent skill: a SKILL.md
                             in ~/.claude/skills/infiniterm (and Codex's and
                             Pi's skills folders when they are set up) that
                             tells the agent to run `ift skill`

Exit codes: 0 ok, 1 infiniterm not running, 2 bad usage; for ift licence
only, 3 key or email rejected, 4 Lemon Squeezy unreachable.
";

/// Every subcommand `main` dispatches, for the completion's test: the two
/// lists must agree, and this one is the source.
pub const SUBCOMMANDS: [&str; 42] = [
    "diff",
    "ls",
    "workspaces",
    "workspace",
    "sessions",
    "attach",
    "connect",
    "serve",
    "join",
    "terminal",
    "browse",
    "send",
    "read",
    "focus",
    "close",
    "clear-state",
    "move",
    "card",
    "run",
    "omni",
    "commands",
    "usage",
    "update",
    "push",
    "phone",
    "name",
    "group",
    "install",
    "licence",
    // The American spelling runs the same code (#679); without it the word
    // was read as a file to open.
    "license",
    "update-key",
    "update-sign",
    "install-claude-hooks",
    "install-codex-hooks",
    "install-opencode-hooks",
    "install-pi-hooks",
    "install-cursor-hooks",
    "install-antigravity-hooks",
    "install-extension",
    "skill",
    "install-skill",
    "completion",
];

/// The bundle id, which is how LaunchServices finds the app wherever it was
/// put — no path to guess, and a moved .app still launches.
// Only `launch` on macOS asks `open` for it.
#[cfg(unix)]
const BUNDLE_ID: &str = "dev.ekinertac.infiniterm";

/// Whether `args` asks an install verb for help (#914): `install` or an
/// `install-*` verb with `-h` or `--help` after it. Those verbs write files
/// and read only `--dry-run`, so `ift install-skill --help` used to install.
/// Other verbs are not asked: `ift send 3 --help` sends the text.
fn wants_install_help(args: &[String]) -> bool {
    let Some(verb) = args.first() else {
        return false;
    };
    (verb == "install" || verb.starts_with("install-"))
        && args[1..].iter().any(|a| a == "-h" || a == "--help")
}

/// The lines `usage` has for `verb`: its `  ift <verb>` line and the
/// indented lines that continue it, up to the next `  ift ` line or a blank
/// one. None for a verb the usage does not list.
fn verb_usage(usage: &str, verb: &str) -> Option<String> {
    let head = format!("ift {verb}");
    let mut out = String::new();
    for line in usage.lines() {
        let body = line.trim_start();
        if out.is_empty() {
            // `ift install` must not match `ift install-skill`.
            let starts = body
                .strip_prefix(&head)
                .is_some_and(|after| after.is_empty() || after.starts_with(' '));
            if line.starts_with("  ift ") && starts {
                out.push_str(line);
                out.push('\n');
            }
        } else if body.is_empty() || line.starts_with("  ift ") {
            break;
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    (!out.is_empty()).then_some(out)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest = || args[1..].to_vec();

    if wants_install_help(&args) {
        print!("{}", verb_usage(USAGE, &args[0]).unwrap_or_else(|| USAGE.to_string()));
        return ExitCode::SUCCESS;
    }

    match args.first().map(String::as_str) {
        Some("install-claude-hooks") => install_hooks(args.contains(&"--dry-run".to_string())),
        Some("install-codex-hooks") => install_codex(args.contains(&"--dry-run".to_string())),
        Some("install-opencode-hooks") => {
            install_opencode(args.contains(&"--dry-run".to_string()))
        }
        Some("install-pi-hooks") => install_pi(
            args.iter().skip(1).find(|a| !a.starts_with("--")).map(String::as_str),
            args.contains(&"--dry-run".to_string()),
        ),
        Some("install-cursor-hooks") => {
            install_cursor(args.contains(&"--dry-run".to_string()))
        }
        Some("install-antigravity-hooks") => {
            install_antigravity(args.contains(&"--dry-run".to_string()))
        }
        Some("install-extension") => install_extension(),
        Some("skill") => {
            print!("{}", skill::GUIDE);
            ExitCode::SUCCESS
        }
        Some("install-skill") => install_skill(args.contains(&"--dry-run".to_string())),
        Some("install") => install_self(),
        Some("licence" | "license") => licence_cmd::run(&args[1..]),
        Some("update-key") => update_sign_cmd::key(&args[1..]),
        Some("update-sign") => update_sign_cmd::sign(&args[1..]),
        Some(verb @ ("connect" | "join" | "serve" | "proxy" | "askpass")) => {
            unix_only_verb(verb, &args[1..])
        }
        // Not `ift version`: any word that is not a verb is a file to open.
        Some("--version") | Some("-V") => {
            println!("ift {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("completion") => match args.get(1).map(String::as_str) {
            Some("zsh") => {
                print!("{}", completion::ZSH);
                ExitCode::SUCCESS
            }
            _ => {
                eprintln!("ift: completion takes one shell: zsh");
                ExitCode::from(2)
            }
        },
        Some("ls") if args.iter().any(|a| a == "--agents") => send("ls", rest()),
        Some("ls") => send_table("ls", &LS_HEADER),
        Some("workspaces") => send_table("workspaces", &WORKSPACES_HEADER),
        Some("workspace") => workspace_cmd(&args[1..]),
        Some("terminal") => terminal_cmd(&args[1..]),
        Some("browse") => browse_cmd(&args[1..]),
        Some("send") => send("send", rest()),
        Some("read") if args.get(1).map(String::as_str) == Some("--stream") => {
            phone_verb("read-stream", &[])
        }
        Some("read") => send("read", rest()),
        Some("focus") => send("focus", rest()),
        Some("close") => send("close", rest()),
        Some("clear-state") => send("clear-state", rest()),
        Some("move") => send("move", rest()),
        Some("card") => send("card", rest()),
        Some("run") => send("run", rest()),
        Some("commands") => send_table("commands", &["id", "label", "key"]),
        Some("usage") => send("usage", rest()),
        Some("update") => match args.get(1).map(String::as_str) {
            Some("status") => match args.get(2).map(String::as_str) {
                None => send("update-status", vec![]),
                Some("--method") => send("update-status", vec!["--method".into()]),
                Some(other) => {
                    eprintln!("ift: update status takes only --method, not {other}");
                    ExitCode::from(2)
                }
            },
            _ => {
                eprintln!("ift: update takes one word: status");
                ExitCode::from(2)
            }
        },
        Some("push") => push_cmd::run(&args[1..]),
        // The phone's own verbs (hidden, like proxy): sshd runs `phone-gate`
        // for a paired key, and `read --stream` (before the plain `read`
        // above it), `settings show` and `snippets --nul` replace shell commands.
        Some(verb @ ("phone" | "phone-gate")) => phone_verb(verb, &args[1..]),
        Some("settings") if args.get(1).map(String::as_str) == Some("show") => {
            phone_verb("settings-show", &[])
        }
        Some("snippets") if args.get(1).map(String::as_str) == Some("--nul") => {
            phone_verb("snippets-nul", &[])
        }
        Some("sessions") => attach::sessions_cmd(args.contains(&"--full".to_string())),
        Some("attach") => match args.get(1) {
            Some(id) => attach::attach(id),
            None => attach::no_id(),
        },
        Some("omni") => send("omni", rest()),
        Some("diff") => diff_path(args.get(1).map(String::as_str).unwrap_or(".")),
        Some("name") => send("name", rest()),
        Some("group") => send("group", rest()),
        // Not in USAGE on purpose. Runs a palette command by id, and the app
        // only answers it in a development build: it exists so the stress
        // harness can be driven from a script instead of by typing into the
        // palette, and UI actions are otherwise deliberately NOT ift's.
        Some("dev-run") => send("dev-run", rest()),
        Some("-n") => match new_card_path(&args) {
            Some(p) => open_path(p, false),
            None => {
                eprintln!("ift: -n takes a path");
                ExitCode::from(2)
            }
        },
        Some("-t") => match tab_args(&args) {
            Some((path, card)) => open_tab(path, card),
            None => {
                eprintln!("ift: -t takes a path and optionally a card");
                ExitCode::from(2)
            }
        },
        Some("-h") | Some("--help") => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        None => launch(),
        // A PATH beats a verb. A directory called `ls` in front of you is what you
        // meant; the verbs are checked first only so the common ones stay short.
        // Anything else is a path, existing or not: a word that is not a
        // command above is a new file, vim's way (Ekin, 2026-09-26: a rule
        // like "only if it has a dot" would be one more hidden thing). A
        // typo'd verb opens an empty editor; nothing is written unless saved.
        Some(arg) => open_path(arg, true),
    }
}

/// The verbs that need unix sockets, ssh stdio or `iftd`.
///
/// `proxy` is plumbing for the remote instances, called over ssh by the app,
/// and `askpass` is run by ssh as SSH_ASKPASS for `ift join` with no terminal
/// (#450): the question is the one argument, the answer goes to stdout, for
/// ssh alone. Both are in neither USAGE nor the completion.
#[cfg(unix)]
fn unix_only_verb(verb: &str, args: &[String]) -> ExitCode {
    match verb {
        "connect" => connect::run(args),
        "join" => join::run(args),
        "serve" => serve::run(args),
        "proxy" => proxy::run(args),
        _ => match args.first() {
            Some(prompt) => match infiniterm_core::backend::ssh_login::run_askpass(prompt) {
                Ok(answer) => {
                    println!("{answer}");
                    ExitCode::SUCCESS
                }
                Err(_) => ExitCode::from(1),
            },
            None => ExitCode::from(2),
        },
    }
}

/// `ift phone ...` and the verbs the phone runs over ssh. They edit
/// `~/.ssh/authorized_keys` and run under sshd, so they are unix only.
#[cfg(unix)]
fn phone_verb(verb: &str, args: &[String]) -> ExitCode {
    match verb {
        "phone" => phone_cmd::run(args),
        "phone-gate" => phone_cmd::gate(),
        "read-stream" => phone_cmd::read_stream(),
        "settings-show" => phone_cmd::settings_show(),
        _ => phone_cmd::snippets_nul(),
    }
}

#[cfg(windows)]
fn phone_verb(_verb: &str, _args: &[String]) -> ExitCode {
    eprintln!("ift: phone pairing is not available on Windows");
    ExitCode::from(2)
}

#[cfg(windows)]
fn unix_only_verb(verb: &str, args: &[String]) -> ExitCode {
    // `proxy join` is how a Mac viewer reaches a Windows host (the host's
    // join pipe over ssh stdio); the rest of `proxy` and every other verb
    // still need unix sockets or iftd.
    if verb == "proxy" {
        return proxy_win::run(args);
    }
    eprintln!("ift: {verb} is not available on Windows (it needs unix sockets or iftd)");
    ExitCode::from(2)
}

/// Bare `ift`: the app, the way typing `code` opens the editor.
///
/// Windows has no bundle to register and no `open -b`, so this runs the
/// `infiniterm.exe` sitting beside this binary, which is how the app is laid
/// out when a release zip is unpacked. A running instance still ends up
/// focused rather than duplicated: the second copy sees the endpoint is held
/// and exits (`hooks::listen`).
#[cfg(windows)]
fn launch() -> ExitCode {
    let app = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("infiniterm.exe")))
        .filter(|app| app.is_file());
    let Some(app) = app else {
        eprintln!("ift: no infiniterm.exe beside this binary");
        eprintln!("ift: run ift from the folder the release zip unpacked into");
        return ExitCode::from(1);
    };
    match std::process::Command::new(&app).spawn() {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ift: cannot start {}: {e}", app.display());
            ExitCode::from(1)
        }
    }
}

/// Through `open -b`, so it works from anywhere the bundle has been registered
/// (dropped into /Applications, or simply launched once). A running instance
/// is focused rather than duplicated: the app is single-instance, and `open`
/// on a running bundle activates it.
#[cfg(unix)]
fn launch() -> ExitCode {
    let status = std::process::Command::new("open")
        .args(["-b", BUNDLE_ID])
        .status();
    match status {
        Ok(s) if s.success() => ExitCode::SUCCESS,
        _ => {
            eprintln!("ift: infiniterm is not installed (no app with bundle id {BUNDLE_ID})");
            eprintln!("ift: build it with `npm run tauri build` and put the .app in /Applications");
            ExitCode::from(1)
        }
    }
}

/// `ift install` on Windows: nothing to install, just where to point PATH.
///
/// No symlink. A symlink on Windows needs Developer Mode or an elevated
/// shell, and the reason the Mac makes one (the command keeps pointing at the
/// bundle's own copy, so an update updates the command) has no equivalent
/// while the app ships as a folder you unpack yourself. Copying instead would
/// leave a stale `ift` behind after the next update, which is worse than
/// asking for one line in a profile. The zsh completion is skipped for the
/// obvious reason.
#[cfg(windows)]
fn install_self() -> ExitCode {
    let Ok(exe) = std::env::current_exe() else {
        eprintln!("ift: cannot find my own path");
        return ExitCode::from(2);
    };
    let Some(dir) = exe.parent() else {
        eprintln!("ift: {} has no parent folder", exe.display());
        return ExitCode::from(2);
    };
    println!("ift: this binary is {}", exe.display());
    let on_path = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d == dir))
        .unwrap_or(false);
    if on_path {
        println!("ift: {} is already on your PATH", dir.display());
    } else {
        println!("ift: add {} to your PATH to run ift from anywhere", dir.display());
    }
    ExitCode::SUCCESS
}

/// `ift install`: a symlink to this very binary in ~/.local/bin.
///
/// A symlink, not a copy, so the bundle's copy stays the one that runs and an
/// updated app updates the command. ~/.local/bin because it needs no sudo and
/// is on most people's PATH already; it says so when it is not.
#[cfg(unix)]
fn install_self() -> ExitCode {
    let Ok(exe) = std::env::current_exe().and_then(std::fs::canonicalize) else {
        eprintln!("ift: cannot find my own path");
        return ExitCode::from(2);
    };
    // Through `current` (install.sh) or brew's `opt`, so the link outlives
    // the versioned folder it resolved to (`paths::stable_install_path`).
    let exe = stable_or(exe);
    let bin = home().join(".local").join("bin");
    if let Err(e) = std::fs::create_dir_all(&bin) {
        eprintln!("ift: cannot create {}: {e}", bin.display());
        return ExitCode::from(2);
    }
    let link = bin.join("ift");
    // The symlink, then the completion, every time: a second `ift install`
    // after an update is how the completion gets its new subcommands, so
    // "already installed" must not stop short of it.
    let linked = matches!(std::fs::read_link(&link), Ok(target) if target == exe);
    if linked {
        println!("ift: already installed at {}", link.display());
    } else {
        if link.exists() && std::fs::read_link(&link).is_err() {
            eprintln!("ift: {} exists and is not a symlink; move it first", link.display());
            return ExitCode::from(2);
        }
        let _ = std::fs::remove_file(&link);
        if let Err(e) = std::os::unix::fs::symlink(&exe, &link) {
            eprintln!("ift: cannot link {}: {e}", link.display());
            return ExitCode::from(2);
        }
        println!("ift: {} -> {}", link.display(), exe.display());
    }
    match completion::install(&home(), std::env::var("FPATH").ok().as_deref()) {
        Ok(lines) => lines.iter().for_each(|l| println!("{l}")),
        Err(e) => eprintln!("ift: {e}"),
    }
    let on_path = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d == bin))
        .unwrap_or(false);
    if !on_path {
        println!("ift: {} is not on your PATH; add it to your shell profile", bin.display());
    }
    ExitCode::SUCCESS
}

/// Opens a path, resolved to something absolute the app can spawn a shell in.
///
/// The KIND is decided here rather than in the app: `ift` is the process standing
/// in the directory the path is relative to, and the app is not.
fn open_path(arg: &str, in_place: bool) -> ExitCode {
    let (path, line) = split_line(arg);
    let full = match resolve(path) {
        Ok(full) => full,
        Err(e) => {
            eprintln!("ift: {e}");
            return ExitCode::from(2);
        }
    };
    let kind = if full.is_dir() { "directory" } else { "file" };
    // A file, from inside a card: in place, waiting (the app's `edit`).
    if in_place && kind == "file" && socket::in_a_card() {
        let mut args = vec![full.to_string_lossy().into_owned()];
        if let Some(line) = line {
            args.push(line.to_string());
        }
        return send_waiting("edit", args);
    }
    let mut args = vec![full.to_string_lossy().into_owned(), kind.to_string()];
    if let Some(line) = line {
        args.push(line.to_string());
    }
    send("open", args)
}

/// `path` made absolute. One that exists is canonicalised; one that does
/// not is a new file, allowed only where its directory exists, since vim
/// finds that out at the first write and that is the worst moment to.
fn resolve(path: &str) -> Result<PathBuf, String> {
    // `paths::canonical`, not `fs::canonicalize`: on Windows the latter
    // returns a `\\?\` path that nothing downstream can use.
    if let Ok(full) = infiniterm_core::paths::canonical(path) {
        return Ok(full);
    }
    let given = Path::new(path);
    let name = given
        .file_name()
        .ok_or_else(|| format!("cannot resolve {path}"))?;
    let dir = match given.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let dir = infiniterm_core::paths::canonical(&dir)
        .map_err(|_| format!("no such directory: {}", dir.display()))?;
    Ok(dir.join(name))
}

/// How long `ift terminal` waits for a launched app to open its socket:
/// The window and the canvas take a few seconds to load on a cold start.
const LAUNCH_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// `ift terminal [flags] <dir>...`: resolves each path here, since the app's
/// working directory is not the caller's, and starts the app first when its
/// socket is not there. The flags go to the app untouched, which is where
/// they are parsed, so the Finder service and a script see one behaviour.
fn terminal_cmd(args: &[String]) -> ExitCode {
    let parsed = match infiniterm_core::ift::parse_terminal_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("ift: {e}");
            return ExitCode::from(2);
        }
    };
    if parsed.dirs.is_empty() {
        eprintln!("ift: terminal takes a directory");
        return ExitCode::from(2);
    }
    // The flags (and a `--` if given) go first, as typed. Resolved paths are
    // absolute, so they can never be taken for a flag by the app.
    let mut dirs: Vec<String> = args[..args.len() - parsed.dirs.len()].to_vec();
    for &p in &parsed.dirs {
        match std::fs::canonicalize(p) {
            Ok(full) if full.is_dir() => dirs.push(full.to_string_lossy().into_owned()),
            Ok(_) => {
                eprintln!("ift: not a directory: {p}");
                return ExitCode::from(2);
            }
            Err(_) => {
                eprintln!("ift: cannot resolve {p}");
                return ExitCode::from(2);
            }
        }
    }
    if !socket::running()
        && (launch() != ExitCode::SUCCESS || !socket::wait_for_socket(LAUNCH_WAIT))
    {
        eprintln!("ift: infiniterm did not start");
        return ExitCode::from(1);
    }
    send("terminal", dirs)
}

/// `ift browse <file|address>...` (#665): a browser card for each, beside the
/// card this is run from. The app only takes addresses: a path is resolved
/// HERE, from the shell's folder (`infiniterm_core::ift::browse_target`), and
/// a path that does not exist is refused before anything is sent, because a
/// missing page is almost always a typo. Returns at once, like `ift -n`.
fn browse_cmd(args: &[String]) -> ExitCode {
    if args.is_empty() {
        eprintln!("ift: browse takes a file or an address");
        return ExitCode::from(2);
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let home = infiniterm_core::paths::home_dir();
    let mut urls: Vec<String> = Vec::new();
    for a in args {
        match infiniterm_core::ift::browse_target(a, &cwd, &home.to_string_lossy()) {
            Ok(url) => urls.push(url),
            Err(e) => {
                eprintln!("ift: {e}");
                return ExitCode::from(2);
            }
        }
    }
    if !socket::running()
        && (launch() != ExitCode::SUCCESS || !socket::wait_for_socket(LAUNCH_WAIT))
    {
        eprintln!("ift: infiniterm did not start");
        return ExitCode::from(1);
    }
    send("browse", urls)
}

/// `ift diff [path]`: the changes under a directory, or of one file.
fn diff_path(arg: &str) -> ExitCode {
    let Ok(full) = infiniterm_core::paths::canonical(arg) else {
        eprintln!("ift: cannot resolve {arg}");
        return ExitCode::from(2);
    };
    let kind = if full.is_dir() { "directory" } else { "file" };
    send("diff", vec![full.to_string_lossy().into_owned(), kind.to_string()])
}

/// `file:42` and `file:42:7`, the way compilers print a location. Only when
/// the suffix parses as a number and the bare path is not itself a file, so a
/// file that really is called `a:1` still opens.
fn split_line(arg: &str) -> (&str, Option<u32>) {
    if Path::new(arg).exists() {
        return (arg, None);
    }
    let mut parts = arg.rsplitn(3, ':');
    let last = parts.next().unwrap_or("");
    let mid = parts.next();
    let rest = parts.next();
    // path:line:col -> the line is in the middle; path:line -> the line is last.
    if let (Some(mid), Some(rest)) = (mid, rest) {
        if let (Ok(line), Ok(_col)) = (mid.parse::<u32>(), last.parse::<u32>()) {
            return (rest, Some(line));
        }
    }
    if let (Some(path), Ok(line)) = (arg.rsplit_once(':').map(|(p, _)| p), last.parse::<u32>()) {
        return (path, Some(line));
    }
    (arg, None)
}

/// `ift ls`'s columns, the order the app answers in (`ift.rs`).
const LS_HEADER: [&str; 6] = ["id", "group", "directory", "state", "remote", "card"];

const WORKSPACES_HEADER: [&str; 4] = ["id", "name", "cards", "active"];

/// A listing the app answers tab-separated: a table with a header on a
/// terminal, the rows as they came into a pipe (`cut -f1` is the list of
/// ids, and stays so).
fn send_table(cmd: &str, header: &[&str]) -> ExitCode {
    use std::io::IsTerminal;
    match socket::request(cmd, vec![]) {
        Ok(reply) if reply.ok => {
            if reply.text.is_empty() {
                return ExitCode::SUCCESS;
            }
            if std::io::stdout().is_terminal() {
                let rows: Vec<Vec<String>> = reply
                    .text
                    .lines()
                    .map(|l| l.split('\t').map(str::to_string).collect())
                    .collect();
                print!("{}", attach::table(header, &rows));
            } else {
                println!("{}", reply.text);
            }
            ExitCode::SUCCESS
        }
        Ok(reply) => {
            eprintln!("ift: {}", reply.text);
            ExitCode::from(2)
        }
        Err(e) => {
            eprintln!("ift: {e}");
            ExitCode::from(1)
        }
    }
}

/// `send` for a request answered when you finish, not within seconds: no
/// read timeout, and nothing printed on success, since this runs as
/// `$EDITOR` under git, where stdout is somebody else's.
fn send_waiting(cmd: &str, args: Vec<String>) -> ExitCode {
    match socket::request_waiting(cmd, args) {
        Ok(reply) if reply.ok => ExitCode::SUCCESS,
        Ok(reply) => {
            eprintln!("ift: {}", reply.text);
            ExitCode::from(2)
        }
        Err(e) => {
            eprintln!("ift: {e}");
            ExitCode::from(1)
        }
    }
}

/// Sends one request and prints the answer.
fn send(cmd: &str, args: Vec<String>) -> ExitCode {
    match socket::request(cmd, args) {
        Ok(reply) if reply.ok => {
            if !reply.text.is_empty() {
                println!("{}", reply.text);
            }
            ExitCode::SUCCESS
        }
        Ok(reply) => {
            eprintln!("ift: {}", reply.text);
            ExitCode::from(2)
        }
        Err(e) => {
            eprintln!("ift: {e}");
            ExitCode::from(1)
        }
    }
}

/// `ift workspace ...` (#790). `saved` and `delete` (#796) work on the folder
/// here, so they answer with the app closed; `save` and `open` change the
/// canvas, so the app runs them (`ift_in.rs`).
fn workspace_cmd(args: &[String]) -> ExitCode {
    match args.first().map(String::as_str) {
        Some("saved") => match args.get(1).map(String::as_str) {
            None | Some("--nul") if args.len() <= 2 => {
                let names = infiniterm_core::saved_workspace::list(
                    &infiniterm_core::paths::saved_workspaces_dir(),
                );
                print!("{}", saved_names(&names, args.len() == 2));
                ExitCode::SUCCESS
            }
            _ => {
                eprintln!("ift: workspace saved takes only --nul");
                ExitCode::from(2)
            }
        },
        Some("save" | "open") => send("workspace", args.to_vec()),
        // A file in the folder and nothing on the canvas, so like `saved` it
        // needs no app; an open picker re-reads the folder when it opens.
        Some("delete") => match args {
            [_, name] => match infiniterm_core::saved_workspace::remove(
                &infiniterm_core::paths::saved_workspaces_dir(),
                name,
            ) {
                Ok(stem) => {
                    println!("{stem}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("ift: {e}");
                    ExitCode::from(2)
                }
            },
            _ => {
                eprintln!("ift: workspace delete takes a name");
                ExitCode::from(2)
            }
        },
        _ => {
            eprintln!(
                "ift: workspace takes: saved [--nul], save <workspace> <name> [--replace], open <name>, delete <name>"
            );
            ExitCode::from(2)
        }
    }
}

/// Each name ended by a newline, or by a NUL byte for a reader that splits
/// on it (the phone, as with `snippets --nul`).
fn saved_names(names: &[String], nul: bool) -> String {
    let end = if nul { '\0' } else { '\n' };
    names.iter().map(|n| format!("{n}{end}")).collect()
}

/// `ift -t <path> [card]`: the path right after `-t` and the card after it.
fn tab_args(args: &[String]) -> Option<(&str, Option<&str>)> {
    let path = args.get(1).map(String::as_str).filter(|p| !p.is_empty())?;
    Some((path, args.get(2).map(String::as_str).filter(|c| !c.is_empty())))
}

/// `ift -t`: the file is resolved here, where the working directory is, and
/// the app puts it in a tab (#265). A directory is not a tab.
fn open_tab(arg: &str, card: Option<&str>) -> ExitCode {
    let (path, _line) = split_line(arg);
    let full = match resolve(path) {
        Ok(full) => full,
        Err(e) => {
            eprintln!("ift: {e}");
            return ExitCode::from(2);
        }
    };
    if full.is_dir() {
        eprintln!("ift: -t takes a file, not a directory: {}", full.display());
        return ExitCode::from(2);
    }
    let mut args = vec![full.to_string_lossy().into_owned()];
    if let Some(card) = card {
        args.push(card.to_string());
    }
    send("tab", args)
}

/// The path after `-n`. `args` already left the program name out, so it
/// is the second argument; it read the third, and `ift -n <file>` said
/// "-n takes a path" (#48).
fn new_card_path(args: &[String]) -> Option<&str> {
    args.get(1).map(String::as_str).filter(|p| !p.is_empty())
}

fn home() -> PathBuf {
    // core's answer, which knows about %USERPROFILE%; `ift` had its own copy
    // that only read $HOME and so put ~/.claude at the filesystem root on
    // Windows.
    infiniterm_core::paths::home_dir()
}

/// What every installer says when `hook_binary` finds nothing: the bundle
/// ships it beside `ift`, and a checkout builds it into the workspace's
/// `target/` beside `ift` too (the old `crates/infiniterm-hook` path was
/// the Tauri app's, #31).
fn hook_missing() -> ExitCode {
    eprintln!("ift: cannot find the infiniterm-hook binary");
    eprintln!("ift: in a checkout, build it beside ift:");
    eprintln!("  cargo build --release -p infiniterm-hook");
    eprintln!("ift: or put it on $PATH next to ift");
    ExitCode::from(2)
}

/// Where `infiniterm-hook` is, given where `ift` is.
///
/// `None` when it cannot be found, which the caller treats very differently from
/// a guess — see `install_hooks`.
///
/// Two places, in order: next to `ift`, which is where an install puts them, and
/// the sibling crate's release output, which is where they are in a checkout.
/// Without the second, running this from the repo finds nothing and the wiring is
/// written by bare name.
fn hook_binary() -> Option<String> {
    // Canonical, so a symlinked ift (`ift install`) looks beside the real
    // binary in the bundle, not beside the link in ~/.local/bin.
    let exe = std::env::current_exe()
        .ok()
        .and_then(|e| infiniterm_core::paths::canonical(e).ok())?;
    let dir = exe.parent()?;
    let name = claude_hooks::HOOK_BINARY;
    let candidates = [
        dir.join(name),
        // crates/infiniterm-cli/target/release/ift -> crates/infiniterm-hook/...
        dir.join("../../../infiniterm-hook/target/release").join(name),
    ];
    candidates
        .iter()
        .find(|p| p.exists())
        .and_then(|p| infiniterm_core::paths::canonical(p).ok())
        // The hook command lives in an agent's settings long after this
        // binary is replaced: name it through a link that survives updates.
        .map(stable_or)
        .map(|p| p.to_string_lossy().into_owned())
        .or_else(|| which_on_path(name))
}

/// `path` through a link that survives the next update, when one exists
/// there (`paths::stable_install_path`); else `path` itself.
fn stable_or(path: std::path::PathBuf) -> std::path::PathBuf {
    let stable = infiniterm_core::paths::stable_install_path(&path);
    if stable != path && stable.exists() {
        stable
    } else {
        path
    }
}

/// The first `infiniterm-hook` on `$PATH`, if there is one.
fn which_on_path(name: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

fn install_hooks(dry_run: bool) -> ExitCode {
    let path = home().join(".claude").join("settings.json");
    wire_hook_file(&path, &claude_hooks::EVENTS, None, dry_run)
}

const CURSOR_ADAPTER: &str = include_str!("../adapters/cursor-hook.sh");

fn cursor_adapter_source(hook: &str) -> String {
    CURSOR_ADAPTER.replace("__INFINITERM_HOOK__", hook)
}

fn cursor_hooks_dir() -> std::path::PathBuf {
    home().join(".cursor")
}

fn install_cursor(dry_run: bool) -> ExitCode {
    let Some(binary) = hook_binary() else {
        return hook_missing();
    };
    let dir = cursor_hooks_dir();
    let script = dir.join("hooks").join("infiniterm-cursor-hook.sh");
    let hooks_json = dir.join("hooks.json");
    let body = cursor_adapter_source(&binary);

    if std::fs::read_to_string(&script).ok().as_deref() != Some(body.as_str()) {
        if dry_run {
            println!("would write {}", script.display());
        } else if let Err(code) = write_cursor_script(&script, &body) {
            return code;
        }
    } else {
        println!("already installed: {}", script.display());
    }

    wire_cursor_hooks_file(&hooks_json, dry_run)
}

fn write_cursor_script(path: &std::path::Path, body: &str) -> Result<(), ExitCode> {
    if let Some(parent) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            eprintln!("ift: could not create {}: {e}", parent.display());
            return Err(ExitCode::from(2));
        }
    }
    if let Err(e) = infiniterm_core::files::write_atomically(path, body) {
        eprintln!("ift: could not write {}: {e}", path.display());
        return Err(ExitCode::from(2));
    }
    // Executable on unix; Windows decides by extension, not a mode bit.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = std::fs::set_permissions(path, perms);
        }
    }
    println!("installed {}", path.display());
    Ok(())
}

fn wire_cursor_hooks_file(path: &std::path::Path, dry_run: bool) -> ExitCode {
    wire_json_hooks(
        path,
        dry_run,
        cursor_hooks::install,
        "takes effect in the next cursor agent session",
    )
}

/// Reads a hooks file, lets `install` merge ours in, and writes it back only
/// when something changed; a file that does not parse is never rewritten.
fn wire_json_hooks(
    path: &std::path::Path,
    dry_run: bool,
    install: impl FnOnce(&mut serde_json::Value) -> Vec<String>,
    takes_effect: &str,
) -> ExitCode {
    let existing = std::fs::read_to_string(path).unwrap_or_else(|_| "{}".into());
    let mut settings: serde_json::Value = match serde_json::from_str(&existing) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("ift: {} does not parse as JSON ({e})", path.display());
            eprintln!("ift: refusing to rewrite it; fix the file and run again");
            return ExitCode::from(2);
        }
    };

    let changed = install(&mut settings);
    if changed.is_empty() {
        println!("already wired: {}", path.display());
        return ExitCode::SUCCESS;
    }

    if dry_run {
        println!("would update {} for: {}", path.display(), changed.join(", "));
        return ExitCode::SUCCESS;
    }

    if let Some(dir) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!("ift: could not create {}: {e}", dir.display());
            return ExitCode::from(2);
        }
    }

    let body = serde_json::to_string_pretty(&settings).unwrap_or_default() + "\n";
    if let Err(e) = infiniterm_core::files::write_atomically(path, &body) {
        eprintln!("ift: could not write {}: {e}", path.display());
        return ExitCode::from(2);
    }

    println!("updated {}", path.display());
    println!("  events: {}", changed.join(", "));
    println!("  {takes_effect}");
    ExitCode::SUCCESS
}

const ANTIGRAVITY_ADAPTER: &str = include_str!("../adapters/antigravity-hook.sh");

fn antigravity_adapter_source(hook: &str) -> String {
    ANTIGRAVITY_ADAPTER.replace("__INFINITERM_HOOK__", hook)
}

/// Antigravity's CLI reads global hooks from `~/.gemini/config/hooks.json`.
/// The adapter script goes beside the CLI's own hooks, by absolute path:
/// a relative command would run from whatever the workspace is.
fn install_antigravity(dry_run: bool) -> ExitCode {
    let Some(binary) = hook_binary() else {
        return hook_missing();
    };
    let gemini = home().join(".gemini");
    let script = gemini.join("hooks").join("infiniterm-antigravity-hook.sh");
    let hooks_json = gemini.join("config").join("hooks.json");
    let body = antigravity_adapter_source(&binary);

    if std::fs::read_to_string(&script).ok().as_deref() != Some(body.as_str()) {
        if dry_run {
            println!("would write {}", script.display());
        } else if let Err(code) = write_cursor_script(&script, &body) {
            return code;
        }
    } else {
        println!("already installed: {}", script.display());
    }

    let script_path = script.to_string_lossy().into_owned();
    wire_json_hooks(
        &hooks_json,
        dry_run,
        |v| antigravity_hooks::install(v, &script_path),
        "takes effect in the next agy session (hooks load when a session starts)",
    )
}

/// Codex reads hooks from `$CODEX_HOME/hooks.json`, `~/.codex` by default,
/// in Claude's shape. It asks once before running hooks it did not write
/// itself, so the install says where to approve them.
fn install_codex(dry_run: bool) -> ExitCode {
    let dir = std::env::var_os("CODEX_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home().join(".codex"));
    let code = wire_hook_file(
        &dir.join("hooks.json"),
        &claude_hooks::CODEX_EVENTS,
        Some("codex"),
        dry_run,
    );
    if code == ExitCode::SUCCESS && !dry_run {
        println!("  Codex runs them once you approve them: type /hooks in codex");
    }
    code
}

/// Merges infiniterm's hooks into a JSON hook file of Claude's shape
/// (`claude_hooks::install_events`) and writes it back, refusing a file
/// that does not parse.
fn wire_hook_file(
    path: &std::path::Path,
    events: &[&str],
    agent: Option<&str>,
    dry_run: bool,
) -> ExitCode {
    let existing = std::fs::read_to_string(path).unwrap_or_else(|_| "{}".into());

    let mut settings: serde_json::Value = match serde_json::from_str(&existing) {
        Ok(v) => v,
        Err(e) => {
            // Refused rather than replaced. A file that does not parse is one
            // somebody is mid-edit on, or has a typo in they need to see — and it
            // is the wrong moment to overwrite their permissions and env.
            eprintln!("ift: {} does not parse as JSON ({e})", path.display());
            eprintln!("ift: refusing to rewrite it; fix the file and run again");
            return ExitCode::from(2);
        }
    };

    let Some(binary) = hook_binary() else {
        // Refusing rather than guessing. An earlier version fell back to the bare
        // name here, which REWROTE working absolute paths into `infiniterm-hook`
        // and silently broke a setup that was already correct — the one outcome
        // this command exists to prevent.
        return hook_missing();
    };
    let changed = claude_hooks::install_events(&mut settings, &binary, events, agent);

    if changed.is_empty() {
        println!("already wired: {}", path.display());
        return ExitCode::SUCCESS;
    }

    if dry_run {
        println!("would update {} for: {}", path.display(), changed.join(", "));
        return ExitCode::SUCCESS;
    }

    if let Some(dir) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!("ift: could not create {}: {e}", dir.display());
            return ExitCode::from(2);
        }
    }

    // Write-then-rename, so an interrupted write cannot leave a truncated
    // settings.json — which would take the user's permissions and env with it.
    // Through a symlink, not over it: ~/.claude/settings.json is often a link
    // into a dotfiles repo (#219).
    let body = serde_json::to_string_pretty(&settings).unwrap_or_default() + "\n";
    if let Err(e) = infiniterm_core::files::write_atomically(path, &body) {
        eprintln!("ift: could not write {}: {e}", path.display());
        return ExitCode::from(2);
    }

    println!("updated {}", path.display());
    println!("  hook: {binary}");
    println!("  events: {}", changed.join(", "));
    ExitCode::SUCCESS
}

/// The OpenCode plugin, with the hook path filled in; see
/// adapters/opencode.js for what it does.
const OPENCODE_ADAPTER: &str = include_str!("../adapters/opencode.js");

fn opencode_adapter_source(hook: &str) -> String {
    OPENCODE_ADAPTER.replace("__INFINITERM_HOOK__", hook)
}

/// OpenCode loads plugins from `$XDG_CONFIG_HOME/opencode/plugins`, else
/// `~/.config/opencode/plugins` (it globs `plugin` and `plugins` alike).
fn opencode_plugin_path() -> std::path::PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
        .join("opencode")
        .join("plugins")
        .join("infiniterm.js")
}

fn install_opencode(dry_run: bool) -> ExitCode {
    let Some(binary) = hook_binary() else {
        return hook_missing();
    };
    let path = opencode_plugin_path();
    write_adapter(&path, &opencode_adapter_source(&binary), &binary, "opencode", dry_run)
}

/// Writes an adapter file (write-then-rename), saying so; unchanged files
/// are left alone.
fn write_adapter(
    path: &std::path::Path,
    body: &str,
    binary: &str,
    agent: &str,
    dry_run: bool,
) -> ExitCode {
    if std::fs::read_to_string(path).ok().as_deref() == Some(body) {
        println!("already installed: {}", path.display());
        return ExitCode::SUCCESS;
    }
    if dry_run {
        println!("would write {}", path.display());
        return ExitCode::SUCCESS;
    }
    if let Some(parent) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            eprintln!("ift: could not create {}: {e}", parent.display());
            return ExitCode::from(2);
        }
    }
    // Through a symlink, not over it (#219).
    if let Err(e) = infiniterm_core::files::write_atomically(path, body) {
        eprintln!("ift: could not write {}: {e}", path.display());
        return ExitCode::from(2);
    }
    println!("installed {}", path.display());
    println!("  hook: {binary}");
    println!("  takes effect in the next {agent} session");
    ExitCode::SUCCESS
}

/// The Pi adapter, with the hook path filled in. Baked into the binary so
/// `ift` is the one thing to install; see adapters/pi.ts for what it does.
const PI_ADAPTER: &str = include_str!("../adapters/pi.ts");

fn pi_adapter_source(hook: &str) -> String {
    PI_ADAPTER.replace("__INFINITERM_HOOK__", hook)
}

/// Where Pi loads extensions from: `$PI_CODING_AGENT_DIR`, else ~/.pi/agent.
fn pi_agent_dir(explicit: Option<&str>) -> std::path::PathBuf {
    if let Some(dir) = explicit {
        return expand_home(dir);
    }
    if let Some(dir) = std::env::var_os("PI_CODING_AGENT_DIR") {
        return std::path::PathBuf::from(dir);
    }
    home().join(".pi").join("agent")
}

fn expand_home(path: &str) -> std::path::PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None if path == "~" => home(),
        None => std::path::PathBuf::from(path),
    }
}

fn install_pi(dir: Option<&str>, dry_run: bool) -> ExitCode {
    let Some(binary) = hook_binary() else {
        return hook_missing();
    };
    let agent_dir = pi_agent_dir(dir);
    let path = agent_dir.join("extensions").join("infiniterm.ts");
    let body = pi_adapter_source(&binary);
    if std::fs::read_to_string(&path).ok().as_deref() == Some(body.as_str()) {
        println!("already installed: {}", path.display());
        return ExitCode::SUCCESS;
    }
    if dry_run {
        println!("would write {}", path.display());
        return ExitCode::SUCCESS;
    }
    if let Some(parent) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            eprintln!("ift: could not create {}: {e}", parent.display());
            return ExitCode::from(2);
        }
    }
    // Through a symlink, not over it (#219).
    if let Err(e) = infiniterm_core::files::write_atomically(&path, &body) {
        eprintln!("ift: could not write {}: {e}", path.display());
        return ExitCode::from(2);
    }
    println!("installed {}", path.display());
    println!("  hook: {binary}");
    println!("  takes effect in the next pi session");
    ExitCode::SUCCESS
}

/// `ift install-extension`: the name stays so a script that calls it gets a
/// plain answer instead of "unknown command". Browser cards use the system's
/// web view since #826 and load no extensions, so there is nothing to install.
fn install_extension() -> ExitCode {
    eprintln!("ift: browser cards no longer load extensions (they use the system web view)");
    ExitCode::from(2)
}

/// `ift install-skill`: the stub into every agent's skills folder that is
/// set up here (skill.rs). One failure does not stop the others; it makes
/// the exit code 2.
fn install_skill(dry_run: bool) -> ExitCode {
    let codex_home = std::env::var_os("CODEX_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home().join(".codex"));
    let mut code = ExitCode::SUCCESS;
    for target in skill::targets(&home(), &codex_home, &pi_agent_dir(None)) {
        let file = skill::skill_file(&target);
        match skill::install_one(&target, dry_run) {
            Ok(skill::Outcome::Installed) => {
                println!("installed {} ({})", file.display(), target.agent)
            }
            Ok(skill::Outcome::WouldInstall) => {
                println!("would write {} ({})", file.display(), target.agent)
            }
            Ok(skill::Outcome::Unchanged) => println!("already installed: {}", file.display()),
            Ok(skill::Outcome::NotOurs) => println!(
                "left alone: {} was not written by ift; move it away to install",
                file.display()
            ),
            Err(e) => {
                eprintln!("ift: {e}");
                code = ExitCode::from(2);
            }
        }
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    // #914: help after an install verb is asked for; after other verbs the
    // words are the verb's own (text to send, a path to open).
    #[test]
    fn only_an_install_verb_takes_help() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(wants_install_help(&a(&["install-skill", "--help"])));
        assert!(wants_install_help(&a(&["install-claude-hooks", "--dry-run", "-h"])));
        assert!(wants_install_help(&a(&["install", "--help"])));
        assert!(!wants_install_help(&a(&["install-skill"])));
        assert!(!wants_install_help(&a(&["install-skill", "--dry-run"])));
        assert!(!wants_install_help(&a(&["send", "3", "--help"])));
        assert!(!wants_install_help(&a(&["--help"])));
        assert!(!wants_install_help(&[]));
    }

    // Every install verb has its own lines in the usage, continuation lines
    // included, and `install` does not pick up `install-skill`'s.
    #[test]
    fn each_install_verb_has_its_usage_lines() {
        for verb in SUBCOMMANDS
            .iter()
            .filter(|v| **v == "install" || v.starts_with("install-"))
        {
            let lines = verb_usage(USAGE, verb).unwrap_or_else(|| panic!("{verb} not in USAGE"));
            assert!(lines.starts_with(&format!("  ift {verb}")), "{verb}: {lines}");
        }
        let skill = verb_usage(USAGE, "install-skill").unwrap();
        assert!(skill.contains("[--dry-run]"));
        assert!(skill.contains("tells the agent to run `ift skill`"));
        let install = verb_usage(USAGE, "install").unwrap();
        assert!(install.contains("put ift on $PATH"));
        assert!(!install.contains("install-"));
        assert_eq!(verb_usage(USAGE, "no-such-verb"), None);
    }

    // #790: every name is ended, so an empty list prints nothing and the
    // last name is split like the rest.
    #[test]
    fn saved_names_are_ended_by_a_newline_or_a_nul() {
        let names = ["api".to_string(), "my site".to_string()];
        assert_eq!(saved_names(&names, false), "api\nmy site\n");
        assert_eq!(saved_names(&names, true), "api\0my site\0");
        assert_eq!(saved_names(&[], true), "");
    }

    // `ift -t <file> [card]`: the file right after `-t`, then the card.
    #[test]
    fn tab_takes_a_path_and_an_optional_card() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            tab_args(&a(&["-t", "src/main.rs", "#2"])),
            Some(("src/main.rs", Some("#2")))
        );
        assert_eq!(tab_args(&a(&["-t", "a.rs"])), Some(("a.rs", None)));
        assert_eq!(tab_args(&a(&["-t"])), None);
        assert_eq!(tab_args(&a(&["-t", ""])), None);
    }

    // `ift -n <file>`: the path is the argument right after `-n`.
    #[test]
    fn dash_n_takes_the_next_argument_as_its_path() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(new_card_path(&a(&["-n", "CLAUDE.md"])), Some("CLAUDE.md"));
        assert_eq!(new_card_path(&a(&["-n"])), None);
    }

    // The OpenCode plugin is the template with the hook path in it, one
    // plugin export (OpenCode calls every export as a plugin), and it names
    // itself to the hook so the card knows whose session it is.
    #[test]
    fn the_opencode_adapter_gets_the_hook_path_and_names_its_agent() {
        let src = opencode_adapter_source("/Applications/x.app/Contents/MacOS/infiniterm-hook");
        assert!(src.contains("const HOOK = \"/Applications/x.app/Contents/MacOS/infiniterm-hook\";"));
        assert!(!src.contains("__INFINITERM_HOOK__"));
        assert!(src.contains("[event, \"opencode\"]"));
        assert_eq!(src.matches("export ").count(), 1);
    }

    #[test]
    fn the_pi_adapter_gets_the_hook_path_and_nothing_else_changes() {
        let src = pi_adapter_source("/Applications/x.app/Contents/MacOS/infiniterm-hook");
        assert!(src.contains("const HOOK = \"/Applications/x.app/Contents/MacOS/infiniterm-hook\";"));
        assert!(!src.contains("__INFINITERM_HOOK__"));
        assert!(src.contains("pi.on(\"agent_settled\""));
    }

    /// The stand-in for `infiniterm-hook`: one script for the whole test run,
    /// written and made executable ONCE before any adapter runs, and never
    /// written again. It records its arguments and stdin in the file
    /// `$IFT_FAKE_LOG` names, so each call has its own log.
    ///
    /// Why not one per call (#563): a file that is open for writing cannot be
    /// executed (ETXTBSY), and another test thread that forks while this one
    /// has it open holds a copy of the descriptor until its own exec. The
    /// adapter's exec of a hook written moments earlier then failed, the log
    /// stayed empty, and `make check` failed one run in a few. The wait below
    /// executes it until it runs: once it has, no process holds it open for
    /// writing, and none can again.
    fn fake_hook() -> &'static std::path::Path {
        static HOOK: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
        HOOK.get_or_init(|| {
            let dir = std::env::temp_dir().join(format!("ift-fake-hook-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let hook = dir.join("hook.sh");
            std::fs::write(
                &hook,
                "#!/bin/sh\necho \"$@\" > \"$IFT_FAKE_LOG\"\ncat >> \"$IFT_FAKE_LOG\"\n",
            )
            .unwrap();
            // Windows has no execute bit; `sh` runs the script by path anyway.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
                for _ in 0..500 {
                    let tried = std::process::Command::new(&hook)
                        .env("IFT_FAKE_LOG", "/dev/null")
                        .stdin(std::process::Stdio::null())
                        .output();
                    match tried {
                        // ETXTBSY: a forked child still holds the write end.
                        Err(e) if e.raw_os_error() == Some(26) => {
                            std::thread::sleep(std::time::Duration::from_millis(10))
                        }
                        _ => break,
                    }
                }
            }
            hook
        })
    }

    /// Runs an adapter script the way an agent does: JSON piped in, a card id
    /// in the environment, a stand-in for `infiniterm-hook` that records what
    /// it was called with. Two bugs hid here until a real run: python's stdin
    /// is the script itself (the piped JSON was never read), and
    /// `subprocess.run(input=str)` needs `text=True` (the error was swallowed).
    /// None when python3 is missing, as the adapters themselves do nothing then.
    fn run_adapter(adapter: &str, event_arg: &str, stdin: &str) -> Option<String> {
        use std::io::Write;
        use std::process::{Command, Stdio};
        if Command::new("python3").arg("--version").output().is_err() {
            return None;
        }
        // One folder per call. It was named from the lengths of the arguments,
        // so two tests running in parallel whose inputs happened to be as long
        // shared a folder, and one's cleanup or log overwrote the other's: the
        // flaky failure of #452.
        static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ift-adapter-{}-{}",
            std::process::id(),
            CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("call.txt");
        let fake = fake_hook();
        // Only read by `sh`, never executed, so writing it per call is safe.
        let script = dir.join("adapter.sh");
        // The adapters give the hook half a second, so a slow agent is never
        // held up by it. A loaded test machine (a build, other sessions,
        // hundreds of python starts) can take longer than that to start the
        // stand-in, and the adapter then kills it before it writes anything:
        // the second cause of #563. The wait is the only thing changed.
        let source = adapter
            .replace("__INFINITERM_HOOK__", &fake.to_string_lossy())
            .replace("timeout=0.5,", "timeout=60,");
        std::fs::write(&script, source).unwrap();
        let mut child = Command::new("sh")
            .arg(&script)
            .arg(event_arg)
            .env("INFINITERM_CARD_ID", "card-1")
            .env("IFT_FAKE_LOG", &log)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        child.wait().unwrap();
        let out = std::fs::read_to_string(&log).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        Some(out)
    }

    #[test]
    fn the_antigravity_adapter_reports_a_turn_and_its_end() {
        let started = r#"{"conversationId":"c1","workspacePaths":["/work"],"invocationNum":0}"#;
        let Some(out) = run_adapter(ANTIGRAVITY_ADAPTER, "PreInvocation", started) else {
            return;
        };
        assert!(out.starts_with("UserPromptSubmit antigravity"), "{out}");
        assert!(out.contains(r#""session_id": "c1""#) && out.contains(r#""cwd": "/work""#));
        let idle = r#"{"conversationId":"c1","fullyIdle":true,"terminationReason":"NO_TOOL_CALL","error":""}"#;
        let out = run_adapter(ANTIGRAVITY_ADAPTER, "Stop", idle).unwrap();
        assert!(out.starts_with("Stop antigravity"), "{out}");
        let failed = r#"{"conversationId":"c1","fullyIdle":true,"terminationReason":"ERROR","error":"quota"}"#;
        let out = run_adapter(ANTIGRAVITY_ADAPTER, "Stop", failed).unwrap();
        assert!(out.starts_with("StopFailure antigravity"), "{out}");
        // A Stop between steps is not the end of the turn.
        let busy = r#"{"conversationId":"c1","fullyIdle":false,"terminationReason":"NO_TOOL_CALL"}"#;
        assert_eq!(run_adapter(ANTIGRAVITY_ADAPTER, "Stop", busy).unwrap(), "");
        let tool = r#"{"conversationId":"c1","toolCall":{"name":"run_command"}}"#;
        let out = run_adapter(ANTIGRAVITY_ADAPTER, "PreToolUse", tool).unwrap();
        assert!(out.contains(r#""tool_name": "run_command""#), "{out}");
    }

    // #563: 200 adapter runs at once, as a busy full test run has other
    // threads forking beside each. Every one must reach the stand-in hook.
    #[test]
    fn two_hundred_adapter_runs_in_parallel_all_reach_the_hook() {
        let prompt = r#"{"hook_event_name":"beforeSubmitPrompt","conversation_id":"k1","cwd":"/work"}"#;
        if run_adapter(CURSOR_ADAPTER, "", prompt).is_none() {
            return;
        }
        let failures: usize = (0..200)
            .map(|_| std::thread::spawn(move || run_adapter(CURSOR_ADAPTER, "", prompt)))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(|out| {
                !out.as_deref()
                    .is_some_and(|o| o.starts_with("UserPromptSubmit cursor"))
            })
            .count();
        assert_eq!(failures, 0, "runs that never reached the hook");
    }

    #[test]
    fn the_cursor_adapter_reports_a_prompt() {
        let prompt = r#"{"hook_event_name":"beforeSubmitPrompt","conversation_id":"k1","cwd":"/work"}"#;
        let Some(out) = run_adapter(CURSOR_ADAPTER, "", prompt) else {
            return;
        };
        assert!(out.starts_with("UserPromptSubmit cursor"), "{out}");
        assert!(out.contains(r#""session_id": "k1""#), "{out}");
    }

    #[test]
    fn the_antigravity_adapter_gets_the_hook_path_and_documents_the_events() {
        let src = antigravity_adapter_source("/Applications/x.app/Contents/MacOS/infiniterm-hook");
        assert!(src.contains("HOOK=\"/Applications/x.app/Contents/MacOS/infiniterm-hook\""));
        assert!(!src.contains("__INFINITERM_HOOK__"));
        assert!(src.contains("fullyIdle"));
        assert!(src.contains("agy --conversation"));
    }

    #[test]
    fn the_cursor_adapter_gets_the_hook_path_and_documents_cursor_events() {
        let src = cursor_adapter_source("/Applications/x.app/Contents/MacOS/infiniterm-hook");
        assert!(src.contains("HOOK=\"/Applications/x.app/Contents/MacOS/infiniterm-hook\""));
        assert!(!src.contains("__INFINITERM_HOOK__"));
        assert!(src.contains("beforeSubmitPrompt"));
        assert!(src.contains("postToolUseFailure"));
    }

    #[test]
    fn the_pi_agent_dir_prefers_an_explicit_one_then_the_env_then_the_default() {
        assert_eq!(pi_agent_dir(Some("/tmp/x")), std::path::PathBuf::from("/tmp/x"));
        assert_eq!(pi_agent_dir(Some("~/.agents-pig")), home().join(".agents-pig"));
        // The env var and default depend on the machine; only their shape is checked.
        let d = pi_agent_dir(None);
        assert!(d.is_absolute());
    }

    #[test]
    fn a_line_suffix_is_split_off() {
        assert_eq!(split_line("/tmp/nope.rs:42"), ("/tmp/nope.rs", Some(42)));
        assert_eq!(split_line("/tmp/nope.rs:42:7"), ("/tmp/nope.rs", Some(42)));
        assert_eq!(split_line("/tmp/nope.rs"), ("/tmp/nope.rs", None));
        assert_eq!(split_line("/tmp/nope:x"), ("/tmp/nope:x", None));
    }

    // A new file resolves where its directory exists and is refused where
    // it does not, before anything opens.
    #[test]
    fn a_new_file_needs_its_directory() {
        let dir = std::env::temp_dir().join(format!("ift-resolve-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // The same canonicalisation `resolve` uses: on Windows the std one
        // adds a `\\?\` prefix that `resolve` takes off.
        let dir = infiniterm_core::paths::canonical(&dir).unwrap();
        let new = dir.join("notes.txt");
        assert_eq!(resolve(new.to_str().unwrap()).unwrap(), new);
        let missing = dir.join("nope/notes.txt");
        let err = resolve(missing.to_str().unwrap()).unwrap_err();
        assert!(err.starts_with("no such directory"), "{err}");
        std::fs::write(&new, "x").unwrap();
        assert_eq!(resolve(new.to_str().unwrap()).unwrap(), new, "existing");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
