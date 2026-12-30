//! The people picker of the details Members tab ("Add people"): a field that takes people as
//! pills, a dropdown of the people core found (`Command::AddPeopleSearch`, members marked), and Add, which invites
//! them (`Command::Invite`) and closes. It stacks on the details modal, shows at once and fades
//! out over `Motion::SHORT`, like every modal.

use super::announce::say;
use super::pick_list::{self, CHIP_AVATAR, ROW_AVATAR, ROW_H, TEXT_SIZE};
use super::{State, avatar, bounds, icons, list_counts, modal, switcher::appear_now, theme::*};
use rune::{
    ClipboardContent, El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, edit_access_opt, el,
    row, spacer, text, text_input,
};
use slack_core::{
    ADD_PEOPLE_LIMIT, AddMany, AddPersonRow, Command, FormKey, FormText, ManyFrom, MediaKey,
    PersonRow, initial, list_paste, list_rest, list_text,
};
use slack_core::{person_label, recipient_said};

/// Key of the field: focused on open.
pub(super) const FIELD_KEY: &str = "add-people-field";
const ADD_KEY: &str = "add-people-add";

/// Pixels at 100%, as the forward modal.
const MODAL_WIDTH: f32 = 520.0;
const FIELD_RADIUS: f32 = 8.0;
const FIELD_INSET: f32 = 12.0;
/// The dropdown's space under the field.
const DROPDOWN_DROP: f32 = 4.0;
/// The dialog's gap.
const GAP: f32 = z(12.0);
/// The height of a full dropdown, kept free under the field.
const DROPDOWN_ROOM: f32 = ROW_H * ADD_PEOPLE_LIMIT as f32 + 2.0 * MENU_PAD;

struct Chip {
    id: String,
    name: String,
    avatar: Option<MediaKey>,
}

impl Chip {
    fn of(p: &PersonRow) -> Self {
        Self {
            id: p.id.clone(),
            name: p.name.clone(),
            avatar: p.avatar.clone(),
        }
    }
}

/// The open picker.
pub(super) struct AddPeople {
    conversation: String,
    /// "#random": the title.
    title: String,
    query: TextEdit,
    chips: Vec<Chip>,
    /// The highlighted row of the dropdown.
    selected: usize,
    /// The list or group being looked up: its number and the field's text then.
    waiting: Option<(u64, String)>,
    /// More was pasted or entered during that lookup: it is looked up next.
    again: bool,
    /// What the last one left out.
    line: String,
    /// The height the dropdown's room got: less than `DROPDOWN_ROOM` in a low window.
    room: f32,
}

impl State {
    /// "Add people": opens the picker for the open details' channel. Nothing opens over another
    /// stacked modal.
    pub(super) fn open_add_people(&mut self, tx: &mut Tx) {
        let Some((conversation, title)) = self
            .view
            .details
            .as_ref()
            .filter(|d| d.can_invite)
            .map(|d| (d.conversation.clone(), d.title.clone()))
        else {
            return;
        };
        if self.begin_stacked_modal().is_none() {
            return;
        }
        let chips = match self.take_refused(FormKey::People(conversation.clone())) {
            Some(FormText::People(people)) => people.into_iter().map(|p| Chip::of(&p)).collect(),
            _ => Vec::new(),
        };
        self.add_people = Some(AddPeople {
            conversation,
            title,
            query: TextEdit::default(),
            chips,
            selected: 0,
            waiting: None,
            again: false,
            line: String::new(),
            room: 0.0,
        });
        tx.focus(FIELD_KEY, true);
    }

    pub(super) fn close_add_people(&mut self) {
        if self.add_people.take().is_some() {
            self.command(Command::AddPeopleSearch {
                conversation: String::new(),
                query: String::new(),
                picked: Vec::new(),
            });
        }
    }

    /// Ends the lookup under way and keeps the picker.
    pub(super) fn stop_add_people_lookup(&mut self) {
        let Some(a) = &mut self.add_people else {
            return;
        };
        if a.waiting.take().is_some() {
            a.again = false;
            a.line.clear();
            self.command(Command::AddPeopleSearch {
                conversation: String::new(),
                query: String::new(),
                picked: Vec::new(),
            });
        }
    }

    /// The people the dropdown lists, as core found them for the typed text.
    fn add_people_rows(&self) -> &[AddPersonRow] {
        match self.add_people.as_ref() {
            Some(a) if !a.query.text.trim().is_empty() => &self.view.add_people,
            _ => &[],
        }
    }

    pub(super) fn add_people_listed(&self) -> Option<(usize, bool)> {
        let a = self.add_people.as_ref()?;
        (a.query.focused && !a.query.text.trim().is_empty()).then(|| {
            let pending = self.view.add_people_for != a.query.text;
            (self.add_people_rows().len(), pending)
        })
    }

    /// Asks core for the matches of the typed text.
    fn add_people_search(&mut self) {
        let Some(a) = &mut self.add_people else {
            return;
        };
        a.selected = 0;
        let cmd = Command::AddPeopleSearch {
            conversation: a.conversation.clone(),
            query: a.query.text.clone(),
            picked: a.chips.iter().map(|c| c.id.clone()).collect(),
        };
        self.command(cmd);
    }

    /// A paste into the field: a list is looked up, other text goes in as ever.
    fn add_people_paste(&mut self, pasted: &str, tx: &mut Tx) -> bool {
        let Some(a) = &mut self.add_people else {
            return false;
        };
        let at = (a.query.anchor, a.query.focus);
        let Some(text) = list_paste(&a.query.text, at, pasted) else {
            return false;
        };
        put(&mut a.query, text.clone());
        self.add_people_list(text, tx);
        true
    }

    /// Looks `text`, the field's, up; after the lookup under way, if there is one.
    fn add_people_list(&mut self, text: String, tx: &mut Tx) {
        match &mut self.add_people {
            Some(a) if a.waiting.is_some() => {
                a.again |= a.waiting.as_ref().is_some_and(|w| w.1 != text);
                self.add_people_search();
            }
            _ => self.add_people_many(ManyFrom::List(text), tx),
        }
    }

    /// Asks core who a list or group stands for.
    fn add_people_many(&mut self, from: ManyFrom, tx: &mut Tx) {
        self.add_people_seq += 1;
        let seq = self.add_people_seq;
        let Some(a) = &mut self.add_people else {
            return;
        };
        a.waiting = Some((seq, a.query.text.clone()));
        a.line = "Looking up\u{2026}".into();
        say(a.line.clone(), tx);
        let ask = AddMany {
            conversation: a.conversation.clone(),
            from,
            picked: a.chips.iter().map(|c| c.id.clone()).collect(),
            seq,
        };
        self.command(Command::AddPeopleMany(ask));
        self.add_people_search();
    }

    /// Core answered the list or group this picker waits for: its people become pills.
    pub(super) fn add_people_taken(&mut self, tx: &mut Tx) {
        let Some(found) = self.view.add_people_many.clone() else {
            return;
        };
        let Some(a) = &mut self.add_people else {
            return;
        };
        let Some((_, sent)) = a.waiting.take_if(|w| w.0 == found.seq) else {
            return;
        };
        for p in &found.added {
            if !a.chips.iter().any(|c| c.id == p.id) {
                a.chips.push(Chip::of(p));
            }
        }
        let again = std::mem::take(&mut a.again);
        if again {
            let text = list_rest(&sent, &found.rest, &a.query.text);
            put(&mut a.query, text);
        } else if a.query.text == sent {
            // Text changed since stays as it is.
            put(&mut a.query, found.rest.clone());
        }
        let next = (again && !a.query.text.is_empty()).then(|| a.query.text.clone());
        a.line.clone_from(&found.line);
        let count = found.added.len();
        let added = if count == 1 { "person" } else { "people" };
        say(format!("{count} {added} picked. {}", a.line), tx);
        match next {
            Some(text) => self.add_people_many(ManyFrom::List(text), tx),
            None => self.add_people_search(),
        }
    }

    fn add_people_move(&mut self, down: bool) -> bool {
        let at = self.add_people.as_ref().map_or(0, |a| a.selected);
        let next = AddPersonRow::step(self.add_people_rows(), at, down);
        if let (Some(a), Some(next)) = (&mut self.add_people, next) {
            a.selected = next;
        }
        true
    }

    /// The highlighted match stays in view in a dropdown that scrolls.
    fn add_people_reveal(&self, tx: &mut Tx) {
        let selected = self.add_people.as_ref().map_or(0, |a| a.selected);
        if let Some(r) = self.add_people_rows().get(selected) {
            tx.scroll_into_view(format!("add-people-person-{}", r.person.id));
        }
    }

    /// Makes a pill of `person` and empties the field.
    fn add_people_pick(&mut self, row: &AddPersonRow, tx: &mut Tx) {
        let person = &row.person;
        if row.group {
            // One lookup at a time: its row is disabled meanwhile.
            if self
                .add_people
                .as_ref()
                .is_some_and(|a| a.waiting.is_some())
            {
                return;
            }
            if let Some(a) = &mut self.add_people {
                a.query.clear();
            }
            return self.add_people_many(ManyFrom::Group(person.id.clone()), tx);
        }
        let Some(a) = &mut self.add_people else {
            return;
        };
        if a.chips.iter().any(|c| c.id == person.id) {
            return;
        }
        a.chips.push(Chip::of(person));
        a.query.clear();
        say(recipient_said(&person.name, true), tx);
        self.add_people_search();
    }

    fn add_people_unpick(&mut self, id: &str, tx: &mut Tx) {
        if let Some(a) = &mut self.add_people
            && let Some(at) = a.chips.iter().position(|c| c.id == id)
        {
            say(recipient_said(&a.chips.remove(at).name, false), tx);
        }
        self.add_people_search();
    }

    /// Enter: picks the highlighted person, else (an empty field) adds the pills.
    fn add_people_enter(&mut self, tx: &mut Tx) {
        let typed = self.add_people.as_ref().map(|a| a.query.text.clone());
        if let Some(t) = typed.filter(|t| list_text(t).is_some()) {
            return self.add_people_list(t, tx);
        }
        let at = self.add_people.as_ref().map_or(0, |a| a.selected);
        let pick = AddPersonRow::pick_at(self.add_people_rows(), at).cloned();
        match pick {
            Some(p) => self.add_people_pick(&p, tx),
            None if self
                .add_people
                .as_ref()
                .is_some_and(|a| a.query.text.trim().is_empty()) =>
            {
                self.add_people_submit()
            }
            None => {}
        }
    }

    /// Add: invites the pills and closes. Nothing without a pill.
    fn add_people_submit(&mut self) {
        let ready = |a: &&AddPeople| !a.chips.is_empty() && a.waiting.is_none();
        let Some(a) = self.add_people.as_ref().filter(ready) else {
            return;
        };
        let cmd = Command::Invite {
            conversation: a.conversation.clone(),
            users: a.chips.iter().map(|c| c.id.clone()).collect(),
        };
        self.command(cmd);
        self.close_add_people();
    }

    /// The people pilled, for tests.
    #[cfg(feature = "test-support")]
    pub fn add_people_picked(&self) -> Option<Vec<String>> {
        let a = self.add_people.as_ref()?;
        Some(a.chips.iter().map(|c| c.id.clone()).collect())
    }
}

/// Replaces the field's text; a new editor alone would lose its focus.
fn put(query: &mut TextEdit, text: String) {
    let focused = query.focused;
    *query = TextEdit::new(text);
    query.focused = focused;
}

/// The modal and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let a = s.add_people.as_ref()?;
    let title = format!("Add people to {}", a.title);
    let header = row()
        .w_full()
        .center_y()
        .child(
            text(title.clone())
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(modal::glyph_button(
            "add-people-close",
            "Close",
            &icons::CLOSE_16,
            t,
            State::close_add_people,
        ));
    let input = text_input(&a.query, TextStyle::new(MODAL_FIELD_FONT, 400.0))
        .key(FIELD_KEY)
        .min_w(140.0)
        .grow(1.0)
        .color(t.text_body)
        .placeholder(
            if a.chips.is_empty() {
                "Search for a person"
            } else {
                ""
            },
            t.text_tertiary,
        )
        .no_focus_ring()
        .label("Add people")
        .on_input_paste(|s: &mut State, c: &ClipboardContent, tx: &mut Tx| {
            s.add_people_paste(c.text(), tx)
        })
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.add_people.as_mut().map(|a| &mut a.query)
        }))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods != Mods::NONE {
                return false;
            }
            match ev.key {
                Key::Down | Key::Up => {
                    s.add_people_move(ev.key == Key::Down);
                    s.add_people_reveal(tx);
                    true
                }
                Key::Escape => {
                    s.close_add_people();
                    true
                }
                Key::Backspace
                    if s.add_people
                        .as_ref()
                        .is_some_and(|a| a.query.text.is_empty()) =>
                {
                    let last = s
                        .add_people
                        .as_ref()
                        .and_then(|a| a.chips.last())
                        .map(|c| c.id.clone());
                    if let Some(id) = last {
                        s.add_people_unpick(&id, tx);
                    }
                    true
                }
                _ => false,
            }
        })
        .on_submit(|s: &mut State, tx: &mut Tx| s.add_people_enter(tx));
    let input = list_counts::counted(input, |s, _| {
        if let Some(a) = &mut s.add_people
            && a.waiting.is_none()
        {
            a.line.clear();
        }
        s.add_people_search();
    });
    let field_box = row()
        .key("add-people-box")
        .w_full()
        .min_h(MODAL_FIELD_H)
        .px(FIELD_INSET)
        .py(8.0)
        .gap(6.0)
        .radius(FIELD_RADIUS)
        .border(z(0.8), t.composer_border)
        .items_center()
        .flex_wrap()
        .focus_within_ring(z(0.8), 0.0, t.focus_ring)
        .children(a.chips.iter().map(|c| chip(s, c, t)))
        .child(input);
    // The dropdown hangs under the box, over what follows.
    let field = col()
        .w_full()
        .child(field_box)
        .children(dropdown(s, t).map(|d| {
            d.raise().pin(
                Some(0.0),
                Some(MODAL_FIELD_H + DROPDOWN_DROP),
                Some(0.0),
                None,
            )
        }));
    // What a pasted list or a group left out.
    let note = (!a.line.is_empty()).then(|| {
        text(a.line.clone())
            .key("add-people-line")
            .role("status")
            .font(TextStyle::new(TEXT_SIZE, 400.0))
            .color(t.text_secondary)
            .wrap()
    });
    // Not while a lookup is out: its people would be left behind.
    let ready = !a.chips.is_empty() && a.waiting.is_none();
    let add = ready.then_some(|s: &mut State, _: &mut Tx| s.add_people_submit());
    let footer = row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .child(spacer())
        .child(modal::button(
            "add-people-cancel",
            "Cancel",
            modal::Kind::Outline,
            modal::MEDIUM,
            t,
            |s: &mut State, _: &mut Tx| s.close_add_people(),
        ))
        .child(modal::button_opt(
            ADD_KEY,
            "Add",
            modal::Kind::Primary,
            modal::MEDIUM,
            t,
            add,
        ));
    // The room for the dropdown, so the footer stays visible. It gives way in a low window.
    let room = el()
        .key("add-people-room")
        .h(DROPDOWN_ROOM)
        .shrink()
        .min_h(0.0)
        .on_layout(|s: &mut State, r: [f32; 4]| {
            if let Some(a) = &mut s.add_people {
                a.room = r[3];
            }
        });
    Some(modal::scrim_pinned(
        modal::Frame {
            key: "add-people-modal".into(),
            scrim_key: "add-people-scrim".into(),
            role: "dialog",
            label: title,
            w: MODAL_WIDTH,
            gap: GAP,
            shadow: true,
        },
        t,
        [Some(header), note, Some(field), Some(room), Some(footer)]
            .into_iter()
            .flatten(),
        |s| s.close_add_people(),
    ))
}

/// A picked person: picture, name and a remove button.
fn chip(s: &State, c: &Chip, t: &Theme) -> El {
    let id = c.id.clone();
    // By id, so a change of the names setting shows at once.
    let name = s.view.pill_names.user(&c.id).unwrap_or(&c.name);
    let lead = avatar::tile(
        s,
        c.avatar.as_ref(),
        initial(name),
        CHIP_AVATAR,
        4.0,
        SECONDARY_FONT,
        (t.badge_text, t.badge_bg),
    );
    pick_list::chip(
        format!("add-people-chip-{}", c.id),
        format!("add-people-chip-remove-{}", c.id),
        name,
        Some(lead),
        pick_list::plain,
        move |s: &mut State, tx: &mut Tx| s.add_people_unpick(&id, tx),
        t,
    )
}

/// The matches under the field.
fn dropdown(s: &State, t: &Theme) -> Option<El> {
    let rows = s.add_people_rows();
    if rows.is_empty() {
        return None;
    }
    let a = s.add_people.as_ref()?;
    let selected = a.selected.min(rows.len() - 1);
    let mut list = col().w_full();
    let mut surface = col()
        .key("add-people-dropdown")
        .role("listbox")
        .label("People")
        .w_full()
        .padding(MENU_PAD)
        .radius(SEARCH_DROPDOWN_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .shadow(6.0, 18.0, t.modal_shadow);
    for (i, r) in rows.iter().enumerate() {
        let p = &r.person;
        let mut line = pick_list::row_line(format!("add-people-person-{}", p.id))
            .label(person_label(&p.name, &p.second_name, "", r.already_member))
            .child(
                avatar::tile(
                    s,
                    p.avatar.as_ref(),
                    initial(p.name.trim_start_matches(if r.group { '@' } else { ' ' })),
                    ROW_AVATAR,
                    4.0,
                    SECONDARY_FONT,
                    (t.badge_text, t.badge_bg),
                )
                .a11y_hidden(),
            )
            .child(
                text(p.name.clone())
                    .font(TextStyle::new(TEXT_SIZE, 700.0))
                    .color(t.text_strong)
                    .truncate(),
            );
        if !p.second_name.is_empty() {
            line = line.child(
                text(p.second_name.clone())
                    .font(TextStyle::new(TEXT_SIZE, 400.0))
                    .color(t.text_tertiary)
                    .truncate()
                    .a11y_hidden(),
            );
        }
        if r.already_member {
            line = line.child(spacer()).child(
                text("Already in this channel")
                    .a11y_hidden()
                    .font(TextStyle::new(TEXT_SIZE, 400.0))
                    .color(t.text_tertiary),
            );
        }
        let current = i == selected && !r.already_member;
        // A member has no action, nor a group during a lookup: they render disabled.
        let busy = r.group && a.waiting.is_some();
        let action = (!r.already_member && !busy).then(|| {
            let row = r.clone();
            move |s: &mut State, tx: &mut Tx| s.add_people_pick(&row, tx)
        });
        list = list.child(pick_list::option(line, current, a.query.focused, action, t));
    }
    // With less room than it needs, it ends above the buttons and scrolls.
    if a.room > 0.0 && a.room < DROPDOWN_ROOM - 0.5 {
        surface = surface.max_h((a.room + GAP - DROPDOWN_DROP).max(ROW_H + 2.0 * MENU_PAD));
    }
    Some(appear_now(surface.child(bounds::scrolling(list))))
}
