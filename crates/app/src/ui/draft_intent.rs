//! What the "Drafts & sent" rows do. Edit and Send open the draft's conversation or thread and
//! wait for it to show: a pending [`Intent`], dropped by any other navigation, so a send never
//! happens later than expected. Delete asks first. The unsent recordings go to their core here.

use super::views::can_send;
use super::{
    Pane, Slot, State, emoticons, modal,
    richtext_edit::{doc_from_edit, empty_edit},
    theme::*,
};
use rune::{El, Tx};
use slack_core::record::RecordEvent;
use slack_core::{
    ChannelTab, Command, DraftRow, DraftsCommand, DraftsTab, SavedDraftCommand, Status,
    UnsentRecording, ViewKind,
};
use std::cell::RefCell;
use std::collections::HashMap;

/// Key of the Delete button of the draft confirm: focused on open.
const DELETE_KEY: &str = "draft-delete-confirm-delete";

#[derive(Default)]
pub(super) struct DraftsUi {
    /// A `RefCell`: opening a conversation from the sidebar takes `&State`.
    intent: RefCell<Option<Intent>>,
    /// The composer key the delete confirm asks about.
    pub(super) confirm: Option<String>,
    /// The recordings each workspace's core was last told of.
    recordings: HashMap<String, Vec<UnsentRecording>>,
    /// Rows that left the list, with their place: drawn while they fold away.
    pub(super) leaving: Vec<(usize, DraftRow)>,
}

#[derive(Clone)]
struct Intent {
    team: String,
    /// The composer that waits.
    key: String,
    channel: String,
    pane: Pane,
    send: bool,
    /// The failed loads core had counted when this was asked.
    failed: u64,
    /// Its box has shown and has the focus: leaving it now drops the rest.
    arrived: bool,
}

impl DraftsUi {
    pub(super) fn drop_intent(&self) {
        self.intent.borrow_mut().take();
    }

    /// Any way elsewhere drops the intent.
    pub(super) fn sent_command(&self, cmd: &Command) {
        use Command as C;
        if matches!(
            cmd,
            C::OpenChannel(_)
                | C::OpenLinked { .. }
                | C::OpenThread { .. }
                | C::CloseThread
                | C::OpenThreadFromView { .. }
                | C::OpenDm { .. }
                | C::OpenSavedItem { .. }
                | C::OpenActivityItem { .. }
                | C::JumpToMessage { .. }
                | C::JumpToDate { .. }
                | C::JumpToLatest(_)
                | C::Back
                | C::Forward
                | C::OpenView(_)
                | C::Search { .. }
                | C::SearchTab { .. }
                | C::SetChannelTab(_)
                | C::OpenFullProfile { .. }
                | C::OpenDetails { .. }
                | C::BrowseChannels { .. }
                | C::Join { .. }
        ) {
            self.drop_intent();
        }
    }

    /// The composer `key` was edited: what was asked to be sent is no longer what is there.
    pub(super) fn edited(&self, key: &str) {
        self.intent.borrow_mut().take_if(|i| i.key == key);
    }

    /// Another workspace is shown.
    pub(super) fn switched(&mut self) {
        self.drop_intent();
        self.confirm = None;
        self.leaving.clear();
    }

    /// Workspace `team` has a new core, which was told of no recording.
    pub(super) fn forget(&mut self, team: &str) {
        self.recordings.remove(team);
    }
}

impl State {
    /// The row of the Drafts tab for composer `key`.
    pub(super) fn draft_row(&self, key: &str) -> Option<&DraftRow> {
        let data = self.view.view.as_ref()?;
        data.drafts().iter().find(|r| r.key == key)
    }

    /// Edit (and a click) or, with `send`, Send: opens where the draft belongs and waits for it.
    pub(super) fn open_draft(&mut self, key: &str, send: bool) {
        let Some(row) = self.draft_row(key) else {
            return;
        };
        let Some(channel) = row.channel.clone() else {
            return;
        };
        let busy = row.recording.as_ref().is_some_and(|r| r.busy);
        if send && (!can_send(row) || busy) {
            return;
        }
        let saved = row.saved.map(|s| s.id);
        let (thread, writable) = (row.thread_ts.clone(), row.can_send);
        self.menu = None;
        // A second pick before the view moved on: the first one is doing it.
        if saved.is_some_and(|id| self.opening_saved(id)) {
            return;
        }
        let key = slack_core::composer_key(&channel, thread.as_deref());
        // A send leaves its box empty; a draft listed again after it fills the box.
        let emptied = |e| doc_from_edit(e).is_empty();
        if self.composers.get(&key).is_some_and(emptied) {
            self.composers.remove(&key);
        }
        if let Some(id) = saved {
            self.swap_draft(&key, Some(id));
        }
        let pane = match thread {
            Some(ts) => {
                self.command(Command::OpenThreadFromView {
                    channel: channel.clone(),
                    ts,
                });
                self.pane(Slot::Thread)
            }
            None => {
                // A thread covering the message area would hide the box.
                self.uncover_thread();
                if self.view.selected.as_deref() == Some(channel.as_str())
                    && self.files_tab(self.pane(Slot::Channel))
                {
                    self.command(Command::SetChannelTab(ChannelTab::Messages));
                }
                // One with no box may be a channel the sidebar lacks.
                if writable {
                    self.open_channel(&channel);
                } else {
                    self.command(Command::OpenLinked {
                        channel: channel.clone(),
                        ts: None,
                        thread_ts: None,
                    });
                }
                self.pane(Slot::Channel)
            }
        };
        *self.drafts.intent.borrow_mut() = Some(Intent {
            team: self.view.team_id.clone(),
            key,
            channel,
            pane,
            send,
            failed: self.view.failed_load.as_ref().map_or(0, |f| f.1),
            arrived: false,
        });
    }

    /// Every frame: the recordings to their cores, then the pending open or send. True when
    /// something on screen changed.
    pub(super) fn drafts_poll(&mut self, tx: &mut Tx) -> bool {
        self.sync_unsent();
        let drafts = ViewKind::Drafts(DraftsTab::Drafts);
        let stale = self.view_kind() != Some(drafts) && self.drafts.confirm.take().is_some();
        self.follow_draft(tx) || stale
    }

    fn follow_draft(&mut self, tx: &mut Tx) -> bool {
        let Some(mut i) = self.drafts.intent.borrow().clone() else {
            return false;
        };
        let failed = (self.view.failed_load.as_ref())
            .is_some_and(|(key, count)| *key == i.key && *count > i.failed);
        let over = matches!(
            self.view.status,
            Status::SignedOut { .. } | Status::NoSession
        );
        if over || (failed && i.team == self.view.team_id) {
            self.drafts.drop_intent();
            return false;
        }
        let loading = self.view.status == Status::Loading;
        let shows = i.team == self.view.team_id
            && self.view.view.is_none()
            && self.pane_info(i.pane).is_some_and(|p| p.id == i.key);
        let covered = !i.pane.is_thread() && !self.conversation_visible();
        if !shows || covered {
            // Not there yet; or it was, and something else took its place.
            if i.arrived || i.team != self.view.team_id {
                self.drafts.drop_intent();
            }
            return false;
        }
        if self.view.search.is_some() || self.new_msg.is_some() || self.overlay_open() {
            self.drafts.drop_intent();
            return false;
        }
        let arrives = !i.arrived;
        if arrives {
            i.arrived = true;
            *self.drafts.intent.borrow_mut() = Some(i.clone());
            self.focus_composer(i.pane);
            self.check_members(&i.key);
        }
        if !i.send || self.composer_bar(i.pane).is_some() {
            self.drafts.drop_intent();
            return arrives;
        }
        // A thread is there once its messages are.
        let empty = i.pane.is_thread() && self.pane_info(i.pane).is_some_and(|p| p.rows.is_empty());
        if loading || empty || self.awaits_members(&i) {
            return arrives;
        }
        self.drafts.drop_intent();
        self.submit(i.pane, tx);
        true
    }

    /// The draft mentions people, and the list that says who to ask about may still arrive.
    fn awaits_members(&mut self, i: &Intent) -> bool {
        let emoticons = self.settings.emoticons;
        let doc = emoticons::sent(emoticons, doc_from_edit(self.composer_mut(&i.key)));
        !slack_core::is_slash_command(&doc)
            && !slack_core::mentioned_people(&doc).is_empty()
            && (self.view.audiences.get(&i.channel)).is_some_and(|a| a.check_pending)
    }

    /// Tells each workspace's core of its unsent recordings when they change.
    fn sync_unsent(&mut self) {
        for at in 0..self.workspaces.len() {
            let team = self.workspaces[at].view.team_id.clone();
            let list = self.unsent_recordings(&team);
            let told = self.drafts.recordings.get(&team);
            if told.map_or(list.is_empty(), |t| *t == list) {
                continue;
            }
            self.drafts.recordings.insert(team, list.clone());
            let cmd = Command::Drafts(DraftsCommand::Recordings(list));
            self.workspaces[at].core.send(cmd);
        }
    }

    /// Opens the delete confirm, with Delete focused so Enter confirms.
    pub(super) fn ask_delete_draft(&mut self, key: &str, tx: &mut Tx) {
        self.menu = None;
        self.drafts.confirm = Some(key.into());
        tx.focus(DELETE_KEY, true);
    }

    /// The text goes from its composer and the cache, and the recording with it.
    fn draft_delete_confirmed(&mut self, tx: &mut Tx) {
        let Some(key) = self.drafts.confirm.take() else {
            return;
        };
        let row = self.draft_row(&key);
        if let Some(local_id) = row.and_then(|r| r.failed) {
            return self.command(Command::DiscardFailed { local_id });
        }
        if let Some(saved) = row.and_then(|r| r.saved) {
            let delete = SavedDraftCommand::Delete { id: saved.id };
            return self.command(Command::Drafts(DraftsCommand::Saved(delete)));
        }
        let files = row.is_some_and(|r| r.files + r.gifs > 0);
        let recording = row.and_then(|r| r.recording.clone());
        if recording.as_ref().is_some_and(|r| r.busy) {
            return;
        }
        // A blank save also when no composer was built for it.
        self.composers.insert(key.clone(), empty_edit());
        self.draft_edited(&key);
        if files {
            self.command(Command::DiscardPending { key: key.clone() });
        }
        if let Some(r) = recording {
            self.record_press(&key, &r.id, RecordEvent::Discard, tx);
        }
    }

    fn cancel_draft_delete(&mut self) {
        self.drafts.confirm = None;
    }
}

/// The delete-draft confirm and its scrim, while one is asked.
pub(super) fn delete_confirm(s: &State, t: &Theme) -> Option<El> {
    let row = s.draft_row(s.drafts.confirm.as_deref()?)?;
    let line = match (row.files + row.gifs, &row.recording) {
        (1, None) if row.gifs > 0 => "Its GIF is deleted too. This cannot be undone.",
        (_, None) if row.gifs > 0 => "Its GIFs are deleted too. This cannot be undone.",
        (_, Some(_)) if row.gifs > 0 => {
            "Its GIFs and recording are deleted too. This cannot be undone."
        }
        (0, None) => "This cannot be undone.",
        (0, Some(_)) => "Its recording is deleted too. This cannot be undone.",
        (1, None) => "Its file is deleted too. This cannot be undone.",
        (_, None) => "Its files are deleted too. This cannot be undone.",
        (_, Some(_)) => "Its files and recording are deleted too. This cannot be undone.",
    };
    let busy = row.recording.as_ref().is_some_and(|r| r.busy);
    let ok = (!busy).then_some(|s: &mut State, tx: &mut Tx| s.draft_delete_confirmed(tx));
    Some(modal::dialog_full(
        modal::Dialog {
            prefix: "draft-delete",
            title: match row.failed {
                Some(_) => "Delete message?".to_string(),
                None => "Delete draft?".to_string(),
            },
            body: modal::body_text(line, t),
            ok_key: DELETE_KEY,
            ok_label: "Delete".into(),
            cancel_label: "Cancel".into(),
            ok_kind: modal::Kind::Danger,
        },
        t,
        State::cancel_draft_delete,
        ok,
        None,
    ))
}
