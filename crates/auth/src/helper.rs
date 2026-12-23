//! The stdout protocol between `rusty-slack-signin` and the app.
//! Wire format: `{"teams":[{id,name,url,token,d_cookie}]}`.

use crate::local_config::is_slack_team_url;
use crate::{Error, Result, StoredSession, parse_local_config};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use url::Url;

pub const HELPER_NAME: &str = "rusty-slack-signin";
/// The helper's exit codes besides 0 (signed in, output on stdout).
/// The user closed the window before signing in.
pub const EXIT_CANCELLED: i32 = 1;
/// The window or web view could not open, or stdout failed.
pub const EXIT_FAILED: i32 = 2;
/// The user closed the window after the helper gave up waiting for a token.
pub const EXIT_GAVE_UP: i32 = 3;
/// The dynamic loader's exit code when a shared library is missing (the helper never ran). Read
/// as that on Linux only.
pub const EXIT_LOADER: i32 = 127;
/// The sentence for any sign-in failure without a more specific one.
pub const SIGNIN_FAILED_TEXT: &str = "Couldn't sign in. Try again.";

#[derive(Clone, Serialize, Deserialize)]
pub struct HelperOutput {
    pub teams: Vec<HelperTeam>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct HelperTeam {
    pub id: String,
    pub name: String,
    pub url: String,
    pub token: String,
    pub d_cookie: String,
}

impl fmt::Debug for HelperOutput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HelperOutput")
            .field("teams", &self.teams)
            .finish()
    }
}

impl fmt::Debug for HelperTeam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HelperTeam")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("url", &self.url)
            .field("token", &"[REDACTED]")
            .field("d_cookie", &"[REDACTED]")
            .finish()
    }
}

impl HelperOutput {
    /// Combines Slack's `localConfig_v2` with the `d` cookie. `None` until
    /// both exist and at least one team has a token.
    pub fn from_capture(local_config: &str, d_cookie: &str) -> Option<Self> {
        if d_cookie.is_empty() {
            return None;
        }
        let teams: Vec<HelperTeam> = parse_local_config(local_config)
            .into_iter()
            .map(|t| HelperTeam {
                id: t.id,
                name: t.name,
                url: t.url,
                token: t.token.expose_secret().to_owned(),
                d_cookie: d_cookie.to_owned(),
            })
            .collect();
        (!teams.is_empty()).then_some(Self { teams })
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("plain strings always serialize")
    }
}

/// Parses the helper's stdout. A team whose url is not https on Slack is
/// skipped; no team left is an error. Errors never contain any of its content.
pub fn parse_helper_output(stdout: &[u8]) -> Result<Vec<StoredSession>> {
    let output: HelperOutput =
        serde_json::from_slice(stdout).map_err(|_| Error::HelperOutput("not the expected JSON"))?;
    let mut sessions = Vec::with_capacity(output.teams.len());
    for t in output.teams {
        let team_url =
            Url::parse(&t.url).map_err(|_| Error::HelperOutput("a team url is invalid"))?;
        if !is_slack_team_url(&team_url) {
            continue;
        }
        sessions.push(StoredSession {
            team_id: t.id,
            team_name: t.name,
            team_url,
            token: SecretString::from(t.token),
            d_cookie: SecretString::from(t.d_cookie),
        });
    }
    if sessions.is_empty() {
        return Err(Error::HelperOutput("no Slack teams"));
    }
    Ok(sessions)
}

/// Runs the sign-in helper and waits for it. Blocking: call it off the UI thread.
pub fn run_signin_helper(helper: &Path) -> Result<Vec<StoredSession>> {
    let output = Command::new(helper)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .output()
        .map_err(Error::HelperSpawn)?;
    if let Some(e) = exit_error(output.status.code()) {
        return Err(e);
    }
    parse_helper_output(&output.stdout)
}

/// The error for a helper exit code; `None` for 0. No code: killed by a signal.
fn exit_error(code: Option<i32>) -> Option<Error> {
    match code {
        Some(0) => None,
        Some(EXIT_CANCELLED) => Some(Error::Cancelled),
        Some(EXIT_GAVE_UP) => Some(Error::NotFinished),
        Some(EXIT_LOADER) if cfg!(target_os = "linux") => Some(Error::HelperLibrary),
        Some(c) => Some(Error::HelperFailed(format!("exit code {c}"))),
        None => Some(Error::HelperFailed("stopped by a signal".to_owned())),
    }
}

/// The sentence the user sees for a failed sign-in. A missing system library, and on Linux a
/// secret store that fails, name what to install; every other failure stays plain. None shows
/// the error's detail.
pub fn failure_text(e: &Error) -> &'static str {
    failure_text_on(e, cfg!(target_os = "linux"))
}

/// [`failure_text`] with the platform as an argument, so tests cover both everywhere.
fn failure_text_on(e: &Error, linux: bool) -> &'static str {
    match e {
        Error::Keychain(_) if linux => {
            "No keyring found. Install and unlock GNOME Keyring or KWallet."
        }
        Error::HelperLibrary => {
            "Sign-in needs WebKitGTK 4.1. Install libwebkit2gtk-4.1-0 (Debian, Ubuntu), webkit2gtk4.1 (Fedora) or webkit2gtk-4.1 (Arch)."
        }
        _ => SIGNIN_FAILED_TEXT,
    }
}

/// `rusty-slack-signin` next to the current executable.
pub fn helper_path() -> PathBuf {
    let name = format!("{HELPER_NAME}{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(&name)))
        .unwrap_or_else(|| PathBuf::from(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_exit_codes_map_to_errors() {
        assert!(exit_error(Some(0)).is_none());
        assert!(matches!(
            exit_error(Some(EXIT_CANCELLED)),
            Some(Error::Cancelled)
        ));
        assert!(matches!(
            exit_error(Some(EXIT_GAVE_UP)),
            Some(Error::NotFinished)
        ));
        assert!(matches!(
            exit_error(Some(EXIT_FAILED)),
            Some(Error::HelperFailed(_))
        ));
        assert!(matches!(exit_error(None), Some(Error::HelperFailed(_))));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn missing_library_names_what_to_install() {
        let e = exit_error(Some(EXIT_LOADER)).expect("127 is an error");
        assert!(matches!(e, Error::HelperLibrary));
        assert!(failure_text(&e).contains("libwebkit2gtk-4.1-0"));
        let plain = failure_text(&Error::HelperFailed("exit code 9".into()));
        assert_eq!(plain, SIGNIN_FAILED_TEXT);
    }

    /// A secret store that fails says so on Linux, and never quotes the error.
    #[test]
    fn store_failure_names_the_keyring_on_linux_only() {
        let e = Error::Keychain("org.freedesktop.secrets was not provided".into());
        assert_eq!(
            failure_text_on(&e, true),
            "No keyring found. Install and unlock GNOME Keyring or KWallet."
        );
        assert_eq!(failure_text_on(&e, false), SIGNIN_FAILED_TEXT);
        let other = Error::HelperFailed("exit code 9".into());
        assert_eq!(failure_text_on(&other, true), SIGNIN_FAILED_TEXT);
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn exit_127_is_a_plain_failure_off_linux() {
        let e = exit_error(Some(EXIT_LOADER)).expect("127 is an error");
        assert!(matches!(e, Error::HelperFailed(_)));
    }
}
