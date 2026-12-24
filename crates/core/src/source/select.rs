//! Which source core runs on, and the API base of a team.

use slack_auth::StoredSession;
use url::Url;

/// `<team url>/api/` when `team_url` is plain https on slack.com or a
/// subdomain of it; `None` otherwise.
pub(crate) fn api_base(team_url: &Url) -> Option<Url> {
    let host = team_url.host_str()?;
    let slack = host == "slack.com" || host.ends_with(".slack.com");
    let plain = team_url.username().is_empty()
        && team_url.password().is_none()
        && team_url.port().is_none();
    if team_url.scheme() != "https" || !slack || !plain {
        return None;
    }
    let mut api = team_url.clone();
    api.set_path("/api/");
    api.set_query(None);
    api.set_fragment(None);
    Some(api)
}

/// What [`crate::Core::start`] runs on.
pub enum Source {
    Session(StoredSession),
    /// Generated data: no account, no network, no cache file. `live`: simulated events (D23).
    Demo {
        live: bool,
        workspace: DemoWorkspace,
    },
}

/// Which generated workspace [`Source::Demo`] runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoWorkspace {
    /// "Demo workspace": the snaps and the scroll bench run on it.
    Main,
    /// "Northwind Labs": smaller, with slower simulated events.
    Second,
}
