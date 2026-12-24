//! What the app says of kept recordings: the launch message, the sign-out confirm, and a send or
//! delete that failed. The texts name conversations: never log them.

use super::{MAYBE_SENT_NOTE, Record, RecordTarget, Records};
use crate::{Command, Status, ViewState};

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
/// `maybe_sent`: its send started; `unread`: some could not be read.
fn launch_message(newest: Option<&str>, count: usize, maybe_sent: bool, unread: bool) -> String {
    let mut text = match (newest, count) {
        (None, _) => return "Couldn't read your unsent recordings. They are kept.".to_string(),
        (Some(newest), 0 | 1) => format!("Unsent recording in {newest}"),
        (Some(newest), n) => format!("Unsent recordings in {newest} and {} more", n - 1),
    };
    if maybe_sent && count == 1 {
        text.push_str(". It may have been sent already.");
        if unread {
            text.push_str(" Some couldn't be read.");
        }
    } else if unread {
        text.push_str(". Some couldn't be read.");
    }
    text
}

/// How a message names the composer of `target`: "a thread in #design (Acme)", with the workspace
/// when `views`, all there are, has more than one signed in.
fn place(views: &[&ViewState], target: &RecordTarget) -> String {
    let id = target.channel();
    let view = views.iter().find(|v| v.team_id == target.team);
    let row = view.and_then(|v| v.sections.iter().flat_map(|s| &s.rows).find(|r| r.id == id));
    let name = row.map(|r| r.name.as_str());
    let mut place = match name.or_else(|| view?.pill_names.channel(id)) {
        Some(name) if row.is_some_and(|r| !r.kind.is_channel()) => name.to_string(),
        Some(name) => format!("#{name}"),
        None => "a conversation outside your sidebar".to_string(),
    };
    if target.composer.contains(':') {
        place.insert_str(0, "a thread in ");
    }
    if let Some(v) = view
        && views.iter().filter(|v| v.status.signed_in()).count() > 1
    {
        place.push_str(&format!(" ({})", v.workspace_name));
    }
    place
}

/// The toast saying `text` of the composer of `target`. It offers "Open" only where that
/// conversation can still be opened: not one you left or were removed from, nor in a workspace
/// that is signed out.
fn toast(views: &[&ViewState], target: RecordTarget, text: String) -> Command {
    let view = views.iter().find(|v| v.team_id == target.team);
    if view.is_some_and(|v| v.status.signed_in() && v.has_conversation(target.channel())) {
        Command::ShowOpenToast { text, target }
    } else {
        Command::ShowToast { text }
    }
}

/// The toast for a send of the recording of `target` that failed with `why` while its message
/// box was not on screen.
pub fn send_failed_toast(views: &[&ViewState], target: RecordTarget, why: &str) -> Command {
    let place = place(views, &target);
    let text = format!("Couldn't send the recording in {place}. {why}");
    toast(views, target, text)
}

impl Records {
    /// The launch message, once the conversations of the workspaces it speaks of are loaded.
    /// `active` is the view on screen, `views` are all. A workspace that is not signed in is not
    /// waited for or counted: its recordings are named after the sign-in. With it comes its
    /// toast.
    pub fn take_launch_message(
        &mut self,
        active: &ViewState,
        views: &[&ViewState],
    ) -> Option<(String, Command)> {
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
        let newest = here.last().map(|(r, _)| r.target.clone());
        if newest.is_none() && !self.unread {
            return None;
        }
        let named_place = newest.as_ref().map(|target| place(views, target));
        let maybe_sent = here
            .iter()
            .any(|(r, _)| r.note.as_deref() == Some(MAYBE_SENT_NOTE));
        let text = launch_message(named_place.as_deref(), here.len(), maybe_sent, self.unread);
        let named: Vec<String> = here.iter().map(|(r, _)| r.id.clone()).collect();
        self.unnamed.retain(|id| !named.contains(id));
        self.unread = false;
        let command = match newest {
            Some(target) => toast(views, target, text.clone()),
            None => Command::ShowToast { text: text.clone() },
        };
        Some((text, command))
    }
}
