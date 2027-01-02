//! Where a click on a link in a message goes: a person, a conversation of this app, or the
//! browser.

use crate::Status;
use crate::workspaces::url_host;

/// Ids of the links the app puts on mentions. No address has these schemes
/// (`link_scheme_allowed`), so a message cannot spell one as a link of its own.
const USER: &str = "slack-user:";
const CHANNEL: &str = "slack-channel:";
const GROUP: &str = "slack-group:";

/// The link of a mention of person `id`.
pub fn user_link(id: &str) -> String {
    format!("{USER}{id}")
}

/// The link of a mention of channel `id`.
pub fn channel_link(id: &str) -> String {
    format!("{CHANNEL}{id}")
}

/// The link of a mention of user group `id`.
pub fn group_link(id: &str) -> String {
    format!("{GROUP}{id}")
}

/// Whether `url` is a mention's link, not an address.
pub fn is_mention_link(url: &str) -> bool {
    [USER, CHANNEL, GROUP].iter().any(|p| url.starts_with(p))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkRoute {
    /// The person's profile: of a mention (`team` is `None`), else of a profile link of
    /// workspace `team`.
    Profile {
        team: Option<String>,
        user: String,
    },
    /// The user group's dialog.
    Group(String),
    /// A conversation of workspace `team` (`None`: the one the link is in).
    Open {
        team: Option<String>,
        channel: String,
        ts: Option<String>,
        thread_ts: Option<String>,
    },
    Browser,
}

/// A workspace of the rail, as [`route_link`] sees it.
#[derive(Debug, Clone, Copy)]
pub struct LinkWorkspace<'a> {
    pub team: &'a str,
    /// Its address, with or without scheme.
    pub url: &'a str,
    pub status: &'a Status,
}

/// Routes `url`, clicked in workspace `active` of the rail's `workspaces`.
pub fn route_link(url: &str, workspaces: &[LinkWorkspace], active: usize) -> LinkRoute {
    if let Some(id) = url.strip_prefix(USER) {
        return LinkRoute::Profile {
            team: None,
            user: id.into(),
        };
    }
    if let Some(id) = url.strip_prefix(GROUP) {
        return LinkRoute::Group(id.into());
    }
    if let Some(id) = url.strip_prefix(CHANNEL) {
        return LinkRoute::Open {
            team: None,
            channel: id.into(),
            ts: None,
            thread_ts: None,
        };
    }
    address_link(url, workspaces, active).unwrap_or(LinkRoute::Browser)
}

/// The host, path (without its first slash) and query of http(s) address `url`.
pub(crate) fn host_and_path(url: &str) -> Option<(&str, &str, &str)> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let rest = rest.split('#').next()?;
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    Some((host, path, query))
}

/// An address of a signed-in workspace that the app shows itself: a message or conversation
/// (what [`crate::permalink`] builds) or a profile ([`crate::profile_url`]). `None` for
/// anything else.
fn address_link(url: &str, workspaces: &[LinkWorkspace], active: usize) -> Option<LinkRoute> {
    let (host, path, query) = host_and_path(url)?;
    let signed_in = |w: &&LinkWorkspace| {
        !matches!(w.status, Status::SignedOut { .. } | Status::NoSession)
            && url_host(w.url).eq_ignore_ascii_case(host)
    };
    // Two sessions of one address: the one the link is in.
    let workspace = workspaces
        .get(active)
        .filter(signed_in)
        .or_else(|| workspaces.iter().find(signed_in))?;
    let mut parts = path.trim_end_matches('/').split('/');
    match parts.next() {
        Some("archives") => message_link(parts, query, workspace.team),
        Some("team") => {
            let user = parts.next().filter(|u| is_id(u, ['U', 'W']))?;
            parts.next().is_none().then(|| LinkRoute::Profile {
                team: Some(workspace.team.into()),
                user: user.into(),
            })
        }
        _ => None,
    }
}

/// Whether `id` is one of Slack's: one of `first`, then capitals and digits.
fn is_id<const N: usize>(id: &str, first: [char; N]) -> bool {
    id.len() > 1
        && id.starts_with(first)
        && id
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// `<channel>[/p<ts>][?thread_ts=<ts>]`, what follows `/archives/`.
fn message_link<'a>(
    mut parts: impl Iterator<Item = &'a str>,
    query: &str,
    team: &str,
) -> Option<LinkRoute> {
    let channel = parts.next().filter(|c| {
        c.starts_with(['C', 'D', 'G'])
            && c.chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    })?;
    let ts = match parts.next() {
        Some(p) => Some(link_ts(p)?),
        None => None,
    };
    if parts.next().is_some() {
        return None;
    }
    let thread_ts = match query.split('&').find_map(|q| q.strip_prefix("thread_ts=")) {
        Some(t) => {
            let (secs, micros) = t.split_once('.')?;
            if !digits(secs, SECS) || !digits(micros, MICROS) {
                return None;
            }
            Some(t.to_string())
        }
        None => None,
    };
    Some(LinkRoute::Open {
        team: Some(team.into()),
        channel: channel.into(),
        ts,
        thread_ts,
    })
}

/// The digits of a message's timestamp, before and after its point.
const SECS: usize = 10;
const MICROS: usize = 6;

fn digits(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_digit())
}

/// `p1796000000000100` to `1796000000.000100`: the last six digits are the fraction.
fn link_ts(p: &str) -> Option<String> {
    let n = p.strip_prefix('p').filter(|n| digits(n, SECS + MICROS))?;
    let (secs, micros) = n.split_at(SECS);
    Some(format!("{secs}.{micros}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const READY: Status = Status::Ready;

    fn team<'a>(team: &'a str, url: &'a str, status: &'a Status) -> LinkWorkspace<'a> {
        LinkWorkspace { team, url, status }
    }

    fn route(url: &str) -> LinkRoute {
        let teams = [
            team("T1", "acme.slack.com", &READY),
            team("T2", "https://other.slack.com/", &READY),
        ];
        route_link(url, &teams, 0)
    }

    #[test]
    fn a_signed_out_workspace_is_not_opened_and_the_active_one_wins() {
        let ended = Status::SignedOut { by_user: false };
        let url = "https://acme.slack.com/archives/C01";
        let out = [team("T1", "acme.slack.com", &ended)];
        assert_eq!(route_link(url, &out, 0), LinkRoute::Browser);
        let twice = [
            team("T1", "acme.slack.com", &READY),
            team("T2", "acme.slack.com", &READY),
        ];
        assert_eq!(route_link(url, &twice, 1), open("T2", "C01", None, None));
    }

    #[test]
    fn mentions_go_to_the_profile_or_the_channel() {
        assert_eq!(route(&user_link("U1")), profile(None, "U1"));
        assert_eq!(
            route(&channel_link("C1")),
            LinkRoute::Open {
                team: None,
                channel: "C1".into(),
                ts: None,
                thread_ts: None
            }
        );
    }

    fn open(team: &str, channel: &str, ts: Option<&str>, thread_ts: Option<&str>) -> LinkRoute {
        LinkRoute::Open {
            team: Some(team.into()),
            channel: channel.into(),
            ts: ts.map(Into::into),
            thread_ts: thread_ts.map(Into::into),
        }
    }

    #[test]
    fn a_message_link_of_a_signed_in_workspace_opens_the_message() {
        assert_eq!(
            route("https://acme.slack.com/archives/C01/p1796000000000100"),
            open("T1", "C01", Some("1796000000.000100"), None)
        );
        // Another signed-in workspace, its address as saved and in any case.
        assert_eq!(
            route("https://Other.slack.com/archives/G02/p1796000000000100/"),
            open("T2", "G02", Some("1796000000.000100"), None)
        );
        assert_eq!(
            route("https://acme.slack.com/archives/D03"),
            open("T1", "D03", None, None)
        );
    }

    #[test]
    fn a_reply_link_carries_its_thread() {
        let link = crate::permalink(
            "acme.slack.com",
            "C01",
            "1796000050.000200",
            Some("1796000000.000100"),
        );
        assert_eq!(
            route(&link),
            open(
                "T1",
                "C01",
                Some("1796000050.000200"),
                Some("1796000000.000100")
            )
        );
    }

    #[test]
    fn links_of_elsewhere_or_that_cannot_be_read_go_to_the_browser() {
        for url in [
            "https://elsewhere.slack.com/archives/C01/p1796000000000100",
            "https://acme.slack.com.example.com/archives/C01",
            "https://acme.slack.com@example.com/archives/C01",
            "https://acme.slack.com/",
            "https://acme.slack.com/files/U1/F1/cat.png",
            "https://acme.slack.com/archives/",
            "https://acme.slack.com/archives/general",
            "https://acme.slack.com/archives/C01/p12",
            "https://acme.slack.com/archives/C01/1796000000000100",
            "https://acme.slack.com/archives/C01/pabc1796000000000100",
            "https://acme.slack.com/archives/C01/p1796000000000100/more",
            "https://acme.slack.com/archives/C01/p1796000000000100?thread_ts=x",
            // Not the shape of a timestamp: 10 digits, then 6.
            "https://acme.slack.com/archives/C01/p1234567",
            "https://acme.slack.com/archives/C01/p17960000000001000",
            "https://acme.slack.com/archives/C01/p1796000000000100?thread_ts=1.2",
        ] {
            assert_eq!(route(url), LinkRoute::Browser, "{url}");
        }
    }

    fn profile(team: Option<&str>, user: &str) -> LinkRoute {
        LinkRoute::Profile {
            team: team.map(Into::into),
            user: user.into(),
        }
    }

    #[test]
    fn a_profile_link_of_a_signed_in_workspace_opens_the_profile() {
        for (url, team, user) in [
            ("https://acme.slack.com/team/U01AB", "T1", "U01AB"),
            ("https://acme.slack.com/team/W01/", "T1", "W01"),
            ("https://Other.slack.com/team/U02?tab=about#x", "T2", "U02"),
        ] {
            assert_eq!(route(url), profile(Some(team), user), "{url}");
        }
        let link = crate::profile_url("acme.slack.com", "U01").unwrap();
        assert_eq!(route(&link), profile(Some("T1"), "U01"));
    }

    #[test]
    fn other_team_addresses_go_to_the_browser() {
        for url in [
            "https://acme.slack.com/team",
            "https://acme.slack.com/team/",
            "https://acme.slack.com/team/U",
            "https://acme.slack.com/team/T01",
            "https://acme.slack.com/team/B01",
            "https://acme.slack.com/team/u01",
            "https://acme.slack.com/team/U01-x",
            "https://acme.slack.com/team/U01/more",
            "https://elsewhere.slack.com/team/U01",
            "https://acme.slack.com@example.com/team/U01",
        ] {
            assert_eq!(route(url), LinkRoute::Browser, "{url}");
        }
        let ended = Status::SignedOut { by_user: false };
        let out = [team("T1", "acme.slack.com", &ended)];
        let url = "https://acme.slack.com/team/U01";
        assert_eq!(route_link(url, &out, 0), LinkRoute::Browser);
    }

    #[test]
    fn other_links_go_to_the_browser() {
        for url in ["https://example.com/", "mailto:a@example.com", ""] {
            assert_eq!(route(url), LinkRoute::Browser, "{url}");
        }
    }
}
