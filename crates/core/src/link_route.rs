//! Where a click on a link in a message goes: a person, a conversation of this app, or the
//! browser.

/// Ids of the links the app puts on mentions. No address has these schemes
/// (`link_scheme_allowed`), so a message cannot spell one as a link of its own.
const USER: &str = "slack-user:";
const CHANNEL: &str = "slack-channel:";

/// The link of a mention of person `id`.
pub fn user_link(id: &str) -> String {
    format!("{USER}{id}")
}

/// The link of a mention of channel `id`.
pub fn channel_link(id: &str) -> String {
    format!("{CHANNEL}{id}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkRoute {
    /// The person's profile.
    Profile(String),
    /// A conversation of workspace `team` (`None`: the one the link is in).
    Open {
        team: Option<String>,
        channel: String,
        ts: Option<String>,
        thread_ts: Option<String>,
    },
    Browser,
}

/// Routes `url`. `workspaces` are the signed-in ones as (team id, address), the one the link is
/// in first.
pub fn route_link(url: &str, workspaces: &[(&str, &str)]) -> LinkRoute {
    if let Some(id) = url.strip_prefix(USER) {
        return LinkRoute::Profile(id.into());
    }
    if let Some(id) = url.strip_prefix(CHANNEL) {
        return LinkRoute::Open {
            team: None,
            channel: id.into(),
            ts: None,
            thread_ts: None,
        };
    }
    let _ = workspaces;
    LinkRoute::Browser
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEAMS: [(&str, &str); 2] = [("T1", "acme.slack.com"), ("T2", "https://other.slack.com/")];

    fn route(url: &str) -> LinkRoute {
        route_link(url, &TEAMS)
    }

    #[test]
    fn mentions_go_to_the_profile_or_the_channel() {
        assert_eq!(route(&user_link("U1")), LinkRoute::Profile("U1".into()));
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

    #[test]
    fn other_links_go_to_the_browser() {
        for url in ["https://example.com/", "mailto:a@example.com", ""] {
            assert_eq!(route(url), LinkRoute::Browser, "{url}");
        }
    }
}
