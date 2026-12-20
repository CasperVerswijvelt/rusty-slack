//! The people picker of the details Members tab ("Add people"): a field that takes people as
//! pills, a dropdown of the people core found (`Command::AddPeopleSearch`, members marked), and Add, which invites
//! them (`Command::Invite`) and closes. It stacks on the details modal, shows at once and fades
//! out over `Motion::SHORT`, like every modal.

use super::{State, avatar, clickable::clickable, icons, modal, switcher::appear_now, theme::*};
use rune::{
    El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, edit_access_opt, el, icon, row, spacer,
    text, text_input,
};
use slack_core::{ADD_PEOPLE_LIMIT, AddPersonRow, Command, MediaKey, PersonRow, initial};

/// Key of the field: focused on open.
pub(super) const FIELD_KEY: &str = "add-people-field";
const ADD_KEY: &str = "add-people-add";

/// Pixels at 100%, as the forward modal.
const MODAL_WIDTH: f32 = 520.0;
const FIELD_MIN_H: f32 = 44.0;
const FIELD_RADIUS: f32 = 8.0;
const FIELD_INSET: f32 = 12.0;
const CHIP_H: f32 = 28.0;
const CHIP_AVATAR: f32 = 20.0;
const ROW_H: f32 = 40.0;
const ROW_AVATAR: f32 = 28.0;
const TEXT_SIZE: f32 = 15.0;
/// The height of a full dropdown, kept free under the field.
const DROPDOWN_ROOM: f32 = ROW_H * ADD_PEOPLE_LIMIT as f32 + 2.0 * MENU_PAD;

struct Chip {
    id: String,
    name: String,
    avatar: Option<MediaKey>,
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
        self.add_people = Some(AddPeople {
            conversation,
            title,
            query: TextEdit::default(),
            chips: Vec::new(),
            selected: 0,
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

    /// The people the dropdown lists, as core found them for the typed text.
    fn add_people_rows(&self) -> &[AddPersonRow] {
        match self.add_people.as_ref() {
            Some(a) if !a.query.text.trim().is_empty() => &self.view.add_people,
            _ => &[],
        }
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

    fn add_people_query_changed(&mut self) {
        self.add_people_search();
    }

    fn add_people_move(&mut self, down: bool) -> bool {
        let rows = self.add_people_rows();
        let count = rows.len();
        let free: Vec<bool> = rows.iter().map(|r| !r.already_member).collect();
        if let (Some(a), true) = (&mut self.add_people, free.contains(&true)) {
            // Members are skipped.
            let mut at = a.selected.min(count - 1);
            loop {
                at = if down {
                    (at + 1) % count
                } else {
                    (at + count - 1) % count
                };
                if free[at] {
                    break;
                }
            }
            a.selected = at;
        }
        true
    }

    /// Makes a pill of `person` and empties the field.
    fn add_people_pick(&mut self, person: &PersonRow) {
        let Some(a) = &mut self.add_people else {
            return;
        };
        if a.chips.iter().any(|c| c.id == person.id) {
            return;
        }
        a.chips.push(Chip {
            id: person.id.clone(),
            name: person.name.clone(),
            avatar: person.avatar.clone(),
        });
        a.query.clear();
        self.add_people_search();
    }

    fn add_people_unpick(&mut self, id: &str) {
        if let Some(a) = &mut self.add_people {
            a.chips.retain(|c| c.id != id);
        }
        self.add_people_search();
    }

    /// Enter: picks the highlighted person, else (an empty field) adds the pills.
    fn add_people_enter(&mut self) {
        let rows = self.add_people_rows();
        let at = self.add_people.as_ref().map_or(0, |a| a.selected);
        let pick = rows
            .get(at.min(rows.len().saturating_sub(1)))
            .filter(|r| !r.already_member)
            .map(|r| r.person.clone());
        match pick {
            Some(p) => self.add_people_pick(&p),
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
        let Some(a) = self.add_people.as_ref().filter(|a| !a.chips.is_empty()) else {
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

/// The modal and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let a = s.add_people.as_ref()?;
    let title = format!("Add people to {}", a.title);
    let header = row()
        .w_full()
        .center_y()
        .child(
            text(title.clone())
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer());
    let input = text_input(&a.query, TextStyle::new(TEXT_SIZE, 400.0))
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
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.add_people.as_mut().map(|a| &mut a.query)
        }))
        .on_input_change(|s: &mut State, _: &mut Tx| s.add_people_query_changed())
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.mods != Mods::NONE {
                return false;
            }
            match ev.key {
                Key::Down => s.add_people_move(true),
                Key::Up => s.add_people_move(false),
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
                        s.add_people_unpick(&id);
                    }
                    true
                }
                _ => false,
            }
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.add_people_enter());
    let field_box = row()
        .key("add-people-box")
        .w_full()
        .min_h(FIELD_MIN_H)
        .px(FIELD_INSET)
        .py(8.0)
        .gap(6.0)
        .radius(FIELD_RADIUS)
        .border(z(0.8), t.composer_border)
        .items_center()
        .flex_wrap()
        .focus_within_ring(z(0.8), 0.0, t.accent_blue)
        .children(a.chips.iter().map(|c| chip(s, c, t)))
        .child(input);
    // The dropdown hangs under the box, over what follows.
    let field = col()
        .w_full()
        .child(field_box)
        .children(dropdown(s, t).map(|d| {
            d.raise()
                .pin(Some(0.0), Some(FIELD_MIN_H + 4.0), Some(0.0), None)
        }));
    let add = (!a.chips.is_empty()).then_some(|s: &mut State, _: &mut Tx| s.add_people_submit());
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
    let surface = col()
        .key("add-people-modal")
        .role("dialog")
        .label(title)
        .w(MODAL_WIDTH)
        .radius(MODAL_RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring)
        .shadow(18.0, 48.0, t.modal_shadow)
        .px(MODAL_PAD_X)
        .pt(MODAL_TITLE_TOP)
        .pb(MODAL_FOOTER_PAD_Y)
        .gap(z(12.0))
        .child(header)
        .child(field)
        // Room for the dropdown, so the footer stays visible.
        .child(el().h(DROPDOWN_ROOM))
        .child(footer)
        // Esc and a press outside cancel.
        .modal(true, |s: &mut State| s.close_add_people());
    Some(appear_now(
        col()
            .key("add-people-scrim")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(t.scrim)
            .child(surface),
    ))
}

/// A picked person: picture, name and a remove button.
fn chip(s: &State, c: &Chip, t: &Theme) -> El {
    let id = c.id.clone();
    row()
        .key(format!("add-people-chip-{}", c.id))
        .h(CHIP_H)
        .pl(2.0)
        .pr(6.0)
        .gap(6.0)
        .radius(4.0)
        .fill(t.tile_bg)
        .center_y()
        .child(avatar::tile(
            s,
            c.avatar.as_ref(),
            initial(&c.name),
            CHIP_AVATAR,
            4.0,
            SECONDARY_FONT,
            (t.badge_text, t.badge_bg),
        ))
        .child(
            text(c.name.clone())
                .font(TextStyle::new(TEXT_SIZE, 600.0))
                .color(t.text_strong),
        )
        .child(
            clickable(
                row()
                    .key(format!("add-people-chip-remove-{}", c.id))
                    .role("button")
                    .label(format!("Remove {}", c.name))
                    .size(16.0, 16.0)
                    .radius(8.0)
                    .center()
                    .child(icon(&icons::CLOSE, 9.0).color(t.text_secondary)),
                t.hover_pane,
                Some(move |s: &mut State| s.add_people_unpick(&id)),
            )
            // The field keeps the focus.
            .focusable(false),
        )
}

/// The matches under the field.
fn dropdown(s: &State, t: &Theme) -> Option<El> {
    let rows = s.add_people_rows();
    if rows.is_empty() {
        return None;
    }
    let selected = s
        .add_people
        .as_ref()
        .map_or(0, |a| a.selected.min(rows.len() - 1));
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
        let mut line = row()
            .key(format!("add-people-person-{}", p.id))
            .role("option")
            .label(p.name.clone())
            .w_full()
            .h(ROW_H)
            .px(MENU_ITEM_PAD_X)
            .gap(z(10.0))
            .radius(MENU_ITEM_RADIUS)
            .center_y()
            .child(avatar::tile(
                s,
                p.avatar.as_ref(),
                initial(&p.name),
                ROW_AVATAR,
                4.0,
                SECONDARY_FONT,
                (t.badge_text, t.badge_bg),
            ))
            .child(
                text(p.name.clone())
                    .font(TextStyle::new(TEXT_SIZE, 700.0))
                    .color(t.text_strong)
                    .truncate(),
            );
        if !p.real_name.is_empty() && p.real_name != p.name {
            line = line.child(
                text(p.real_name.clone())
                    .font(TextStyle::new(TEXT_SIZE, 400.0))
                    .color(t.text_tertiary)
                    .truncate(),
            );
        }
        if r.already_member {
            line = line.child(spacer()).child(
                text("Already in this channel")
                    .font(TextStyle::new(TEXT_SIZE, 400.0))
                    .color(t.text_tertiary),
            );
        }
        let current = i == selected && !r.already_member;
        if current {
            line = line.fill(t.hover_pane);
        }
        let hover = if current {
            rune::Color::TRANSPARENT
        } else {
            t.hover_pane
        };
        // A member has no action: it renders disabled.
        let action = (!r.already_member).then(|| {
            let person = p.clone();
            move |s: &mut State| s.add_people_pick(&person)
        });
        // Not focusable: a press must not take the focus from the field.
        surface = surface.child(clickable(line, hover, action).focusable(false));
    }
    Some(appear_now(surface))
}
