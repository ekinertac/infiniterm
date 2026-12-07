//! Opening what a terminal line points at, and saying which candidates
//! exist. From the Tauri app's links.rs; `links.rs` here finds the
//! candidates in a line, this side answers for the filesystem.
//!
//! Existence is decided BEFORE anything is underlined: a token that matches
//! the shape of a path but is a version number or a package name must not
//! look clickable. Paths are resolved against the card's directory (from the
//! process table) and `~` against the home directory, the two ways a shell
//! writes a path that is not absolute.
//!
//! Opening goes through whatever the system uses to open a file by its
//! type: `open` on macOS, `explorer.exe` on Windows. `open_with_system` is
//! the one function that knows which, and the one Linux replaces.
use crate::paths::home_dir;
use std::path::{Path, PathBuf};

/// A path as a terminal's link names it: `~` and `~/x` are this machine's
/// home, anything else is relative to the card's directory (an absolute one
/// stays itself). Public for the join host, which resolves a viewer's click
/// on ITS disk (#555).
pub fn resolve(cwd: &str, path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        return home_dir().join(rest);
    }
    if path == "~" {
        return home_dir();
    }
    Path::new(cwd).join(path)
}

/// Which of `paths` exist, relative to `cwd`. One call per line of output
/// with links in it, so it answers for a batch.
pub fn paths_exist(cwd: &str, paths: &[&str]) -> Vec<bool> {
    paths.iter().map(|p| resolve(cwd, p).exists()).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathKind {
    Dir,
    File,
}

/// What each path is: a directory, a file, or nothing. The caller decides
/// from this whether a click means a terminal card or an editor card.
pub fn path_kinds(cwd: &str, paths: &[&str]) -> Vec<Option<PathKind>> {
    paths
        .iter()
        .map(|p| {
            let full = resolve(cwd, p);
            if full.is_dir() {
                Some(PathKind::Dir)
            } else if full.is_file() {
                Some(PathKind::File)
            } else {
                None
            }
        })
        .collect()
}

/// Hands a path or URL to the system's default handler.
///
/// `explorer.exe` on Windows rather than `cmd /C start`: start is a cmd
/// BUILTIN, so it needs a shell, and its first quoted argument is taken as a
/// window title, which is the trap a path with spaces in it walks straight
/// into. explorer takes the target and nothing else.
pub fn open_with_system(target: &Path) -> Result<(), String> {
    #[cfg(windows)]
    let opener = "explorer.exe";
    #[cfg(unix)]
    let opener = "open";
    std::process::Command::new(opener)
        .arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Shows a file selected in its folder: `open -R` on macOS, Explorer's
/// `/select,` on Windows (one argument, the comma is part of the switch).
/// The editor's tree and tab menus (#281, #908).
pub fn reveal_in_finder(path: &str) -> Result<(), String> {
    #[cfg(windows)]
    let mut cmd = {
        let mut c = std::process::Command::new("explorer.exe");
        c.arg(format!("/select,{path}"));
        c
    };
    #[cfg(unix)]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.args(["-R", path]);
        c
    };
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn open_path(cwd: &str, path: &str) -> Result<(), String> {
    let full = resolve(cwd, path);
    if !full.exists() {
        return Err(format!("{} does not exist", full.display()));
    }
    open_with_system(&full)
}

/// Hands an app link (`slack://...`, `mailto:...`, #668) to macOS, which opens
/// the app registered for its scheme, as `open <url>` does in a shell. Waits
/// for `open` so a scheme no app owns comes back as an error the caller can
/// say, instead of nothing happening. Only what `app_link::is_app_link`
/// accepts: a web address, a file or an option for `open` is refused.
pub fn open_app_link(url: &str) -> Result<(), String> {
    if !crate::app_link::is_app_link(url) {
        return Err("not an app link".into());
    }
    #[cfg(unix)]
    {
        let out = std::process::Command::new("open")
            .arg(url)
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(if said.is_empty() {
                "no app opens it".to_string()
            } else {
                said
            })
        }
    }
    #[cfg(windows)]
    {
        // Explorer opens the registered handler and does not report one that
        // is missing; the best the card can say there is that it was sent.
        open_with_system(Path::new(url))
    }
}

pub fn open_url(url: &str) -> Result<(), String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("not a web URL".into());
    }
    open_with_system(Path::new(url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_to_cwd_and_tilde_to_home() {
        assert_eq!(resolve("/tmp", "a/b"), PathBuf::from("/tmp/a/b"));
        assert_eq!(resolve("/tmp", "/etc/hosts"), PathBuf::from("/etc/hosts"));
        let home = home_dir();
        assert_eq!(resolve("/tmp", "~/x"), home.join("x"));
        assert_eq!(resolve("/tmp", "~"), home);
    }

    /// A directory holding `sub/` and `sub/file.txt`, removed on the way
    /// out. Built rather than borrowed from the OS: `/etc/hosts` answered
    /// this on macOS and has no Windows equivalent worth guessing at.
    struct Tree(PathBuf);

    impl Tree {
        fn new(tag: &str) -> Tree {
            let root =
                std::env::temp_dir().join(format!("infiniterm-links-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("sub")).unwrap();
            std::fs::write(root.join("sub").join("file.txt"), "x").unwrap();
            Tree(root)
        }
        fn cwd(&self) -> String {
            self.0.to_string_lossy().into_owned()
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn existence_is_answered_per_path() {
        let t = Tree::new("exists");
        assert_eq!(
            paths_exist(&t.cwd(), &["sub", "no-such-thing-xyz"]),
            [true, false]
        );
    }

    #[test]
    fn kinds_tell_a_directory_from_a_file() {
        let t = Tree::new("kinds");
        assert_eq!(
            path_kinds(&t.cwd(), &["sub", "sub/file.txt", "nope-xyz"]),
            [Some(PathKind::Dir), Some(PathKind::File), None]
        );
    }

    #[test]
    fn refuses_to_open_what_is_not_there() {
        let t = Tree::new("open");
        assert!(open_path(&t.cwd(), "no-such-thing-xyz").is_err());
        assert!(open_url("ftp://x").is_err());
    }
}
