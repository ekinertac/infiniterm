//! `ift skill` and `ift install-skill` (#910): an agent skill, so a coding
//! agent running in a card knows `ift` exists and how to drive the canvas
//! without hitting the traps the help text does not mention.
//!
//! Two pieces, both baked into the binary like the hook adapters:
//! - `GUIDE` (skill/guide.md), printed by `ift skill`. Only what `ift --help`
//!   cannot say: the agent's own card, Enter as a separate send to an agent,
//!   no Ctrl-D, `-n` instead of a blocking `ift <file>`, waiting on states,
//!   and the verbs to ask the user about. Verbs and flags stay in the help,
//!   so the two cannot disagree; a test holds every verb the guide names to
//!   `SUBCOMMANDS`.
//! - `STUB` (skill/SKILL.md), which `ift install-skill` writes into each
//!   agent's skills folder. It only says to run `ift skill`, so the guide an
//!   agent reads is always the installed version's, not the one current when
//!   the stub was written.
//!
//! Where it goes: `~/.claude/skills/infiniterm/` always (Claude Code, and
//! the agents that read Claude's skills), plus `$CODEX_HOME/skills/` and
//! Pi's `<agent dir>/skills/` when those agents are set up on this machine.
//! A SKILL.md there that `ift` did not write is left alone.
//!
//! Related: main.rs (USAGE, the dispatch, `pi_agent_dir`), completion.rs.

use std::path::{Path, PathBuf};

pub const GUIDE: &str = include_str!("../skill/guide.md");
pub const STUB: &str = include_str!("../skill/SKILL.md");

/// The skill's folder name, and the `name:` in its frontmatter.
const SKILL_NAME: &str = "infiniterm";

/// The line that marks a SKILL.md as ours, so a rewrite never replaces a
/// file the user wrote under the same name.
const MARKER: &str = "Installed by \"ift install-skill\"";

/// One agent's skills folder: the agent's name for the message, and the
/// folder the skill's own folder goes into.
pub struct Target {
    pub agent: &'static str,
    pub skills_dir: PathBuf,
}

/// The folders to write into. Claude's always; Codex's and Pi's only when
/// that agent's own folder exists, so the install makes no `~/.codex` on a
/// machine without Codex.
pub fn targets(home: &Path, codex_home: &Path, pi_agent_dir: &Path) -> Vec<Target> {
    let mut out = vec![Target {
        agent: "Claude Code",
        skills_dir: home.join(".claude").join("skills"),
    }];
    if codex_home.is_dir() {
        out.push(Target {
            agent: "Codex",
            skills_dir: codex_home.join("skills"),
        });
    }
    if pi_agent_dir.is_dir() {
        out.push(Target {
            agent: "Pi",
            skills_dir: pi_agent_dir.join("skills"),
        });
    }
    out
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Installed,
    WouldInstall,
    Unchanged,
    /// A SKILL.md is there that `ift` did not write.
    NotOurs,
}

/// The SKILL.md path for one target.
pub fn skill_file(target: &Target) -> PathBuf {
    target.skills_dir.join(SKILL_NAME).join("SKILL.md")
}

/// Writes the stub for one target (write-then-rename, through a symlink).
pub fn install_one(target: &Target, dry_run: bool) -> Result<Outcome, String> {
    let file = skill_file(target);
    match std::fs::read_to_string(&file) {
        Ok(text) if text == STUB => return Ok(Outcome::Unchanged),
        Ok(text) if !text.contains(MARKER) => return Ok(Outcome::NotOurs),
        _ => {}
    }
    if dry_run {
        return Ok(Outcome::WouldInstall);
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    }
    infiniterm_core::files::write_atomically(&file, STUB)
        .map_err(|e| format!("could not write {}: {e}", file.display()))?;
    Ok(Outcome::Installed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ift-skill-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Every `ift <verb>` the guide names is a verb `main` dispatches, so a
    /// renamed or removed verb fails here instead of in an agent's shell.
    #[test]
    fn every_verb_the_guide_names_exists() {
        let mut named = Vec::new();
        for piece in GUIDE.split("`ift ").skip(1) {
            let word: String = piece
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '`')
                .collect();
            // Flags (-n, --help), placeholders and the install-*-hooks family.
            if word.is_empty() || word.starts_with('-') || word.starts_with('<') || word.contains('*') {
                continue;
            }
            named.push(word);
        }
        assert!(named.len() > 10, "the guide names verbs: {named:?}");
        for verb in &named {
            assert!(
                crate::SUBCOMMANDS.contains(&verb.as_str()),
                "the guide names `ift {verb}`, which main does not dispatch"
            );
        }
    }

    #[test]
    fn the_stub_names_the_skill_carries_the_marker_and_points_at_ift_skill() {
        assert!(STUB.starts_with("---\nname: infiniterm\n"));
        assert!(STUB.contains("\ndescription: "));
        assert!(STUB.contains(MARKER));
        assert!(STUB.contains("`ift skill`"));
    }

    #[test]
    fn codex_and_pi_only_when_they_are_set_up() {
        let d = scratch("targets");
        let (codex, pi) = (d.join(".codex"), d.join(".pi").join("agent"));
        let agents = |t: Vec<Target>| t.iter().map(|t| t.agent).collect::<Vec<_>>();
        assert_eq!(agents(targets(&d, &codex, &pi)), ["Claude Code"]);
        std::fs::create_dir_all(&codex).unwrap();
        std::fs::create_dir_all(&pi).unwrap();
        let t = targets(&d, &codex, &pi);
        assert_eq!(agents(targets(&d, &codex, &pi)), ["Claude Code", "Codex", "Pi"]);
        assert_eq!(skill_file(&t[1]), codex.join("skills").join("infiniterm").join("SKILL.md"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn installs_once_rewrites_its_own_and_leaves_a_foreign_file_alone() {
        let d = scratch("install");
        let target = Target { agent: "Claude Code", skills_dir: d.join("skills") };
        let file = skill_file(&target);

        assert_eq!(install_one(&target, true), Ok(Outcome::WouldInstall));
        assert!(!file.exists(), "a dry run writes nothing");
        assert_eq!(install_one(&target, false), Ok(Outcome::Installed));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), STUB);
        assert_eq!(install_one(&target, false), Ok(Outcome::Unchanged));

        // An older stub of ours is replaced.
        std::fs::write(&file, format!("old\n<!-- {MARKER} -->\n")).unwrap();
        assert_eq!(install_one(&target, false), Ok(Outcome::Installed));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), STUB);

        // The user's own skill of the same name is not.
        std::fs::write(&file, "---\nname: infiniterm\n---\nmine\n").unwrap();
        assert_eq!(install_one(&target, false), Ok(Outcome::NotOurs));
        assert!(std::fs::read_to_string(&file).unwrap().ends_with("mine\n"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
