//! Message and conversation links built locally (D18), with no call.

/// `https://<workspace>/archives/<channel>/p<ts without the dot>`; a reply (`thread_root` is
/// another ts) adds `?thread_ts=<root>&cid=<channel>`. `team_url` is the workspace address
/// with or without scheme and trailing slash; the link is always https.
pub fn permalink(team_url: &str, channel: &str, ts: &str, thread_root: Option<&str>) -> String {
    let host = crate::workspaces::url_host(team_url);
    let digits: String = ts.chars().filter(|c| *c != '.').collect();
    let mut link = format!("https://{host}/archives/{channel}/p{digits}");
    if let Some(root) = thread_root.filter(|r| *r != ts) {
        in_thread(&mut link, channel, root);
    }
    link
}

/// Adds what names the thread of `root` to a message's link.
fn in_thread(link: &mut String, channel: &str, root: &str) {
    link.push_str(&format!("?thread_ts={root}&cid={channel}"));
}

/// What "Copy link" on message `ts` gives, `window_thread` being the thread a window shows
/// alone. That thread's first message names its thread there, so a click on the link stays.
pub fn copied_link(
    team_url: &str,
    channel: &str,
    ts: &str,
    thread_root: Option<&str>,
    window_thread: Option<&str>,
) -> String {
    let mut link = permalink(team_url, channel, ts, thread_root);
    if window_thread == Some(ts) {
        in_thread(&mut link, channel, ts);
    }
    link
}

/// The link of person `user`'s profile, `https://<workspace>/team/<user>`; `None` while the
/// workspace address is not known.
pub fn profile_url(team_url: &str, user: &str) -> Option<String> {
    let host = crate::workspaces::url_host(team_url);
    (!host.is_empty()).then(|| format!("https://{host}/team/{user}"))
}

/// The link of a conversation, `https://<workspace>/archives/<channel>`; `team_url` as for
/// [`permalink`].
pub fn channel_url(team_url: &str, channel: &str) -> String {
    let host = crate::workspaces::url_host(team_url);
    format!("https://{host}/archives/{channel}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = "1796000000.000100";

    #[test]
    fn a_profile_link_needs_the_workspace_address() {
        assert_eq!(
            profile_url("https://acme.slack.com/", "U01").as_deref(),
            Some("https://acme.slack.com/team/U01")
        );
        assert_eq!(profile_url("", "U01"), None);
    }

    #[test]
    fn the_first_message_of_a_thread_names_its_thread_only_in_its_window() {
        let copied = |ts, root, window| copied_link("acme.slack.com", "C01", ts, root, window);
        let plain = "https://acme.slack.com/archives/C01/p1796000000000100";
        assert_eq!(copied(ROOT, Some(ROOT), None), plain);
        assert_eq!(
            copied(ROOT, Some(ROOT), Some(ROOT)),
            format!("{plain}?thread_ts={ROOT}&cid=C01")
        );
        // A first message whose record carries no thread yet.
        assert_eq!(
            copied(ROOT, None, Some(ROOT)),
            format!("{plain}?thread_ts={ROOT}&cid=C01")
        );
        // A reply is the same everywhere.
        let reply = "1796000050.000200";
        assert_eq!(
            copied(reply, Some(ROOT), Some(ROOT)),
            permalink("acme.slack.com", "C01", reply, Some(ROOT))
        );
    }
}
