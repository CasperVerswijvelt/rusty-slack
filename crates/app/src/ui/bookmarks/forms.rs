//! The bookmark forms: add a bookmark or a folder, edit a link, rename a folder. Core's answer
//! (`ViewState::bookmark_add`) closes the form or shows its error.

use crate::ui::{
    Pane, State,
    form_modal::{Spec, Submit},
};
use rune::Tx;
use slack_core::{
    BookmarkChange, BookmarkCommand, BookmarkIcon, BookmarkKind, BookmarkRow, Command,
    bookmark_find,
};
use std::sync::Arc;

fn link_fields(spec: Spec, name: &str, emoji: &str) -> Spec {
    Spec {
        label: "Link".into(),
        placeholder: "https://".into(),
        second: Some(("Name".into(), "Optional".into(), name.into())),
        emoji: Some(emoji.into()),
        ..spec
    }
}

fn name_field(spec: Spec) -> Spec {
    Spec {
        label: "Name".into(),
        placeholder: "e.g. Guides".into(),
        ..spec
    }
}

impl State {
    /// Opens the add form for the open channel, into `folder` when given.
    pub(in crate::ui) fn open_add_bookmark(
        &mut self,
        pane: Pane,
        folder: Option<String>,
        tx: &mut Tx,
    ) {
        let Some(channel) = self.conv(pane).selected.clone() else {
            return;
        };
        let spec = Spec {
            title: "Add a bookmark".into(),
            primary: "Add".into(),
            ..Spec::default()
        };
        self.open_bookmark_form(link_fields(spec, "", ""), tx, move |s, link| {
            let emoji = Some(s.form_emoji()).filter(|e| !e.is_empty());
            BookmarkCommand::Add {
                channel: channel.clone(),
                folder: folder.clone(),
                title: Some(s.form_second()).filter(|t| !t.is_empty()),
                link,
                emoji,
            }
        });
    }

    pub(in crate::ui) fn open_add_folder(&mut self, pane: Pane, tx: &mut Tx) {
        let Some(channel) = self.conv(pane).selected.clone() else {
            return;
        };
        let spec = Spec {
            title: "Add a folder".into(),
            primary: "Add".into(),
            ..Spec::default()
        };
        self.open_bookmark_form(name_field(spec), tx, move |_, title| {
            BookmarkCommand::AddFolder {
                channel: channel.clone(),
                title,
                emoji: None,
            }
        });
    }

    /// A link's form has Link, Name and emoji, a folder's only its name.
    pub(super) fn open_edit_bookmark(&mut self, pane: Pane, id: &str, tx: &mut Tx) {
        let Some(channel) = self.conv(pane).selected.clone() else {
            return;
        };
        let Some(b) = bookmark_find(&self.conv(pane).bookmarks, id).cloned() else {
            return;
        };
        let spec = Spec {
            primary: "Save".into(),
            require_change: true,
            ..Spec::default()
        };
        if b.kind == BookmarkKind::Folder {
            let spec = Spec {
                title: "Rename folder".into(),
                initial: b.title.clone(),
                ..name_field(spec)
            };
            let id = b.id;
            self.open_bookmark_form(spec, tx, move |_, title| BookmarkCommand::Edit {
                channel: channel.clone(),
                id: id.clone(),
                change: BookmarkChange {
                    title,
                    link: None,
                    emoji: None,
                },
            });
            return;
        }
        let was = emoji_name(&b);
        let spec = Spec {
            title: "Edit bookmark".into(),
            initial: b.link.clone().unwrap_or_default(),
            ..link_fields(spec, &b.title, &was)
        };
        let id = b.id;
        self.open_bookmark_form(spec, tx, move |s, link| {
            // `None` leaves the emoji as it is, "" clears it.
            let emoji = Some(s.form_emoji()).filter(|e| *e != was);
            BookmarkCommand::Edit {
                channel: channel.clone(),
                id: id.clone(),
                change: BookmarkChange {
                    title: s.form_second(),
                    link: Some(link),
                    emoji,
                },
            }
        });
    }

    fn open_bookmark_form(
        &mut self,
        spec: Spec,
        tx: &mut Tx,
        command: impl Fn(&State, String) -> BookmarkCommand + 'static,
    ) {
        let submit: Submit = Arc::new(move |s, _, text, _| {
            let command = command(s, text);
            s.bookmark_wait = Some(s.view.bookmark_add.as_ref().map_or(0, |b| b.seq));
            s.set_form_busy(true);
            s.command(Command::Bookmark(command));
        });
        self.open_form(spec, submit, tx);
    }

    /// Core answered the form: it closes on success and shows the error otherwise.
    pub(in crate::ui) fn track_bookmark_add(&mut self) {
        let Some(base) = self.bookmark_wait else {
            return;
        };
        if self.form.is_none() {
            self.bookmark_wait = None;
            return;
        }
        let Some(add) = self.view.bookmark_add.clone().filter(|a| a.seq > base) else {
            return;
        };
        self.bookmark_wait = None;
        match add.error {
            None => self.close_form(),
            Some(error) => {
                self.set_form_busy(false);
                self.set_form_error(Some(error));
            }
        }
    }
}

/// The name of the bookmark's emoji, empty for none.
fn emoji_name(b: &BookmarkRow) -> String {
    match &b.icon {
        Some(BookmarkIcon::Emoji(e)) => e.name.clone(),
        _ => String::new(),
    }
}
