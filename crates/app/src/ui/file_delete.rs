//! "Delete file" for your own file: the menu item, the confirm, and where the focus and the
//! large view go. Which files are yours and what the delete does are `slack_core`'s.

use super::{
    Pane, Slot, State,
    menu::Item,
    message_actions::more_key,
    modal::{self, Dialog, Kind},
    theme::*,
    views::{files::file_row_key, files_bar},
};
use rune::{El, Tx};
use slack_core::{Command, FilesCommand, ViewerKind};

/// Key of the Delete button: focused on open, so Enter confirms.
const OK_KEY: &str = "file-delete-confirm-delete";

/// Where the delete was asked: its opener takes the focus back on Cancel.
#[derive(Clone)]
pub(in crate::ui) enum AskedAt {
    /// The More menu of message `ts`.
    Message { pane: Pane, ts: String },
    /// The menu of the list row keyed so.
    Row(String),
    /// The large view's menu.
    Viewer,
}

/// The confirm that is open.
pub(in crate::ui) struct FileConfirm {
    pub(in crate::ui) id: String,
    name: String,
    at: AskedAt,
}

/// The danger item of a menu that asks to delete file `id`, called `label`.
pub(in crate::ui) fn item(
    key: impl Into<String>,
    label: impl Into<String>,
    id: &str,
    name: &str,
    at: AskedAt,
) -> Item {
    let (id, name) = (id.to_string(), name.to_string());
    Item::new(key, label)
        .danger()
        .on(move |s: &mut State, tx: &mut Tx| s.ask_file_delete(&id, &name, at.clone(), tx))
}

impl State {
    fn ask_file_delete(&mut self, id: &str, name: &str, at: AskedAt, tx: &mut Tx) {
        self.menu = None;
        self.open.msg_focus = None;
        // A page that arrives now would step the view behind the confirm.
        self.stop_step_wait();
        self.confirm_file = Some(FileConfirm {
            id: id.to_string(),
            name: name.to_string(),
            at,
        });
        tx.focus(OK_KEY, true);
    }

    fn cancel_file_delete(&mut self, tx: &mut Tx) {
        let Some(c) = self.confirm_file.take() else {
            return;
        };
        let opener = match c.at {
            // With no hover the row builds no More button now: the message takes the focus.
            AskedAt::Message { pane, ts } if !self.has_toolbar(pane, &ts) => {
                return self.focus_message(pane, &ts, tx);
            }
            AskedAt::Message { pane, ts } => more_key(pane, &ts),
            AskedAt::Row(row) => format!("{row}-more"),
            AskedAt::Viewer => "viewer-more".to_string(),
        };
        tx.focus(opener, tx.focus_visible());
    }

    fn file_delete_confirmed(&mut self, tx: &mut Tx) {
        let Some(c) = self.confirm_file.take() else {
            return;
        };
        // Read before the command: the file leaves the lists with it.
        let beside = self.view.file_beside(&c.id).map(file_row_key);
        match c.at {
            AskedAt::Message { pane, ts } => self.focus_message(pane, &ts, tx),
            AskedAt::Row(_) => focus_beside(beside, tx),
            AskedAt::Viewer => self.viewer_drops(&c.id, beside, tx),
        }
        self.command(Command::Files(FilesCommand::Delete { id: c.id }));
    }

    /// The large view leaves file `id`, about to be deleted: it shows the neighbour, or closes
    /// when it stood alone.
    fn viewer_drops(&mut self, id: &str, beside: Option<String>, tx: &mut Tx) {
        let Some(v) = self.viewer.clone().filter(|v| v.file_id == id) else {
            return;
        };
        if let Some(next) = self.step_off_viewer() {
            self.show_step(next);
            self.say_step(tx);
            tx.focus("viewer-more", tx.focus_visible());
            return;
        }
        if v.is_video() {
            self.free_clip_of(self.viewer_pane, &v.file_id);
        }
        match v.kind {
            ViewerKind::Text => self.drop_text(),
            ViewerKind::Pdf => self.drop_pdf(),
            _ => {}
        }
        // The file goes, so nothing flies back to it.
        tx.instant();
        let from_list = self.viewer_return.as_deref();
        let from_list = from_list.is_some_and(|k| k.starts_with("file-row-"));
        self.drop_viewer();
        if from_list {
            focus_beside(beside, tx);
            return;
        }
        // A file's card in a thread opens the view as the channel's does.
        let pane = match self.message_in(self.viewer_pane, &v.ts) {
            Some(_) => self.viewer_pane,
            None => self.pane(Slot::Thread),
        };
        self.focus_message(pane, &v.ts, tx);
    }
}

/// Focuses `row`, beside a row about to go. With none there or none mounted: what heads that
/// list, its filter field or its tab.
fn focus_beside(row: Option<String>, tx: &mut Tx) {
    let ring = tx.focus_visible();
    tx.read_elements(move |_: &mut State, elements, tx| {
        let there = |key: &&str| {
            let mut all = elements.iter();
            all.any(|e| !e.exiting && e.key.as_deref() == Some(*key))
        };
        // "Recently viewed" draws no filter field.
        let heads = [
            files_bar::FIELD_KEY,
            "files-tab-recent",
            "search-tab-Files",
            "header-tab-files",
        ];
        let to = row.as_deref().into_iter().chain(heads).find(there);
        if let Some(to) = to {
            tx.focus(to.to_string(), ring);
        }
    });
}

/// The confirm and its scrim, while one is asked. It lies over the large view.
pub(super) fn confirm(s: &State, t: &Theme) -> Option<El> {
    let c = s.confirm_file.as_ref()?;
    let body = format!(
        "{} will be removed for everyone. This cannot be undone.",
        c.name
    );
    let layer = modal::dialog_cancel_tx(
        Dialog {
            prefix: "file-delete",
            title: "Delete file".to_string(),
            body: modal::body_line(body, t.text_strong).wrap_anywhere(),
            ok_key: OK_KEY,
            ok_label: "Delete".into(),
            cancel_label: "Cancel".into(),
            ok_kind: Kind::Danger,
        },
        t,
        State::cancel_file_delete,
        State::file_delete_confirmed,
    );
    // The large view's layer is itself modal, which the message list's sticky day headers rank
    // over its siblings: this goes over it.
    Some(layer.paint_order(1))
}
