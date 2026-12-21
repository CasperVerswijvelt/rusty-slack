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

type OpenFn = dyn Fn(OpenAction, &Path) + Send + Sync;

/// What runs an [`OpenAction`]; tests swap it so nothing launches.
#[derive(Clone)]
pub struct Opener(Arc<OpenFn>);

impl Opener {
    pub fn new(f: impl Fn(OpenAction, &Path) + Send + Sync + 'static) -> Self {
        Opener(Arc::new(f))
    }

    pub(crate) fn run(&self, action: OpenAction, path: &Path) {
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
fn system(action: OpenAction, path: &Path) {
    let mut cmd = command(action, path);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Ok(mut child) = cmd.spawn() {
        // Reap it off the core thread.
        std::thread::spawn(move || _ = child.wait());
    }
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
        OpenAction::Reveal => {
            let mut arg = std::ffi::OsString::from("/select,");
            arg.push(path);
            c.arg(arg)
        }
    };
    c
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
