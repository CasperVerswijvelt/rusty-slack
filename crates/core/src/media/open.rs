//! Opening a downloaded file with the system, or showing it in the file manager. The path is
//! passed as one argument, never through a shell.

use std::fmt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenAction {
    /// With the default app.
    Open,
    /// Selected in Finder, Explorer or the file manager.
    Reveal,
}

/// False when the system's tool did not start.
type OpenFn = dyn Fn(OpenAction, &Path) -> bool + Send + Sync;

/// What runs an [`OpenAction`]; tests swap it so nothing launches.
#[derive(Clone)]
pub struct Opener(Arc<OpenFn>);

impl Opener {
    pub fn new(f: impl Fn(OpenAction, &Path) -> bool + Send + Sync + 'static) -> Self {
        Opener(Arc::new(f))
    }

    pub(crate) fn run(&self, action: OpenAction, path: &Path) -> bool {
        (self.0)(action, path)
    }
}

impl fmt::Debug for Opener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Opener")
    }
}

impl Default for Opener {
    fn default() -> Self {
        Opener::new(system)
    }
}

/// Starts the platform tool and does not wait for it.
fn system(action: OpenAction, path: &Path) -> bool {
    let mut cmd = command(action, path);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    // Reap it off the core thread.
    std::thread::spawn(move || _ = child.wait());
    true
}

#[cfg(target_os = "macos")]
fn command(action: OpenAction, path: &Path) -> Command {
    let mut c = Command::new("/usr/bin/open");
    if action == OpenAction::Reveal {
        c.arg("-R");
    }
    c.arg("--").arg(path);
    c
}

#[cfg(windows)]
fn command(action: OpenAction, path: &Path) -> Command {
    let mut c = Command::new("explorer.exe");
    match action {
        OpenAction::Open => c.arg(path),
        // Raw, so the quotes stay around the path alone: `/select,"C:\a b\c.txt"`.
        OpenAction::Reveal => {
            use std::os::windows::process::CommandExt;
            c.raw_arg(select_arg(path))
        }
    };
    c
}

/// Explorer's reveal argument: `/select,` then the path in quotes (a Windows path holds no `"`).
/// Built on every platform so a test can check it.
#[cfg_attr(not(windows), allow(dead_code))]
fn select_arg(path: &Path) -> String {
    format!("/select,\"{}\"", path.display())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn command(action: OpenAction, path: &Path) -> Command {
    let mut c = Command::new("xdg-open");
    match action {
        OpenAction::Open => c.arg(path),
        // No standard "select": show the folder.
        OpenAction::Reveal => c.arg(path.parent().unwrap_or(path)),
    };
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `scripts/desktop-check` runs this one on Windows and reads what Explorer selected.
    #[test]
    #[ignore = "opens the file manager"]
    fn reveal_for_the_desktop_check() {
        let path = std::env::var_os("RUSTY_SLACK_REVEAL").expect("RUSTY_SLACK_REVEAL");
        assert!(system(OpenAction::Reveal, Path::new(&path)));
    }

    #[test]
    fn select_arg_quotes_only_the_path() {
        let p = Path::new(r"C:\Users\me\My Files\a b.txt");
        assert_eq!(select_arg(p), r#"/select,"C:\Users\me\My Files\a b.txt""#);
    }
}
