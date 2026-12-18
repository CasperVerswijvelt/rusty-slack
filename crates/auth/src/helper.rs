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
/// Exit 1 means the user closed the window.
pub fn run_signin_helper(helper: &Path) -> Result<Vec<StoredSession>> {
    let output = Command::new(helper)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .output()
        .map_err(Error::HelperSpawn)?;
    match output.status.code() {
        Some(0) => {}
        Some(1) => return Err(Error::Cancelled),
        _ => return Err(Error::HelperFailed(output.status.to_string())),
    }
    parse_helper_output(&output.stdout)
}

/// `rusty-slack-signin` next to the current executable.
pub fn helper_path() -> PathBuf {
    let name = format!("{HELPER_NAME}{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(&name)))
        .unwrap_or_else(|| PathBuf::from(name))
}
