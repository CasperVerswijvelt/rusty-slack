//! What the app says of kept recordings: the launch message, the sign-out confirm and a delete
//! that failed. The texts name conversations: never log them.

use super::{Record, Records};
use crate::{Status, ViewState};

pub const NOT_DELETED: &str = "Couldn't delete the recording. Try again.";
pub const SENT_NOT_DELETED: &str = "The recording was sent, but couldn't be deleted here.";

/// What the sign-out confirm knows of the workspace's recordings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SignOutNote {
    #[default]
    None,
    /// There are some: signing out deletes them.
    Deletes,
    /// They could not all be deleted: the user decides again.
    Failed,
}

impl SignOutNote {
    pub fn text(self) -> &'static str {
        match self {
            SignOutNote::None => "You can sign in again at any time.",
            SignOutNote::Deletes => {
                "Unsent recordings in this workspace will be deleted. You can sign in again at any time."
            }
            SignOutNote::Failed => {
                "Couldn't delete every unsent recording. If you sign out now, they stay on this computer."
            }
        }
    }
}

/// The message at launch. `newest` names the newest kept recording's conversation, of `count`;
/// `unread`: some could not be read.
pub fn launch_message(newest: Option<&str>, count: usize, unread: bool) -> String {
    let mut text = match (newest, count) {
        (None, _) => return "Couldn't read your unsent recordings. They are kept.".to_string(),
        (Some(newest), 0 | 1) => format!("Unsent recording in {newest}"),
        (Some(newest), n) => format!("Unsent recordings in {newest} and {} more", n - 1),
    };
    if unread {
        text.push_str(". Some couldn't be read.");
    }
    text
}

/// How the message names conversation `id` of `v`.
fn place(v: &ViewState, id: &str) -> String {
    let mut rows = v.sections.iter().flat_map(|s| &s.rows);
    match rows.find(|r| r.id == id) {
        Some(row) if row.kind.is_channel() => format!("#{}", row.name),
        Some(row) => row.name.clone(),
        None => match v.pill_names.channel(id) {
            Some(name) => format!("#{name}"),
            None => "a conversation outside your sidebar".to_string(),
        },
    }
}

impl Records {
    /// The launch message, once the conversations of the workspaces it speaks of are loaded.
    /// `active` is the view on screen, `views` are all. A workspace that is not signed in is not
    /// waited for or counted: its recordings are named after the sign-in.
    pub fn take_launch_message(
        &mut self,
        active: &ViewState,
        views: &[&ViewState],
    ) -> Option<String> {
        if self.unnamed.is_empty() && !self.unread {
            return None;
        }
        let loaded = |v: &ViewState| matches!(v.status, Status::Ready | Status::Offline);
        if !loaded(active) {
            return None;
        }
        let of = |r: &Record| {
            let v = views.iter().find(|v| v.team_id == r.target.team)?;
            (loaded(v) || v.status == Status::Loading).then_some(*v)
        };
        let kept = self.list.iter().filter(|r| self.unnamed.contains(&r.id));
        let here: Vec<(&Record, &ViewState)> = kept.filter_map(|r| Some((r, of(r)?))).collect();
        if here.iter().any(|(_, v)| !loaded(v)) {
            return None;
        }
        let newest = here.last().map(|(r, v)| place(v, r.target.channel()));
        if newest.is_none() && !self.unread {
            return None;
        }
        let text = launch_message(newest.as_deref(), here.len(), self.unread);
        let named: Vec<String> = here.iter().map(|(r, _)| r.id.clone()).collect();
        self.unnamed.retain(|id| !named.contains(id));
        self.unread = false;
        Some(text)
    }
}
