//! Decisions of the sign-in helper, kept free of wry and tao so they can be
//! tested. The helper feeds what it sees (the `d` cookie, `localConfig_v2`, the
//! page url, the handoff page's HTML) and does what [`SigninFlow::next`] says.
//!
//! After login Slack may open its desktop handoff page
//! (`https://<team>.slack.com/ssb/redirect`) instead of the web client, so
//! `localConfig_v2` is never written. The flow then sends the view to the web
//! client, and falls back to the `api_token` in the handoff page's boot data.

use crate::helper::{HelperOutput, HelperTeam};
use crate::local_config::is_slack_team_url;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};
use url::Url;

/// The web client: Slack's "use Slack in your browser" target.
pub const CLIENT_URL: &str = "https://app.slack.com/client";
/// How long `localConfig_v2` may stay empty after the cookie before the boot
/// data token is used.
pub const FALLBACK_AFTER: Duration = Duration::from_secs(10);
/// No token this long after the cookie: give up and say so.
pub const GIVE_UP_AFTER: Duration = Duration::from_secs(60);
/// Navigations to the client, in total. Stops a redirect loop with changing urls.
const MAX_NAVIGATIONS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    /// `slack://...`: hands the session to the desktop app. Never followed.
    DesktopHandoff,
    /// `https://<team>.slack.com/ssb/redirect`: the "Launching" page.
    SsbRedirect,
    /// `https://app.slack.com/client...`: the web client.
    Client,
    Other,
}

pub fn classify_url(url: &str) -> PageKind {
    let Ok(url) = Url::parse(url) else {
        return PageKind::Other;
    };
    if url.scheme() == "slack" {
        return PageKind::DesktopHandoff;
    }
    if url.scheme() != "https" {
        return PageKind::Other;
    }
    let path = url.path();
    if url.host_str() == Some("app.slack.com")
        && (path == "/client" || path.starts_with("/client/"))
    {
        return PageKind::Client;
    }
    if is_slack_team_url(&url) && (path == "/ssb/redirect" || path.starts_with("/ssb/redirect/")) {
        return PageKind::SsbRedirect;
    }
    PageKind::Other
}

/// Slack hosts that are never a workspace: the marketing site (sign-in footer
/// links: legal, help, download) and service pages.
const NOT_WORKSPACE_HOSTS: &[&str] = &[
    "slack.com",
    "www.slack.com",
    "status.slack.com",
    "api.slack.com",
    "docs.slack.com",
];

/// Whether a page's request for a new window (`window.open`, a `target=_blank`
/// link, as the workspace picker uses) is loaded in the sign-in view instead.
/// Only an https workspace page (`<team>.slack.com`, `app.slack.com`): the
/// helper has one view and no back button, so a footer link that replaced the
/// sign-in page would strand it.
pub fn follow_new_window(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| {
        is_slack_team_url(&url)
            && url
                .host_str()
                .is_some_and(|h| !NOT_WORKSPACE_HOSTS.contains(&h))
    })
}

/// The `xoxc-` token in Slack's boot data: `"api_token":"(xoxc-[^"]+)"`.
pub fn extract_api_token(html: &str) -> Option<&str> {
    find_values(html, "api_token").find(|v| is_xoxc(v))
}

/// Every raw value of `"key":"<value>"` in `text`, the value ending at the next
/// `"` (no escapes: the fields read here never contain one).
fn find_values<'a>(text: &'a str, key: &str) -> impl Iterator<Item = &'a str> {
    let needle = format!("\"{key}\":\"");
    let mut rest = text;
    std::iter::from_fn(move || {
        let start = rest.find(&needle)? + needle.len();
        let after = &rest[start..];
        let end = after.find('"')?;
        rest = &after[end..];
        Some(&after[..end])
    })
}

/// A Slack team or enterprise id such as `T0123ABC`.
fn is_team_id(s: &str) -> bool {
    s.len() >= 2
        && (s.starts_with('T') || s.starts_with('E'))
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// The team from the handoff page: token and team id from its boot data, url
/// from the page's own host, name from the host's first label (`acme` for
/// `acme.slack.com` and `acme.enterprise.slack.com`). `None` if the token or
/// the team id is missing, or if the page holds more than one distinct value
/// of either: they cannot be paired, so nothing is guessed.
fn team_from_boot_html(page_url: &str, html: &str) -> Option<FallbackTeam> {
    let page = Url::parse(page_url).ok()?;
    if !is_slack_team_url(&page) {
        return None;
    }
    let host = page.host_str()?;
    let name = host.strip_suffix(".slack.com")?.split('.').next()?;
    if name.is_empty() || host == "app.slack.com" {
        return None;
    }
    let token = only_one(find_values(html, "api_token").filter(|v| is_xoxc(v)))?;
    let id = only_one(find_values(html, "team_id").filter(|v| is_team_id(v)))?;
    Some(FallbackTeam {
        id: id.to_owned(),
        name: name.to_owned(),
        url: format!("https://{host}/"),
        token: token.to_owned(),
    })
}

/// The single distinct value, or `None` for none or several.
fn only_one<'a>(mut values: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let first = values.next()?;
    values.all(|v| v == first).then_some(first)
}

fn is_xoxc(v: &str) -> bool {
    v.len() > "xoxc-".len() && v.starts_with("xoxc-")
}

struct FallbackTeam {
    id: String,
    name: String,
    url: String,
    token: String,
}

#[derive(Debug)]
pub enum Action {
    Wait,
    /// Load [`CLIENT_URL`].
    NavigateToClient,
    /// Print this and exit 0.
    Emit(HelperOutput),
    /// Show the error in the window; closing it exits [`crate::EXIT_GAVE_UP`].
    GiveUp,
}

/// The sign-in state. Holds secrets in memory only, and never prints them.
#[derive(Default)]
pub struct SigninFlow {
    cookie: Option<(Instant, String)>,
    local_config: Option<String>,
    fallback: Option<FallbackTeam>,
    navigated_from: BTreeSet<String>,
    navigate: bool,
    gave_up: bool,
}

impl SigninFlow {
    pub fn new() -> Self {
        Self::default()
    }

    /// The `d` cookie. The clock starts at the first sighting.
    pub fn cookie_seen(&mut self, now: Instant, d_cookie: &str) {
        if d_cookie.is_empty() {
            return;
        }
        match &mut self.cookie {
            Some((_, value)) => d_cookie.clone_into(value),
            None => self.cookie = Some((now, d_cookie.to_owned())),
        }
    }

    pub fn local_config_seen(&mut self, json: &str) {
        self.local_config = Some(json.to_owned());
    }

    /// The page's `location.href`. Once the cookie exists, any page but the web
    /// client is left for it, once per url.
    pub fn page_seen(&mut self, url: &str) {
        if self.cookie.is_none()
            || url.is_empty()
            || classify_url(url) == PageKind::Client
            || self.navigated_from.len() >= MAX_NAVIGATIONS
        {
            return;
        }
        if self.navigated_from.insert(url.to_owned()) {
            self.navigate = true;
        }
    }

    /// The HTML of the page at `page_url`, read for its boot data.
    pub fn boot_html_seen(&mut self, page_url: &str, html: &str) {
        if classify_url(page_url) != PageKind::SsbRedirect {
            return;
        }
        if let Some(team) = team_from_boot_html(page_url, html) {
            self.fallback = Some(team);
        }
    }

    /// True once [`Action::GiveUp`] was returned.
    pub fn gave_up(&self) -> bool {
        self.gave_up
    }

    pub fn next(&mut self, now: Instant) -> Action {
        if self.gave_up {
            return Action::Wait;
        }
        let Some((cookie_at, d_cookie)) = &self.cookie else {
            return Action::Wait;
        };
        if let Some(output) = self
            .local_config
            .as_deref()
            .and_then(|config| HelperOutput::from_capture(config, d_cookie))
        {
            return Action::Emit(output);
        }
        let waited = now.saturating_duration_since(*cookie_at);
        if waited >= FALLBACK_AFTER
            && let Some(team) = &self.fallback
        {
            return Action::Emit(HelperOutput {
                teams: vec![HelperTeam {
                    id: team.id.clone(),
                    name: team.name.clone(),
                    url: team.url.clone(),
                    token: team.token.clone(),
                    d_cookie: d_cookie.clone(),
                }],
            });
        }
        if waited >= GIVE_UP_AFTER {
            self.gave_up = true;
            return Action::GiveUp;
        }
        if std::mem::take(&mut self.navigate) {
            return Action::NavigateToClient;
        }
        Action::Wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SSB: &str = "https://acme.slack.com/ssb/redirect";
    const FAKE_TOKEN: &str = "xoxc-1111-2222-3333-fake";
    const BOOT_HTML: &str = r#"<html><script>var boot_data = {"team_id":"T0FAKE01","api_token":"xoxc-1111-2222-3333-fake","other":"x"};</script></html>"#;

    #[test]
    fn new_window_followed_only_for_https_workspace_pages() {
        assert!(follow_new_window("https://acme.slack.com/"));
        assert!(follow_new_window("https://acme.enterprise.slack.com/"));
        assert!(follow_new_window("https://app.slack.com/client/T0FAKE01"));
        // Footer and service links: not a workspace.
        assert!(!follow_new_window("https://slack.com/intl/en-gb/legal"));
        assert!(!follow_new_window("https://www.slack.com/help"));
        assert!(!follow_new_window("https://status.slack.com/"));
        assert!(!follow_new_window("http://acme.slack.com/"));
        assert!(!follow_new_window("slack://open"));
        assert!(!follow_new_window("https://evilslack.com/"));
        assert!(!follow_new_window("https://example.com/"));
        assert!(!follow_new_window("not a url"));
    }

    #[test]
    fn handoff_url_is_detected() {
        assert_eq!(classify_url(SSB), PageKind::SsbRedirect);
        assert_eq!(
            classify_url("https://acme.slack.com/ssb/redirect?entry_point=x"),
            PageKind::SsbRedirect
        );
        assert_eq!(
            classify_url("slack://magic-login/abc?team=T0FAKE01"),
            PageKind::DesktopHandoff
        );
        assert_eq!(classify_url("slack://open"), PageKind::DesktopHandoff);
        assert_eq!(
            classify_url("https://app.slack.com/client"),
            PageKind::Client
        );
        assert_eq!(
            classify_url("https://app.slack.com/client/T0FAKE01/C0FAKE"),
            PageKind::Client
        );
        assert_eq!(
            classify_url("https://app.slack.com/clientx"),
            PageKind::Other
        );
        assert_eq!(
            classify_url("http://acme.slack.com/ssb/redirect"),
            PageKind::Other
        );
        assert_eq!(
            classify_url("https://evil.example/ssb/redirect"),
            PageKind::Other
        );
        assert_eq!(
            classify_url("https://app.slack.com/signin"),
            PageKind::Other
        );
    }

    #[test]
    fn api_token_extracted_from_boot_html() {
        assert_eq!(extract_api_token(BOOT_HTML), Some(FAKE_TOKEN));
        assert_eq!(
            extract_api_token(r#"{"api_token":"xoxb-nope","api_token":"xoxc-9-fake"}"#),
            Some("xoxc-9-fake")
        );
        assert_eq!(extract_api_token(r#"{"api_token":"xoxc-"}"#), None);
        assert_eq!(
            extract_api_token(r#"{"api_token":"xoxc-unterminated"#),
            None
        );
        assert_eq!(extract_api_token("<html>no boot data</html>"), None);
    }

    #[test]
    fn helper_gives_up_after_timeout() {
        let t0 = Instant::now();
        let mut flow = SigninFlow::new();
        // No cookie yet: the user is still signing in, however long.
        assert!(matches!(
            flow.next(t0 + Duration::from_secs(600)),
            Action::Wait
        ));

        flow.cookie_seen(t0, "fake-d");
        flow.page_seen(SSB);
        assert!(matches!(flow.next(t0), Action::NavigateToClient));
        // The same page again does not navigate again.
        flow.page_seen(SSB);
        assert!(matches!(
            flow.next(t0 + Duration::from_secs(1)),
            Action::Wait
        ));
        // The client page is never left.
        flow.page_seen(CLIENT_URL);
        assert!(matches!(
            flow.next(t0 + Duration::from_secs(2)),
            Action::Wait
        ));

        assert!(matches!(
            flow.next(t0 + GIVE_UP_AFTER - Duration::from_millis(1)),
            Action::Wait
        ));
        assert!(matches!(flow.next(t0 + GIVE_UP_AFTER), Action::GiveUp));
        assert!(matches!(flow.next(t0 + GIVE_UP_AFTER * 2), Action::Wait));
    }

    #[test]
    fn boot_data_token_used_after_fallback_delay() {
        let t0 = Instant::now();
        let mut flow = SigninFlow::new();
        flow.cookie_seen(t0, "fake-d");
        flow.boot_html_seen(SSB, BOOT_HTML);
        assert!(matches!(
            flow.next(t0 + FALLBACK_AFTER - Duration::from_millis(1)),
            Action::Wait
        ));
        let Action::Emit(output) = flow.next(t0 + FALLBACK_AFTER) else {
            panic!("expected output");
        };
        let team = &output.teams[0];
        assert_eq!(team.id, "T0FAKE01");
        assert_eq!(team.name, "acme");
        assert_eq!(team.url, "https://acme.slack.com/");
        assert_eq!(team.token, FAKE_TOKEN);
        assert_eq!(team.d_cookie, "fake-d");

        // Boot data without a team id, or from a page that is not the handoff page, is not used.
        let mut flow = SigninFlow::new();
        flow.cookie_seen(t0, "fake-d");
        flow.boot_html_seen(SSB, r#"{"api_token":"xoxc-1-fake"}"#);
        flow.boot_html_seen("https://app.slack.com/ssb/redirect", BOOT_HTML);
        flow.boot_html_seen("https://acme.slack.com/messages", BOOT_HTML);
        assert!(matches!(flow.next(t0 + FALLBACK_AFTER), Action::Wait));
    }

    /// Token and team id from `html` on `page`, after the fallback delay.
    fn fallback(page: &str, html: &str) -> Option<HelperTeam> {
        let t0 = Instant::now();
        let mut flow = SigninFlow::new();
        flow.cookie_seen(t0, "fake-d");
        flow.boot_html_seen(page, html);
        match flow.next(t0 + FALLBACK_AFTER) {
            Action::Emit(mut output) => Some(output.teams.remove(0)),
            _ => None,
        }
    }

    #[test]
    fn grid_host_gets_the_fallback() {
        let team = fallback("https://acme.enterprise.slack.com/ssb/redirect", BOOT_HTML)
            .expect("grid host uses the boot data");
        assert_eq!(team.name, "acme");
        assert_eq!(team.url, "https://acme.enterprise.slack.com/");
        assert_eq!(team.id, "T0FAKE01");
        assert!(fallback("https://slack.com/ssb/redirect", BOOT_HTML).is_none());
    }

    #[test]
    fn boot_html_with_several_teams_is_not_guessed() {
        let two_teams =
            r#"{"team_id":"T0FAKE01","api_token":"xoxc-1-fake"},{"team_id":"T0FAKE02"}"#;
        assert!(fallback(SSB, two_teams).is_none());
        let two_tokens =
            r#"{"team_id":"T0FAKE01","api_token":"xoxc-1-fake","api_token":"xoxc-2-fake"}"#;
        assert!(fallback(SSB, two_tokens).is_none());
        // The same team and token repeated is one team.
        let repeated = r#"{"team_id":"T0FAKE01","api_token":"xoxc-1-fake"},{"team_id":"T0FAKE01","api_token":"xoxc-1-fake","api_token":"xoxb-nope"}"#;
        let team = fallback(SSB, repeated).expect("one team");
        assert_eq!(team.token, "xoxc-1-fake");
    }

    #[test]
    fn local_config_wins_without_delay() {
        let t0 = Instant::now();
        let mut flow = SigninFlow::new();
        flow.boot_html_seen(SSB, BOOT_HTML);
        flow.local_config_seen(
            r#"{"teams":{"T0FAKE02":{"id":"T0FAKE02","name":"Beta","url":"https://beta.slack.com/","token":"xoxc-2-fake"}}}"#,
        );
        assert!(matches!(flow.next(t0), Action::Wait));
        flow.cookie_seen(t0, "fake-d");
        let Action::Emit(output) = flow.next(t0) else {
            panic!("expected output");
        };
        assert_eq!(output.teams[0].id, "T0FAKE02");
    }
}
