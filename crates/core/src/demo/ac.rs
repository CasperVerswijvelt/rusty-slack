//! Demo data for the composer lists: two user groups, and people only the edge search knows.

use super::slack::api_user;
use super::*;

/// (id, handle, real name): in the workspace, but never fetched by the sidebar or the rows,
/// so the core only meets them through the people search.
const EDGE_ONLY: [(&str, &str, &str); 4] = [
    ("UDEMOE1", "dennis", "Dennis Ritchie"),
    ("UDEMOE2", "barbara", "Barbara Liskov"),
    ("UDEMOE3", "alan", "Alan Kay"),
    ("UDEMOE4", "donald", "Donald Knuth"),
];

impl DemoSource {
    /// `design` (with you) and `oncall` (others), as `usergroups.list` gives them.
    pub(super) fn groups(&self, include_users: bool) -> Vec<slack_api::UserGroup> {
        let u = self.p.users;
        let ids = |range: &[usize]| -> Vec<String> {
            range
                .iter()
                .filter_map(|&i| u.get(i))
                .map(|d| d.0.to_string())
                .collect()
        };
        let group = |id: &str, handle: &str, name: &str, description: &str, users: Vec<String>| {
            slack_api::UserGroup {
                id: id.into(),
                handle: handle.into(),
                name: name.into(),
                description: description.into(),
                user_count: users.len() as u32,
                users: if include_users { users } else { Vec::new() },
            }
        };
        vec![
            group(
                "SDEMODSN",
                "design",
                "Design team",
                "Everyone on design",
                ids(&[0, 1, 2]),
            ),
            group(
                "SDEMOONC",
                "oncall",
                "On call",
                "Whoever carries the pager",
                ids(&[3, 4]),
            ),
        ]
    }

    /// People whose name, handle or real name contains `query`: the edge-only ones and the
    /// workspace's own, as Slack's `users/search` would answer.
    pub(super) fn edge_search(&self, query: &str) -> Vec<slack_api::User> {
        let q = query.trim().to_lowercase();
        let hit = |names: [&str; 3]| names.iter().any(|n| n.to_lowercase().contains(&q));
        let record = |id: &str, handle: &str, real: &str, display: &str| UserRecord {
            id: id.into(),
            name: handle.into(),
            real_name: real.into(),
            display_name: display.into(),
            ..UserRecord::default()
        };
        let own = self
            .p
            .users
            .iter()
            .filter(|(_, h, r, d)| hit([h, r, d]))
            .map(|(i, h, r, d)| record(i, h, r, d));
        let extra = EDGE_ONLY
            .iter()
            .filter(|(_, h, r)| hit([h, r, ""]))
            .map(|(i, h, r)| {
                let mut u = record(i, h, r, "");
                // One of them has a status, so the search's People tab shows one.
                if *h == "donald" {
                    u.status_emoji = Some(":books:".into());
                    u.status_text = Some("Writing".into());
                    u.status_expiration = Some(0);
                }
                u
            });
        extra.chain(own).map(api_user).collect()
    }
}
