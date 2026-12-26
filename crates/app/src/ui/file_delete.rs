//! "Delete file..." for your own file: the menu item, the confirm, and where the focus and the
//! large view go. Which files are yours and what the delete does are `slack_core`'s.

use super::{
    Pane, State,
    menu::Item,
    message_actions::more_key,
    modal::{self, Dialog, Kind},
    pane_info,
    theme::*,
    views::files::file_row_key,
};
use rune::{El, Tx};
use slack_core::{ChannelFileRow, Command, FileItem, FilesCommand, ViewState, ViewerKind};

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

/// The files of each list that can show: the search results, the Files view and the channel's
/// tab, each in its order.
fn lists(v: &ViewState) -> [Vec<&FileItem>; 3] {
    let search = v.search.iter().flat_map(|s| s.tabs.files.rows.iter());
    let view = v.view.iter().filter_map(|d| d.files());
    let tab = v.channel_files.iter().flat_map(|f| f.rows.iter());
    let tab = tab.filter_map(|r| match r {
        ChannelFileRow::File(f) => Some(f),
        ChannelFileRow::Link(_) => None,
    });
    [
        search.collect(),
        view.flat_map(|rows| rows.iter()).collect(),
        tab.collect(),
    ]
}

/// The row beside the row of file `id`: the next one, else the one before.
fn row_beside(v: &ViewState, id: &str) -> Option<String> {
    let mut lists = lists(v).into_iter();
    let ids = lists.find(|l| l.iter().any(|f| f.id == id))?;
    let at = ids.iter().position(|f| f.id == id)?;
    let beside = ids.get(at + 1).or_else(|| ids.get(at.checked_sub(1)?));
    beside.map(|f| file_row_key(&f.id))
}

impl State {
    /// The name of file `id` when some loaded copy of it is yours.
    pub(in crate::ui) fn own_file_name(&self, id: &str) -> Option<String> {
        let v = &self.view;
        let messages = [Pane::Channel, Pane::Thread]
            .into_iter()
            .filter_map(|p| pane_info(v, p))
            .flat_map(|p| p.rows.iter())
            .flat_map(|m| &m.files)
            .find(|f| f.id == id && f.can_delete);
        if let Some(f) = messages {
            return Some(f.name.clone());
        }
        let mut listed = lists(v).into_iter().flatten();
        let mine = listed.find(|f| f.id == id && f.can_delete);
        mine.map(|f| f.name.clone())
    }

    fn ask_file_delete(&mut self, id: &str, name: &str, at: AskedAt, tx: &mut Tx) {
        self.menu = None;
        self.msg_focus = None;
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
        let beside = row_beside(&self.view, &c.id);
        match c.at {
            AskedAt::Message { pane, ts } => self.focus_message(pane, &ts, tx),
            AskedAt::Row(_) => {
                if let Some(row) = beside {
                    tx.focus(row, tx.focus_visible());
                }
            }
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
            self.free_clip();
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
            if let Some(row) = beside {
                tx.focus(row, tx.focus_visible());
            }
            return;
        }
        // A file's card in a thread opens the view as the channel's does.
        let pane = match self.message_in(self.viewer_pane, &v.ts) {
            Some(_) => self.viewer_pane,
            None => Pane::Thread,
        };
        self.focus_message(pane, &v.ts, tx);
    }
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
