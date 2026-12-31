//! New message (Cmd+N, the sidebar compose icon): Slack's "New message" view in the message
//! area. A "To:" field takes people as chips, a dropdown lists the people `slack-core` found
//! (`Command::PeopleSearch`, known users only: D13), and the normal composer sits below. Sending
//! hands core the people and the text (`OpenDmAndSend`): it opens the DM or group DM, then
//! sends. The pane closes once core has the conversation, on Esc, and when anything else opens.
//! Files wait under `NEW_MESSAGE_KEY`; they go when the pane closes, as its text does, unless
//! its Send waits or was refused.

mod handover;

use super::announce::say;
use super::bounds;
use super::{
    Slot, State, avatar,
    clickable::{clickable, roomy},
    composer, composer_room,
    edit_flow::Return,
    empty, fit, icons, list_counts, pending_files, pick_list, richtext_edit,
    switcher::appear_now,
    theme::*,
};
use rune::{
    El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, edit_access_opt, el, icon, row, text,
    text_input,
};
use rune_kit::Placement;
use slack_core::recipient_said;
use slack_core::{
    Command, Doc, FilesCommand, MPIM_MAX, MediaKey, NEW_MESSAGE_KEY, PaneCommand, PersonRow,
    Status, ViewState, initial, new_message_can_send,
};

/// Key of the To field's text input: focused on open.
pub(super) const TO_KEY: &str = "new-message-to";
/// Key of the To box, which the dropdown hangs under.
const BOX_KEY: &str = "new-message-box";

const TITLE: &str = "New message";
const HINT_TITLE: &str = "Start a conversation";
const HINT: &str = "Type a name to find people you've talked to before. People you've never \
                    talked to can't be found here yet.";

/// The To row's side inset; the dropdown starts at it too.
const INSET: f32 = 16.0;
/// Space above and below the To field, inside the row.
const ROW_PAD_Y: f32 = 12.0;
const CHIP_H: f32 = 24.0;
const CHIP_AVATAR: f32 = 20.0;
const CHIP_RADIUS: f32 = 4.0;
const AVATAR: f32 = 28.0;

/// One picked person.
struct Chip {
    id: String,
    name: String,
    avatar: Option<MediaKey>,
}

/// The open pane.
pub(super) struct NewMessage {
    to: TextEdit,
    chips: Vec<Chip>,
    /// The highlighted row of the dropdown.
    selected: usize,
    /// The composer's text: dropped when the pane closes. Empty from a Send on.
    pub(super) text: TextEdit,
    /// The document a Send waits with, until core has the conversation or gives up.
    sent: Option<Doc>,
    /// A Send was refused: leaving the pane keeps it, Esc does not.
    held: bool,
    /// The To field's width in window points, as laid out: the dropdown is as wide.
    field_w: f32,
    /// An earlier run's pane: the people and text core was last told to keep.
    kept: Option<(Vec<String>, Doc)>,
}

impl NewMessage {
    fn empty() -> NewMessage {
        NewMessage {
            to: TextEdit::default(),
            chips: Vec::new(),
            selected: 0,
            text: richtext_edit::empty_edit(),
            sent: None,
            held: false,
            field_w: 0.0,
            kept: None,
        }
    }

    /// One of the pane's fields is marked focused.
    pub(super) fn focused(&self) -> bool {
        self.to.focused || self.text.focused
    }

    pub(super) fn to_focused(&self) -> bool {
        self.to.focused
    }

    pub(super) fn focus_to(&mut self) {
        self.to.focused = true;
    }

    pub(super) fn blur(&mut self) {
        self.to.focused = false;
        self.text.focused = false;
    }

    /// A Send waits for its conversation.
    pub(super) fn sending(&self) -> bool {
        self.sent.is_some()
    }

    /// Whether the Send button works.
    pub(super) fn can_send(&self, v: &ViewState) -> bool {
        self.sent.is_none()
            && new_message_can_send(
                !self.chips.is_empty(),
                !richtext_edit::doc_from_edit(&self.text).is_empty(),
                v.pending_files.get(NEW_MESSAGE_KEY),
            )
    }
}

/// Commands that show something else in the message area: the pane makes way.
pub(super) fn replaces_pane(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::OpenChannel(_)
            | Command::OpenView(_)
            // Later pages load by themselves, also while the pane covers the results.
            | Command::Search { page: 1, .. }
            | Command::JumpToMessage { .. }
            | Command::OpenLinked { .. }
            | Command::OpenThreadFromView { .. }
            | Command::OpenSavedItem { .. }
            | Command::OpenActivityItem { .. }
            | Command::Back
            | Command::Forward
    )
}

impl State {
    /// Cmd+N and the compose icon: opens the pane with the To field focused. Not over a modal.
    pub(super) fn open_new_message(&mut self, tx: &mut Tx) {
        if self.shows_signin() || self.modal_open() {
            return;
        }
        // Also with the pane open already, when no command says so.
        self.leave_list();
        self.uncover_thread();
        if self.new_msg.is_none() {
            self.stop_channel_clip();
            self.menu = None;
            self.picker = None;
            self.open.msg_focus = None;
            for c in self.composers.values_mut() {
                c.focused = false;
            }
            // The To field takes the focus, also from an edit the pane hides.
            if let Some(e) = &mut self.editing {
                e.edit.focused = false;
            }
            // A pane closed while its Send waited comes back as it was.
            let stashed = self.new_msg_stash.take();
            self.new_msg = Some(stashed.unwrap_or_else(NewMessage::empty));
            self.report_seen(self.pane(Slot::Channel));
            self.new_message_shown();
        }
        tx.focus(TO_KEY, true);
    }

    /// The files an earlier run left in the pane go up now. A hidden workspace's pane is
    /// not on screen: it says so once switched to.
    fn new_message_shown(&mut self) {
        if self.taking_hidden || self.placing_cores {
            return;
        }
        self.command(Command::Files(FilesCommand::NewMessageShown));
    }

    /// The workspace came on screen: its message boxes did, and the pane it has open.
    pub(super) fn workspace_shown(&mut self) {
        // A hidden start has no window yet: `end_background_start` comes back here.
        if self.background.hidden {
            return;
        }
        self.command(Command::Files(FilesCommand::WindowOpened));
        if self.new_msg.is_some() {
            self.new_message_shown();
        }
    }

    /// The conversation whose sidebar row looks selected: none while a view, the search results
    /// or the New message pane covers the conversation.
    pub(super) fn selected_row(&self) -> Option<&str> {
        let v = self.view_state();
        v.selected
            .as_deref()
            .filter(|_| v.view.is_none() && v.search.is_none() && self.new_msg.is_none())
    }

    /// Esc: the user gives the pane up, a refused one too.
    pub(super) fn dismiss_new_message(&mut self) {
        if let Some(n) = &mut self.new_msg {
            n.held = false;
        }
        self.close_new_message();
    }

    /// Closes the pane, its draft dropped; the open conversation's composer gets the focus.
    pub(super) fn close_new_message(&mut self) {
        if self.drop_new_message() {
            self.report_seen(self.pane(Slot::Channel));
            // The browser over it keeps the keys.
            if self.browser.is_none() {
                self.focus_composer(self.pane(Slot::Channel));
            }
        }
    }

    /// Takes the pane away, its files with it. One whose Send waits (it may still fail) or
    /// was refused is set aside instead. True when there was a pane.
    pub(super) fn drop_new_message(&mut self) -> bool {
        let Some(mut n) = self.new_msg.take() else {
            return false;
        };
        n.to.focused = false;
        n.text.focused = false;
        if n.sent.is_some() || n.held {
            self.new_msg_stash = Some(n);
        } else {
            self.command(Command::DiscardPending {
                key: NEW_MESSAGE_KEY.into(),
            });
        }
        true
    }

    /// An earlier run's Send never reached its conversation, or files waited in the pane: it
    /// opens with its people and text, once. Nothing is sent.
    pub(super) fn restore_new_message(&mut self, view: &ViewState) {
        let Some(kept) = &view.new_message_kept else {
            return;
        };
        let signed_out = matches!(view.status, Status::SignedOut { .. } | Status::NoSession);
        if signed_out || self.new_msg_restored {
            return;
        }
        self.new_msg_restored = true;
        // One set aside shows them once it is opened.
        if self.new_msg_stash.is_none() {
            self.new_message_shown();
        }
        if self.new_msg.is_some() || self.new_msg_stash.is_some() {
            return;
        }
        let ids = kept.people.iter().map(|p| p.id.clone()).collect();
        let chips = kept.people.iter().map(|p| Chip {
            id: p.id.clone(),
            name: p.name.clone(),
            avatar: p.avatar.clone(),
        });
        let mut text = richtext_edit::edit_from_doc(&kept.doc, &view.pill_names);
        text.focused = !kept.people.is_empty();
        let mut to = TextEdit::default();
        to.focused = !text.focused;
        self.new_msg = Some(NewMessage {
            to,
            kept: Some((ids, richtext_edit::doc_from_edit(&text))),
            chips: chips.collect(),
            text,
            ..NewMessage::empty()
        });
        for c in self.composers.values_mut() {
            c.focused = false;
        }
    }

    /// Tells core what a restored pane holds now, so the next start brings that back and not
    /// the older text. Nothing while its Send waits.
    pub(super) fn keep_restored_new_message(&mut self) {
        let ws = &mut self.win;
        let Some(n) = ws.new_msg.as_mut().or(ws.new_msg_stash.as_mut()) else {
            return;
        };
        let Some(kept) = n.kept.as_mut().filter(|_| n.sent.is_none()) else {
            return;
        };
        let users: Vec<String> = n.chips.iter().map(|c| c.id.clone()).collect();
        let doc = richtext_edit::doc_from_edit(&n.text);
        if kept.0 == users && kept.1 == doc {
            return;
        }
        *kept = (users.clone(), doc.clone());
        self.command(Command::KeepNewMessage { users, doc });
    }

    /// The people the dropdown lists: core's matches for the typed query, minus the chips.
    fn person_rows(&self) -> Vec<&PersonRow> {
        let Some(n) = self.new_msg.as_ref() else {
            return Vec::new();
        };
        if n.to.text.trim().is_empty() || n.chips.len() >= MPIM_MAX {
            return Vec::new();
        }
        self.view
            .people
            .iter()
            .filter(|p| !n.chips.iter().any(|c| c.id == p.id))
            .collect()
    }

    pub(super) fn new_message_listed(&self) -> Option<(usize, bool)> {
        let to = &self.new_msg.as_ref()?.to;
        (to.focused && !to.text.trim().is_empty()).then(|| {
            let pending = self.view.people_for != to.text;
            (self.person_rows().len(), pending)
        })
    }

    /// The To text changed: asks core for the matches, the first one highlighted.
    fn field_changed(&mut self) {
        let Some(n) = &mut self.new_msg else {
            return;
        };
        n.selected = 0;
        let query = n.to.text.clone();
        self.command(Command::PeopleSearch { query });
    }

    /// Up or Down in the dropdown, wrapping.
    fn field_move(&mut self, down: bool, tx: &mut Tx) {
        let count = self.person_rows().len();
        if let (Some(n), true) = (&mut self.new_msg, count > 0) {
            let at = n.selected.min(count - 1);
            n.selected = if down {
                (at + 1) % count
            } else {
                (at + count - 1) % count
            };
            let at = n.selected;
            if let Some(p) = self.person_rows().get(at) {
                tx.scroll_into_view(person_key(&p.id));
            }
        }
    }

    /// Makes a chip of `person` and empties the query.
    fn add_chip(&mut self, person: &PersonRow, tx: &mut Tx) {
        let Some(n) = &mut self.new_msg else {
            return;
        };
        if n.chips.len() >= MPIM_MAX || n.chips.iter().any(|c| c.id == person.id) {
            return;
        }
        n.chips.push(Chip {
            id: person.id.clone(),
            name: person.name.clone(),
            avatar: person.avatar.clone(),
        });
        n.to.clear();
        n.selected = 0;
        say(recipient_said(&person.name, true), tx);
        self.command(Command::PeopleSearch {
            query: String::new(),
        });
    }

    fn remove_chip(&mut self, id: &str, tx: &mut Tx) {
        let Some(n) = &mut self.new_msg else {
            return;
        };
        if let Some(at) = n.chips.iter().position(|c| c.id == id) {
            say(recipient_said(&n.chips.remove(at).name, false), tx);
        }
    }

    /// Enter in the To field: picks the highlighted person, else opens the conversation.
    fn field_enter(&mut self, tx: &mut Tx) {
        let rows = self.person_rows();
        let pick = self
            .new_msg
            .as_ref()
            .and_then(|n| rows.get(n.selected.min(rows.len().saturating_sub(1))))
            .map(|p| (*p).clone());
        match pick {
            Some(p) => self.add_chip(&p, tx),
            // A query with no match does nothing.
            None if self
                .new_msg
                .as_ref()
                .is_some_and(|n| n.to.text.trim().is_empty()) =>
            {
                self.new_message_send(tx)
            }
            None => {}
        }
    }

    /// Send, or Enter on the chips alone: core opens the DM (a group DM for several people)
    /// and sends the text and files there. The field empties at once, as any composer's; the
    /// pane stays until core has the conversation.
    pub(super) fn new_message_send(&mut self, tx: &mut Tx) {
        let Ok(replaced) = self.new_message_command(tx) else {
            return;
        };
        let files = self.files_gate(NEW_MESSAGE_KEY);
        let emoticons = self.settings.emoticons;
        let Some(n) = &self.new_msg else {
            return;
        };
        if n.chips.is_empty() || n.sent.is_some() || files == Some(false) {
            return;
        }
        let users: Vec<String> = n.chips.iter().map(|c| c.id.clone()).collect();
        let doc = replaced.unwrap_or_else(|| richtext_edit::doc_from_edit(&n.text));
        let doc = super::emoticons::sent(emoticons, doc);
        // As the Send button: without files it takes text.
        if files.is_none() && doc.is_empty() {
            return;
        }
        // `+:emoji:` alone is a reaction, never a message.
        if files.is_none() && slack_core::plus_reaction(&doc, &self.view.custom_emoji).is_some() {
            self.toast_on_screen(slack_core::PLUS_NEW_MESSAGE.into());
            return;
        }
        let anyway = (self.answered.take())
            .is_some_and(|a| a.alt && *a.composer == *NEW_MESSAGE_KEY && a.doc == doc);
        let pane = self.pane(Slot::Channel);
        if !anyway && self.ask_alt(pane, NEW_MESSAGE_KEY, true, &doc) {
            return;
        }
        let Some(n) = &mut self.new_msg else {
            return;
        };
        n.sent = Some(doc.clone());
        // Core drops its copy: a pane that gets the Send back is told anew.
        if let Some(kept) = &mut n.kept {
            *kept = Default::default();
        }
        let focused = n.text.focused;
        n.text = richtext_edit::empty_edit();
        n.text.focused = focused;
        self.command(Command::OpenDmAndSendDoc { users, doc });
    }

    /// A command is never posted to the people as typed: it opens or runs, or says why not
    /// (`Err`). `Ok` goes on with the Send, with the text it gives in place of the box's.
    fn new_message_command(&mut self, tx: &mut Tx) -> Result<Option<Doc>, ()> {
        let Some(n) = &self.new_msg else {
            return Ok(None);
        };
        let doc = richtext_edit::doc_from_edit(&n.text);
        let run = match slack_core::pane_command(&doc) {
            None => return Ok(None),
            Some(PaneCommand::Send(doc)) => return Ok(Some(doc)),
            Some(PaneCommand::Refuse(why)) => {
                self.command(Command::ShowToast { text: why });
                return Err(());
            }
            Some(PaneCommand::Open(open)) => Ok(open),
            Some(PaneCommand::Run) => Err(()),
        };
        // `/msg` leaves the pane, which would take its files along.
        let waits =
            (self.view.pending_files.get(NEW_MESSAGE_KEY)).is_some_and(|p| !p.files.is_empty());
        if run.is_err() && waits && slack_core::runs_beside_files(&doc) {
            let text = "Send or remove the files first.".into();
            self.command(Command::ShowToast { text });
            return Err(());
        }
        if let Some(n) = &mut self.new_msg {
            let focused = n.text.focused;
            n.text = richtext_edit::empty_edit();
            n.text.focused = focused;
        }
        match run {
            Ok(open) => self.open_from_slash(open, self.pane(Slot::Channel), tx),
            Err(()) => self.command(Command::RunPaneSlash(doc)),
        }
        Err(())
    }

    /// The text in the New message composer, `None` while the pane is closed.
    #[cfg(feature = "test-support")]
    pub fn new_message_text(&self) -> Option<&str> {
        self.new_msg.as_ref().map(|n| n.text.text.as_str())
    }

    /// The people chipped, for tests.
    #[cfg(feature = "test-support")]
    pub fn new_message_people(&self) -> Option<Vec<String>> {
        let n = self.new_msg.as_ref()?;
        Some(n.chips.iter().map(|c| c.id.clone()).collect())
    }
}

/// The pane, in place of the conversation; `None` while it is closed.
pub(super) fn pane(s: &State, t: &Theme) -> Option<El> {
    let n = s.new_msg.as_ref()?;
    let header = row()
        .key("new-message-header")
        .w_full()
        .h(VIEW_HEADER_H)
        .center_y()
        .pl(CHANNEL_TITLE_INSET)
        .gap(z(8.0))
        .children(super::list_over::button(s, t))
        .child(
            text(TITLE)
                .font(TextStyle::new(CHANNEL_TITLE_FONT, 700.0))
                .color(t.text_strong),
        );
    let chips = n.chips.iter().map(|c| chip(s, c, t));
    let field = text_input(&n.to, TextStyle::new(BODY_FONT, 400.0))
        .key(TO_KEY)
        .min_w(z(140.0))
        .grow(1.0)
        .color(t.text_body)
        .placeholder(
            if n.chips.is_empty() {
                "Search for a person"
            } else {
                ""
            },
            t.text_tertiary,
        )
        .no_focus_ring()
        .label("To")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.new_msg.as_mut().map(|n| &mut n.to)
        }))
        .on_focus_change(|s: &mut State, focused: bool, _: &mut Tx| {
            if focused {
                s.search.from = Return::To;
            }
        })
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods != Mods::NONE {
                return false;
            }
            match ev.key {
                Key::Down => s.field_move(true, tx),
                Key::Up => s.field_move(false, tx),
                Key::Escape => s.dismiss_new_message(),
                Key::Backspace if s.new_msg.as_ref().is_some_and(|n| n.to.text.is_empty()) => {
                    let last = s.new_msg.as_ref().and_then(|n| n.chips.last());
                    let id = last.map(|c| c.id.clone());
                    if let Some(id) = id {
                        s.remove_chip(&id, tx);
                    }
                }
                _ => return false,
            }
            true
        })
        .on_submit(|s: &mut State, tx: &mut Tx| s.field_enter(tx));
    let field = list_counts::counted(field, |s, _| s.field_changed());
    let to = row().w_full().px(INSET).py(ROW_PAD_Y).child(
        row()
            .key(BOX_KEY)
            .on_layout(|s: &mut State, r: [f32; 4]| {
                if let Some(n) = s.new_msg.as_mut() {
                    n.field_w = r[2];
                }
            })
            .w_full()
            .min_h(CHIP_H)
            .gap(z(8.0))
            .items_start()
            .focus_visible_within_ring(z(0.8), 0.0, t.focus_ring)
            .child(
                row().h(CHIP_H).center_y().child(
                    text("To:")
                        .font(TextStyle::new(BODY_FONT, 700.0))
                        .color(t.text_strong),
                ),
            )
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(z(6.0))
                    .flex_wrap()
                    .items_start()
                    .children(chips)
                    .child(row().h(CHIP_H).grow(1.0).center_y().child(field)),
            ),
    );
    let hint = (n.chips.is_empty() && n.to.text.is_empty()).then(|| {
        empty::top("new-message-hint")
            // Less air above it in a low pane, so both sentences show.
            .pt((s.card_bottom() - 470.0).clamp(z(8.0), z(56.0)))
            .gap(z(6.0))
            .child(empty::line(
                HINT_TITLE,
                TextStyle::new(CHANNEL_TITLE_FONT, 700.0),
                t.text_strong,
            ))
            .child(empty::line(
                HINT,
                TextStyle::new(BODY_FONT, 400.0),
                t.text_secondary,
            ))
    });
    let body = col()
        .key("pane")
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        .child(header)
        .child(el().w_full().h(CHROME_BORDER).fill(t.divider))
        .child(to)
        .child(el().w_full().h(1.0).fill(t.divider))
        .child(composer_room::top(
            col()
                .key("new-message-body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .children(hint),
            s.pane(Slot::Channel),
        ))
        .children(composer::new_message_view(s, t))
        .child(super::toast::slot(s, t, Some("composer")));
    Some(pending_files::drop_target(
        s,
        t,
        s.pane(Slot::Channel),
        body,
    ))
}

/// A picked person: name and a remove button.
fn chip(s: &State, c: &Chip, t: &Theme) -> El {
    let id = c.id.clone();
    // By id, so a change of the names setting shows at once.
    let name = s.view.pill_names.user(&c.id).unwrap_or(&c.name);
    row()
        .key(format!("new-chip-{}", c.id))
        .h(CHIP_H)
        .pl(z(2.0))
        .pr(z(4.0))
        .gap(z(6.0))
        .radius(CHIP_RADIUS)
        .fill(t.tile_bg)
        .center_y()
        .child(avatar::tile(
            s,
            c.avatar.as_ref(),
            initial(name),
            CHIP_AVATAR,
            CHIP_RADIUS,
            SECONDARY_FONT,
            (t.badge_text, t.badge_bg),
        ))
        .child(
            text(name.to_string())
                .font(TextStyle::new(BODY_FONT, 600.0))
                .color(t.text_strong),
        )
        .child(
            roomy(
                row()
                    .key(format!("new-chip-remove-{}", c.id))
                    .role("button")
                    .label(format!("Remove {name}"))
                    .help(format!("Remove {name}")),
                row()
                    .size(z(16.0), z(16.0))
                    .radius(z(8.0))
                    .center()
                    .child(icon(&icons::CLOSE_11, z(9.0)).color(t.text_secondary)),
                (z(4.0), z(4.0)),
                t.hover_pane,
                Some(move |s: &mut State, tx: &mut Tx| s.remove_chip(&id, tx)),
            )
            // A press leaves the focus in the field; Tab still comes here.
            .keyboard_focus_only(),
        )
}

/// The people under the To field, while a query has matches.
pub(super) fn dropdown(s: &State, t: &Theme) -> Option<El> {
    let rows = s.person_rows();
    if rows.is_empty() {
        return None;
    }
    let n = s.new_msg.as_ref()?;
    let selected = n.selected.min(rows.len() - 1);
    // As wide as the field, which is laid out in window points; the overlay is in zoomed ones.
    let width = s.new_msg.as_ref().map_or(0.0, |n| n.field_w) / s.zoom_factor();
    let surface = bounds::surface(col().key("new-message-dropdown"))
        .role("listbox")
        .label("People")
        .w(width)
        .padding(MENU_PAD)
        .radius(SEARCH_DROPDOWN_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .shadow(6.0, 18.0, t.modal_shadow);
    let list = col().w_full().children(
        rows.into_iter()
            .enumerate()
            .map(|(i, p)| person_row(s, p, (i == selected, n.to.focused), t)),
    );
    let surface = surface.child(bounds::scrolling(list));
    let placed = bounds::placed(Placement::BottomStart)
        .gap(4.0)
        .apply(surface, BOX_KEY);
    Some(appear_now(placed))
}

fn person_key(id: &str) -> String {
    format!("new-person-{id}")
}

fn person_row(s: &State, p: &PersonRow, (selected, field_focused): (bool, bool), t: &Theme) -> El {
    let tile = avatar::tile(
        s,
        p.avatar.as_ref(),
        initial(&p.name),
        AVATAR,
        z(4.0),
        SECONDARY_FONT,
        (t.badge_text, t.badge_bg),
    );
    let dot = avatar::Dot {
        place: avatar::Place::Pane,
        size: PRESENCE_DOT_LARGE,
        ring: 0.0,
        ring_color: t.popup_bg,
        away_ink: t.text_secondary,
    };
    let mut line = row()
        .key(person_key(&p.id))
        .role("option")
        .label(p.a11y_label())
        .w_full()
        .h(z(36.0))
        .px(MENU_ITEM_PAD_X)
        .gap(z(10.0))
        .radius(MENU_ITEM_RADIUS)
        .center_y()
        .child(
            avatar::with_presence(
                &format!("new-person-{}", p.id),
                tile,
                AVATAR,
                p.presence,
                dot,
                t,
            )
            .a11y_hidden(),
        )
        .child(
            fit::name(
                p.name.clone(),
                TextStyle::new(SIDEBAR_FONT, 700.0),
                t.text_strong,
            )
            .a11y_hidden(),
        );
    if !p.second_name.is_empty() {
        line = line.child(
            text(p.second_name.clone())
                .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                .color(t.text_tertiary)
                .truncate()
                .a11y_hidden(),
        );
    }
    let mut line = pick_list::active_option(line, selected, field_focused);
    if selected {
        line = line.fill(t.hover_pane);
    }
    let person = p.clone();
    // Not focusable: a press must not take the focus from the field.
    clickable(
        line,
        if selected {
            rune::Color::TRANSPARENT
        } else {
            t.hover_pane
        },
        Some(move |s: &mut State, tx: &mut Tx| s.add_chip(&person, tx)),
    )
    .focusable(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use slack_core::SearchTab;

    /// A later page arrives by itself while the pane covers the results.
    #[test]
    fn only_a_first_search_page_replaces_the_pane() {
        let search = |page| Command::Search {
            query: "x".into(),
            tab: SearchTab::Messages,
            page,
        };
        assert!(replaces_pane(&search(1)));
        assert!(!replaces_pane(&search(2)));
    }
}
