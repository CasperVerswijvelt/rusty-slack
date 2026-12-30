//! The Files view's controls: the search field, the Type and From filters with their menu and
//! picker, "Clear filters", and the next page. What is listed is `slack_core`.

use super::{files::NEAR_END, side_controls::field_box};
use crate::ui::{
    State, avatar,
    filter_chips::{self, Chip},
    list_counts,
    menu::{Anchor, Item, Menu},
    tabs,
    theme::*,
};
use rune::{
    El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, edit_access_opt, row, text, text_input,
};
use rune_kit::Placement;
use slack_core::{Command, FileKind, FilesCommand, FilesFilter, FilesTab, PersonOption, ViewKind};
use std::sync::Arc;

pub(in crate::ui) const FIELD_KEY: &str = "files-find";
const PICK_FIELD_KEY: &str = "files-pick-field";
const TYPE_KEY: &str = "files-chip-type";
const PERSON_KEY: &str = "files-chip-person";
const TYPE_MENU: &str = "files-type-menu";

/// What the Files view keeps, per workspace. Not saved.
pub(in crate::ui) struct FilesUi {
    /// The filters as chosen: ahead of core's by a commit.
    filter: FilesFilter,
    field: TextEdit,
    picker: Option<Pick>,
    /// The end of the rows the list last reported in sight.
    pub(super) seen_end: usize,
}

/// The open person picker.
struct Pick {
    field: TextEdit,
    /// The row the arrows are on.
    sel: usize,
}

impl Default for FilesUi {
    fn default() -> Self {
        let mut field = TextEdit::default();
        field.set_single_line(true);
        FilesUi {
            filter: FilesFilter::default(),
            field,
            picker: None,
            seen_end: 0,
        }
    }
}

impl FilesUi {
    pub(in crate::ui) fn close_picker(&mut self) {
        self.picker = None;
    }

    /// Another view: its list mounts afresh.
    pub(super) fn view_changed(&mut self) {
        self.close_picker();
        self.seen_end = 0;
    }
}

impl State {
    pub(in crate::ui) fn files_picker_open(&self) -> bool {
        self.files_ui.picker.is_some()
            && self.view_kind() == Some(ViewKind::Files)
            && self.view.search.is_none()
    }

    /// The Files search field has the keys and text for Esc to clear.
    pub(in crate::ui) fn files_text_to_clear(&self) -> bool {
        let field = &self.files_ui.field;
        field.focused && !field.text.is_empty() && self.view_kind() == Some(ViewKind::Files)
    }

    /// Sends the chosen filters; the list starts at its top again.
    fn files_send(&mut self, now: bool, tx: &mut Tx) {
        tx.scroll_to_y("view-list", 0.0);
        let filter = self.files_ui.filter.clone();
        let cmd = if now {
            FilesCommand::FilterNow(filter)
        } else {
            FilesCommand::Filter(filter)
        };
        self.command(Command::Files(cmd));
    }

    fn files_typed(&mut self, tx: &mut Tx) {
        let text = self.files_ui.field.text.clone();
        if text != self.files_ui.filter.text {
            self.files_ui.filter.text = text;
            self.files_send(false, tx);
        }
    }

    /// Empties the search field; false when it was empty.
    pub(super) fn files_clear_text(&mut self, tx: &mut Tx) -> bool {
        if self.files_ui.field.text.is_empty() {
            return false;
        }
        self.files_ui.field.clear();
        self.files_typed(tx);
        true
    }

    /// Shows the other list, from its top.
    fn show_files_tab(&mut self, tab: FilesTab, tx: &mut Tx) {
        self.files_ui.view_changed();
        tx.scroll_to_y("view-list", 0.0);
        self.command(Command::Files(FilesCommand::Tab(tab)));
    }

    pub(super) fn files_clear_filters(&mut self, tx: &mut Tx) {
        self.files_ui.field.clear();
        self.files_ui.filter = FilesFilter::default();
        self.files_send(false, tx);
    }

    fn files_set_kind(&mut self, kind: Option<FileKind>, tx: &mut Tx) {
        self.files_ui.filter.kind = kind;
        self.files_send(false, tx);
    }

    fn files_set_person(&mut self, person: Option<String>, tx: &mut Tx) {
        self.files_ui.close_picker();
        self.files_ui.filter.person = person;
        self.files_send(false, tx);
    }

    fn open_type_menu(&mut self) {
        self.files_ui.close_picker();
        let bar = &self.view.files_bar;
        let on = self.files_ui.filter.kind;
        let items = bar
            .kinds
            .iter()
            .map(|&(kind, label)| {
                let slug = label.to_lowercase().replace(' ', "-");
                Item::new(format!("files-type-{slug}"), label)
                    .checked(on == Some(kind))
                    .on(move |s: &mut State, tx: &mut Tx| s.files_set_kind(Some(kind), tx))
            })
            .collect();
        self.open_menu(Menu::new(
            TYPE_MENU,
            Anchor::Element {
                key: TYPE_KEY.to_string(),
                placement: Placement::BottomStart,
                gap: MENU_GAP,
            },
            items,
        ));
    }

    fn open_files_people(&mut self, tx: &mut Tx) {
        self.menu = None;
        let mut field = TextEdit::default();
        field.set_single_line(true);
        self.files_ui.picker = Some(Pick { field, sel: 0 });
        self.command(Command::Files(FilesCommand::People {
            text: String::new(),
        }));
        tx.focus(PICK_FIELD_KEY, true);
    }

    /// The people listed. `typed`: only the answer to the text in the box, which Return picks
    /// from.
    fn files_people(&self, typed: bool) -> Arc<Vec<PersonOption>> {
        let text = self.files_ui.picker.as_ref().map(|p| &p.field.text);
        (self.view.files_bar.people.as_ref())
            .filter(|p| !typed || Some(&p.text) == text)
            .map_or_else(Arc::default, |p| p.options.clone())
    }

    pub(in crate::ui) fn files_pick_listed(&self) -> Option<(usize, bool)> {
        let pick = self.files_ui.picker.as_ref()?;
        (pick.field.focused && self.files_picker_open()).then(|| {
            let pending = !self.files_people_answered(&pick.field.text);
            (self.files_people(false).len(), pending)
        })
    }

    fn files_people_answered(&self, text: &str) -> bool {
        (self.view.files_bar.people.as_ref()).is_some_and(|p| p.text == text)
    }

    fn files_pick_typed(&mut self) {
        let Some(pick) = &mut self.files_ui.picker else {
            return;
        };
        pick.sel = 0;
        let text = pick.field.text.clone();
        self.command(Command::Files(FilesCommand::People { text }));
    }

    fn files_pick_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.mods != Mods::NONE {
            return false;
        }
        let people = self.files_people(false);
        match ev.key {
            Key::Escape => self.files_ui.close_picker(),
            Key::Up | Key::Down => {
                if let Some(pick) = &mut self.files_ui.picker
                    && !people.is_empty()
                {
                    pick.sel = filter_chips::step(pick.sel, people.len(), ev.key == Key::Down);
                    if let Some(o) = people.get(pick.sel) {
                        tx.scroll_into_view(option_key(&o.id));
                    }
                }
            }
            _ => return false,
        }
        true
    }

    fn files_pick_enter(&mut self, tx: &mut Tx) {
        let Some(sel) = self.files_ui.picker.as_ref().map(|p| p.sel) else {
            return;
        };
        if let Some(o) = self.files_people(true).get(sel) {
            self.files_set_person(Some(o.id.clone()), tx);
        }
    }

    /// Asks for the next page when the end of the rows is near, or none came yet and there is
    /// more. A failed page waits for Retry. Core drops a second ask while one runs.
    pub(in crate::ui) fn files_page_if_needed(&mut self) {
        if self.taking_hidden || self.view_kind() != Some(ViewKind::Files) {
            return;
        }
        let bar = &self.view.files_bar;
        if !bar.has_more || bar.loading || bar.loading_more || bar.more_error.is_some() {
            return;
        }
        let rows = self.view.view.as_ref().and_then(|d| d.files());
        // A recently viewed file may cost a call: the next are asked at the end only.
        let near = match bar.tab {
            FilesTab::Recent => 1,
            FilesTab::All => NEAR_END,
        };
        if self.files_ui.seen_end + near >= rows.map_or(0, |r| r.len()) {
            self.command(Command::Files(FilesCommand::LoadMore));
        }
    }
}

fn option_key(id: &str) -> String {
    format!("files-opt-{id}")
}

/// "Recently viewed" and "All files".
fn list_tabs(shown: FilesTab, t: &Theme) -> El {
    let cells = [
        ("files-tab-recent", "Recently viewed", FilesTab::Recent),
        ("files-tab-all", "All files", FilesTab::All),
    ]
    .map(|(key, name, tab)| {
        let on = tab == shown;
        let ink = if on { t.text_strong } else { t.text_secondary };
        let font = TextStyle::new(SEARCH_TAB_FONT, if on { 700.0 } else { 600.0 });
        let label = row()
            .px(SEARCH_TAB_PAD)
            .grow(1.0)
            .center_y()
            .child(text(name).font(font).color(ink));
        tabs::tab(
            key.to_string(),
            name,
            on,
            SEARCH_TABS_H,
            label.a11y_hidden(),
            move |s: &mut State, tx: &mut Tx| s.show_files_tab(tab, tx),
            t,
        )
    });
    row()
        .key("files-tabs")
        .role("tablist")
        .w_full()
        .flex_wrap()
        .px(SEARCH_TABS_PAD_X)
        .gap(SEARCH_TABS_GAP)
        .children(cells)
}

/// The tabs under the header and, over all files, the search field and the chips.
pub(super) fn controls(s: &State, t: &Theme) -> El {
    let bar = &s.view_state().files_bar;
    let head = col()
        .key("files-controls")
        .w_full()
        .child(list_tabs(bar.tab, t));
    if bar.tab == FilesTab::Recent {
        return head;
    }
    let field = text_input(&s.files_ui.field, TextStyle::new(SIDEBAR_FONT, 400.0))
        .key(FIELD_KEY)
        .grow(1.0)
        .min_w(0.0)
        .single_line()
        .color(t.text_body)
        .placeholder("Search files", t.text_tertiary)
        .no_focus_ring()
        .label("Search files")
        .on_edit_opt(edit_access_opt(|s: &mut State| Some(&mut s.files_ui.field)))
        .on_focus_change(|s: &mut State, focused: bool, _: &mut Tx| {
            // Keys typed here are not a focused message's.
            if focused {
                s.open.msg_focus = None;
            }
        })
        .on_input_change(|s: &mut State, tx: &mut Tx| s.files_typed(tx))
        .on_submit(|s: &mut State, tx: &mut Tx| s.files_send(true, tx));
    let clear = (!s.files_ui.field.text.is_empty()).then_some(|s: &mut State, tx: &mut Tx| {
        s.files_clear_text(tx);
    });
    let kind = filter_chips::chip(
        Chip {
            key: TYPE_KEY,
            label: "Type",
            value: bar.kind_label,
            active: bar.kind.is_some(),
            toggle: false,
        },
        |s: &mut State| s.open_type_menu(),
        |s: &mut State, tx: &mut Tx| {
            s.files_set_kind(None, tx);
            tx.focus(format!("{TYPE_KEY}-open"), tx.focus_visible());
        },
        t,
    );
    let person = filter_chips::chip(
        Chip {
            key: PERSON_KEY,
            label: "From",
            value: bar.person.as_ref().map(|p| p.name.as_str()),
            active: bar.person.is_some(),
            toggle: false,
        },
        |s: &mut State, tx: &mut Tx| s.open_files_people(tx),
        |s: &mut State, tx: &mut Tx| {
            s.files_set_person(None, tx);
            tx.focus(format!("{PERSON_KEY}-open"), tx.focus_visible());
        },
        t,
    );
    let mut chips = filter_chips::chip_row("files-chips")
        .child(kind)
        .child(person);
    if bar.active {
        chips = chips.child(clear_filters("files-clear", t));
    }
    head.child(
        col()
            .w_full()
            .px(CHANNEL_TITLE_INSET)
            .pt(SEARCH_CONTROLS_PAD_Y)
            .child(field_box(field, "files-find-clear", clear, t)),
    )
    .child(chips)
}

pub(super) fn clear_filters(key: &'static str, t: &Theme) -> El {
    filter_chips::clear_button(
        key,
        |s: &mut State, tx: &mut Tx| {
            s.files_clear_filters(tx);
            tx.focus(FIELD_KEY, tx.focus_visible());
        },
        t,
    )
}

/// The person picker, while open.
pub(in crate::ui) fn picker(s: &State, t: &Theme) -> Option<El> {
    let pick = s
        .files_ui
        .picker
        .as_ref()
        .filter(|_| s.files_picker_open())?;
    let input = filter_chips::picker_input(&pick.field, PICK_FIELD_KEY, "Search people", t)
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.files_ui.picker.as_mut().map(|p| &mut p.field)
        }))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| s.files_pick_key(ev, tx))
        .on_submit(|s: &mut State, tx: &mut Tx| s.files_pick_enter(tx));
    let input = list_counts::counted(input, |s, _| s.files_pick_typed());
    let chosen = s.files_ui.filter.person.as_deref();
    let people = s.files_people(false);
    let rows: Vec<El> = people
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let lead = avatar::tile(
                s,
                o.avatar.as_ref(),
                o.tile.clone(),
                crate::ui::pick_list::ROW_AVATAR,
                MENU_ITEM_RADIUS,
                SECONDARY_FONT,
                (t.badge_text, t.badge_bg),
            );
            let id = o.id.clone();
            filter_chips::pick_row(
                option_key(&o.id),
                &o.name,
                lead,
                chosen == Some(o.id.as_str()),
                (i == pick.sel, pick.field.focused),
                move |s: &mut State, tx: &mut Tx| s.files_set_person(Some(id.clone()), tx),
                t,
            )
        })
        .collect();
    // People not answered yet show nothing rather than "No matches".
    let answered = s.files_people_answered(&pick.field.text);
    let none = people.is_empty() && answered;
    let keys = ("files-picker", "files-pick-list");
    let surface = filter_chips::picker(keys, "From filter", input, rows, none, t);
    Some(filter_chips::popover(
        surface,
        PERSON_KEY,
        |s: &mut State| s.files_ui.close_picker(),
    ))
}
