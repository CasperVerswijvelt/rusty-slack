//! Message and conversation links built locally (D18), with no call.

/// `https://<workspace>/archives/<channel>/p<ts without the dot>`; a reply (`thread_root` is
/// another ts) adds `?thread_ts=<root>&cid=<channel>`. `team_url` is the workspace address
/// with or without scheme and trailing slash; the link is always https.
pub fn permalink(team_url: &str, channel: &str, ts: &str, thread_root: Option<&str>) -> String {
    let host = crate::workspaces::url_host(team_url);
    let digits: String = ts.chars().filter(|c| *c != '.').collect();
    let mut link = format!("https://{host}/archives/{channel}/p{digits}");
    if let Some(root) = thread_root.filter(|r| *r != ts) {
        link.push_str(&format!("?thread_ts={root}&cid={channel}"));
    }
    link
}

/// The link of a conversation, `https://<workspace>/archives/<channel>`; `team_url` as for
/// [`permalink`].
pub fn channel_url(team_url: &str, channel: &str) -> String {
    let host = crate::workspaces::url_host(team_url);
    format!("https://{host}/archives/{channel}")
}
