//! The People view (Cmd+Shift+E): a find field over two tabs, People and User groups. A person
//! opens their profile, a group its dialog. Up, Down and Enter work from the field; what is
//! listed comes from core.

use super::{State, error_line, loading, message_line};
use crate::ui::{
    avatar, clickable::clickable, fit, icons, list_counts, message_row, profile,
    search::single_line, tabs, theme::*,
};
use rune::{
    Color, El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, Spring, TextEdit, TextStyle, Tx, col,
    edit_access_opt, el, icon, row, text, text_input,
};
use slack_core::{Command, GroupRow, PeopleTab, PeopleView, PersonHit, ViewKind, ViewStatus};
use std::borrow::Cow;

/// Key of the find field: focused on opening.
pub(in crate::ui) const INPUT_KEY: &str = "people-find";

const ROW_H: f32 = 60.0;
const AVATAR: f32 = 36.0;
const AVATAR_RADIUS: f32 = 6.0;
const DOT: f32 = 12.0;
const FIELD_H: f32 = 36.0;

/// What the UI keeps of the view; core keeps the find text and the tab.
pub(in crate::ui) struct PeopleUi {
    pub field: TextEdit,
    /// The highlighted row's person or group; the first row when it is not listed.
    at: Option<String>,
}

impl Default for PeopleUi {
    fn default() -> Self {
        Self {
            field: single_line(),
            at: None,
        }
    }
}

fn shown(s: &State) -> Option<&PeopleView> {
    s.view_state().view.as_ref()?.people()
}

fn len(p: &PeopleView) -> usize {
    match p.tab {
        PeopleTab::People => p.people.len(),
        PeopleTab::Groups => p.groups.len(),
    }
}

fn id_at(p: &PeopleView, i: usize) -> Option<&str> {
    match p.tab {
        PeopleTab::People => p.people.get(i).map(|h| h.person.user.as_str()),
        PeopleTab::Groups => p.groups.get(i).map(|g| g.id.as_str()),
    }
}

fn row_key(id: &str) -> String {
    format!("people-row-{id}")
}

fn list_key(tab: PeopleTab) -> &'static str {
    match tab {
        PeopleTab::People => "people-list",
        PeopleTab::Groups => "people-groups",
    }
}

/// The highlighted row.
fn highlighted(s: &State, p: &PeopleView) -> usize {
    let at = s.people.at.as_deref();
    at.and_then(|at| (0..len(p)).find(|i| id_at(p, *i) == Some(at)))
        .unwrap_or(0)
}

impl State {
    /// Opens the view with the find field focused.
    pub(in crate::ui) fn open_people(&mut self, tx: &mut Tx) {
        self.open_view(ViewKind::People);
        tx.focus(INPUT_KEY, true);
    }

    /// The find field takes core's text as the view appears.
    pub(super) fn people_appeared(&mut self, next: &slack_core::ViewState) {
        let listed = next.view.as_ref().and_then(|d| d.people());
        let at = self.people.at.take();
        self.people = PeopleUi::default();
        self.people
            .field
            .insert(listed.map_or("", |p| p.query.as_str()));
        // Back and Forward return to the place: the highlight comes with it, else it is the
        // first person in view there.
        if self.places.returning() {
            self.people.at = at.or_else(|| {
                let p = listed?;
                let shows = (p.tab, &p.query);
                let top = self.places.of_view(&next.team_id, "people-rows", shows)?;
                let first =
                    (0..len(p)).find(|i| id_at(p, *i).map(row_key) == Some(top.key.clone()));
                // A row mostly above the list is not the one in view.
                let cut = usize::from(top.local_offset > f64::from(ROW_H) / 2.0);
                id_at(p, first? + cut).map(str::to_string)
            });
        }
    }

    fn people_find_changed(&mut self, tx: &mut Tx) {
        self.people.at = None;
        if let Some(p) = shown(self) {
            tx.scroll_to_y(list_key(p.tab), 0.0);
        }
        let query = self.people.field.text.clone();
        self.command(Command::SetPeopleQuery { query });
    }

    /// Up or Down: moves the highlight, wrapping, and keeps the row in view.
    pub(super) fn people_move(&mut self, down: bool, tx: &mut Tx) {
        let Some(p) = shown(self) else { return };
        let n = len(p);
        if n == 0 {
            return;
        }
        let at = highlighted(self, p);
        let next = if down { (at + 1) % n } else { (at + n - 1) % n };
        let Some(id) = id_at(p, next).map(str::to_string) else {
            return;
        };
        tx.scroll_into_view(row_key(&id));
        self.people.at = Some(id);
    }

    pub(in crate::ui) fn people_listed(&self) -> Option<(usize, bool)> {
        let field = &self.people.field;
        let p = shown(self).filter(|_| field.focused)?;
        Some((len(p), p.query != field.text))
    }

    /// Enter: opens the highlighted row.
    pub(super) fn people_enter(&mut self, tx: &mut Tx) {
        let Some(p) = shown(self) else { return };
        let tab = p.tab;
        if let Some(id) = id_at(p, highlighted(self, p)).map(str::to_string) {
            self.people_open(tab, id, tx);
        }
    }

    fn people_open(&mut self, tab: PeopleTab, id: String, tx: &mut Tx) {
        match tab {
            PeopleTab::People => self.open_full_profile(&id, tx),
            PeopleTab::Groups => self.open_group(id, tx),
        }
    }

    /// Esc: empties the find field. False when it was empty.
    pub(super) fn people_clear(&mut self, tx: &mut Tx) -> bool {
        if self.people.field.text.is_empty() {
            return false;
        }
        self.people.field.clear();
        self.people_find_changed(tx);
        true
    }
}

#[cfg(feature = "test-support")]
impl State {
    /// What the find field holds.
    pub fn people_field(&self) -> &str {
        &self.people.field.text
    }
}

/// The tabs, the find field and the line over the people: above the list, in every state.
pub(super) fn head(s: &State, p: &PeopleView, t: &Theme) -> El {
    let mut bar = row()
        .key("people-tabs")
        .w_full()
        .role("tablist")
        .px(GUTTER - SEARCH_TAB_PAD);
    for (tab, name) in [
        (PeopleTab::People, "People"),
        (PeopleTab::Groups, "User groups"),
    ] {
        let on = p.tab == tab;
        let label = row().center_y().px(SEARCH_TAB_PAD).grow(1.0).child(
            text(name)
                .font(TextStyle::new(
                    SEARCH_TAB_FONT,
                    if on { 700.0 } else { 600.0 },
                ))
                .color(if on { t.text_strong } else { t.text_secondary }),
        );
        bar = bar.child(tabs::tab(
            format!("people-tab-{name}"),
            name,
            on,
            SEARCH_TABS_H,
            label,
            // The keys stay with the find field.
            move |s: &mut State, tx: &mut Tx| {
                s.command(Command::SetPeopleTab(tab));
                tx.focus(INPUT_KEY, true);
            },
            t,
        ));
    }
    let hint = match p.tab {
        PeopleTab::People => "Search people",
        PeopleTab::Groups => "Search user groups",
    };
    let field = text_input(&s.people.field, TextStyle::new(BODY_FONT, 400.0))
        .key(INPUT_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder(hint, t.text_tertiary)
        .no_focus_ring()
        .label(hint)
        .on_mount(|_: &mut State, tx: &mut Tx| tx.focus(INPUT_KEY, true))
        .on_edit_opt(edit_access_opt(|s: &mut State| Some(&mut s.people.field)))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods != Mods::NONE {
                return false;
            }
            match ev.key {
                Key::Down => s.people_move(true, tx),
                Key::Up => s.people_move(false, tx),
                // Nothing else to close: the hidden conversation is left alone.
                Key::Escape => {
                    s.people_clear(tx);
                }
                _ => return false,
            }
            true
        })
        .on_submit(|s: &mut State, tx: &mut Tx| s.people_enter(tx));
    let field = list_counts::counted(field, |s, tx| s.people_find_changed(tx));
    // The note brings its own gap under the field.
    let under = if p.note.is_empty() { z(8.0) } else { 0.0 };
    let search = row().w_full().px(GUTTER).pt(z(12.0)).pb(under).child(
        row()
            .w_full()
            .h(FIELD_H)
            .px(z(10.0))
            .gap(z(8.0))
            .radius(MODAL_BUTTON_RADIUS)
            .border(z(0.8), t.composer_border)
            .center_y()
            .focus_within_ring(z(0.8), 0.0, t.focus_ring)
            .child(icon(&icons::SEARCH_16, 15.0).color(t.text_tertiary))
            .child(field),
    );
    let head = col()
        .key("people-head")
        .w_full()
        .child(bar)
        .child(el().w_full().h(CHROME_BORDER).fill(t.divider))
        .child(search);
    // The user groups have no note.
    let note = (!p.note.is_empty()).then(|| {
        row()
            .key("people-note")
            .w_full()
            .px(GUTTER)
            .py(z(8.0))
            .child(
                text(p.note.clone())
                    .font(TextStyle::new(SECONDARY_FONT, 400.0))
                    .color(t.text_tertiary)
                    .wrap()
                    .shrink()
                    .min_w(0.0),
            )
    });
    head.children(note)
}

/// The list and its id: another id fades through.
pub(super) fn body(s: &State, p: &PeopleView, state: &ViewStatus, t: &Theme) -> (&'static str, El) {
    let tab = p.tab;
    let pick = |people, groups| match tab {
        PeopleTab::People => people,
        PeopleTab::Groups => groups,
    };
    if len(p) == 0 {
        return match state {
            ViewStatus::Error(msg) => ("error", error_line("view-error", msg, ViewKind::People, t)),
            ViewStatus::Loading => (pick("people-loading", "groups-loading"), loading(t)),
            ViewStatus::Ready => (
                pick("people-empty", "groups-empty"),
                message_line("view-empty", &p.empty, t),
            ),
        };
    }
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let rows = col()
        .key("people-rows")
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .growth(growth)
        // A new find's rows show from the top; further down the rows in sight hold.
        .scroll_anchor_off_top()
        .virtual_rows(
            len(p),
            ROW_H,
            |s: &State, i| match shown(s).and_then(|p| id_at(p, i)) {
                Some(id) => Cow::Owned(row_key(id)),
                None => Cow::Borrowed(""),
            },
            move |s: &State, i| {
                let Some(p) = shown(s) else { return el() };
                let on = (highlighted(s, p) == i, s.people.field.focused);
                match p.tab {
                    PeopleTab::People => p.people.get(i).map(|h| person_row(s, h, on, &t)),
                    PeopleTab::Groups => p.groups.get(i).map(|g| group_row(g, on, &t)),
                }
                .unwrap_or_else(el)
            },
        );
    let list = col()
        .key(list_key(tab))
        .w_full()
        .h_full()
        .scroll(ScrollSpec::default())
        .child(rows);
    let list = crate::ui::places::keep_view(s, list, "people-rows", (tab, &p.query));
    (pick("people", "groups"), list)
}

fn name_text(name: &str, t: &Theme) -> El {
    text(name.to_string())
        .font(TextStyle::new(BODY_FONT, 700.0))
        .color(t.text_strong)
        .truncate()
}

fn soft_text(words: &str, color: Color) -> El {
    text(words.to_string())
        .font(TextStyle::new(SECONDARY_FONT, 400.0))
        .color(color)
        .truncate()
}

/// The frame both kinds of row share; the highlight follows a moving pointer and the keys.
fn frame(
    id: &str,
    label: String,
    tile: El,
    lines: El,
    (on, field_focused): (bool, bool),
    tab: PeopleTab,
    t: &Theme,
) -> El {
    let hovered = id.to_string();
    let mut line = row()
        .key(row_key(id))
        .role("button")
        .label(label)
        .w_full()
        .h(ROW_H)
        .px(GUTTER)
        .gap(z(12.0))
        .center_y()
        .child(tile.a11y_hidden())
        .child(lines.a11y_hidden())
        .on_pointer_move(move |s: &mut State, _| s.people.at = Some(hovered.clone()));
    line = line.a11y_selected(on);
    if on && field_focused {
        line = message_row::keyed(line, true, t.focus_ring);
    }
    if on {
        line = line.fill(t.hover_pane);
    }
    let id = id.to_string();
    // The hover tint is the highlight's fill.
    clickable(
        line,
        Color::TRANSPARENT,
        Some(move |s: &mut State, tx: &mut Tx| s.people_open(tab, id.clone(), tx)),
    )
    .w_full()
}

fn lines(first: El, second: Option<El>) -> El {
    col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(z(2.0))
        .child(first)
        .children(second)
}

fn person_row(s: &State, h: &PersonHit, on: (bool, bool), t: &Theme) -> El {
    let p = &h.person;
    let tile = avatar::tile(
        s,
        p.avatar.as_ref(),
        slack_core::initial(&p.name),
        AVATAR,
        AVATAR_RADIUS,
        SECONDARY_FONT,
        (t.badge_text, t.badge_bg),
    );
    let dot = avatar::Dot {
        place: avatar::Place::Pane,
        size: DOT,
        ring: 2.0,
        ring_color: t.pane_bg,
        away_ink: t.text_secondary,
    };
    let tile = avatar::with_presence(
        &format!("people-{}", p.user),
        tile,
        AVATAR,
        p.presence,
        dot,
        t,
    );
    let mut first = fit::fit(row().gap(z(8.0)).center_y())
        .child(name_text(&p.name, t))
        .children(
            p.status
                .as_ref()
                .map(|c| profile::name_chip(s, c, format!("people-status-{}", p.user), t)),
        );
    if !p.second_name.is_empty() {
        first = first.child(soft_text(&p.second_name, t.text_secondary));
    }
    let title = (!h.title.is_empty()).then(|| soft_text(&h.title, t.text_tertiary));
    frame(
        &p.user,
        h.a11y_label(),
        tile,
        lines(first, title),
        on,
        PeopleTab::People,
        t,
    )
}

fn group_row(g: &GroupRow, on: (bool, bool), t: &Theme) -> El {
    let tile = row()
        .size(AVATAR, AVATAR)
        .radius(AVATAR_RADIUS)
        .fill(t.tile_bg)
        .center()
        .child(icon(&icons::PEOPLE, 18.0).color(t.text_strong));
    let first = fit::fit(row().gap(z(8.0)).center_y())
        .child(name_text(&g.name, t))
        .child(soft_text(&g.handle, t.text_secondary));
    frame(
        &g.id,
        g.a11y_label(),
        tile,
        lines(first, Some(soft_text(&g.about, t.text_tertiary))),
        on,
        PeopleTab::Groups,
        t,
    )
}
