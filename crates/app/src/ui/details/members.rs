//! The Members tab: a search row ("Find people or agents", filtered by core through
//! `Command::SetMemberQuery`), the "Add people" row, and a row per person. "Remove from channel"
//! sits behind a "…" button on hover, only on rows core marks `can_remove`.

use super::{Confirm, INSET, TEXT_FONT, TEXT_LINE};
use crate::ui::{
    State,
    clickable::clickable,
    empty, icons, list_counts,
    menu::{Anchor, Item, Menu},
    motion::Motion,
    switcher::fade_through_slot,
    theme::*,
};
use crate::ui::{avatar, fit, profile};
use rune::{
    El, Key, KeyEvent, Mods, TextStyle, Tx, col, edit_access_opt, el, icon, row, text, text_input,
};
use rune_kit::Placement;
use slack_core::{Command, DetailsTab, DetailsView, Loadable, MemberRow, initial, person_label};
use std::time::Duration;

/// Key of the search field.
pub(super) const SEARCH_KEY: &str = "details-member-search";
const LIST_MORE_KEY: &str = "details-members-more";

const ROW_H: f32 = 60.0;
const AVATAR: f32 = 36.0;
const AVATAR_RADIUS: f32 = 6.0;
const MORE: f32 = 28.0;
const SEARCH_H: f32 = 36.0;
const DOT: f32 = 12.0;

impl State {
    /// The search text changed: core filters the list.
    fn member_query_changed(&mut self) {
        let query = self.member_search.text.clone();
        self.command(Command::SetMemberQuery { query });
    }

    /// The members found, while the find field has the keys.
    pub(in crate::ui) fn members_listed(&self) -> Option<(usize, bool)> {
        let d = self.view.details.as_ref()?;
        if d.tab != DetailsTab::Members || !self.member_search.focused {
            return None;
        }
        let pending = d.member_query != self.member_search.text;
        match &d.members {
            Loadable::Ready(rows) => Some((rows.len(), pending)),
            _ => None,
        }
    }

    /// The search field empties with the modal (core starts each open with no query).
    pub(super) fn reset_member_search(&mut self) {
        if !self.member_search.text.is_empty() {
            self.member_search.clear();
        }
    }
}

/// The search row, which stays above the scrolling list; present on the Members tab only, and
/// fading with the tab swap.
pub(super) fn sticky(s: &State, d: &DetailsView, t: &Theme) -> El {
    fade_through_slot((d.tab == DetailsTab::Members).then(|| {
        let ready = d.copy_names.is_some();
        ("details-search-row".into(), search(s, ready, t))
    }))
    .w_full()
}

fn search(s: &State, names_ready: bool, t: &Theme) -> El {
    let field = text_input(&s.member_search, TextStyle::new(TEXT_FONT, 400.0))
        .key(SEARCH_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Find people or agents", t.text_tertiary)
        .no_focus_ring()
        .label("Find people or agents")
        .on_edit_opt(edit_access_opt(|s: &mut State| Some(&mut s.member_search)))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Escape && ev.mods == Mods::NONE {
                s.close_details();
                return true;
            }
            false
        });
    let field = list_counts::counted(field, |s, _| s.member_query_changed());
    let find = row()
        .w(0.0)
        .grow(1.0)
        .h(SEARCH_H)
        .px(12.0)
        .gap(8.0)
        .radius(8.0)
        .border(z(0.8), t.composer_border)
        .center_y()
        .focus_within_ring(z(0.8), 0.0, t.focus_ring)
        .child(icon(&icons::SEARCH_16, 15.0).color(t.text_tertiary))
        .child(field);
    row()
        .w_full()
        .px(INSET)
        .py(16.0)
        .gap(8.0)
        .center_y()
        .child(find)
        .child(list_button(names_ready, t))
}

/// The "…" button beside the find field: what can be done with the whole list.
fn list_button(names_ready: bool, t: &Theme) -> El {
    clickable(
        row()
            .key(LIST_MORE_KEY)
            .role("button")
            .label("Member list actions")
            .help("Member list actions")
            .size(SEARCH_H, SEARCH_H)
            .radius(MODAL_BUTTON_RADIUS)
            .center()
            .child(icon(&icons::MORE, 16.0).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| {
            let copy = Item::new("member-list-copy", "Copy member names").on_if(
                names_ready,
                |s: &mut State, tx: &mut Tx| {
                    let details = s.view_state().details.as_ref();
                    let Some(names) = details.and_then(|d| d.copy_names.clone()) else {
                        return;
                    };
                    s.copy_confirmed(names.text, &names.toast, tx);
                },
            );
            let anchor = Anchor::Element {
                key: LIST_MORE_KEY.into(),
                placement: Placement::BottomEnd,
                gap: MENU_GAP,
            };
            let menu = Menu::new("member-list-menu", anchor, vec![copy]).target(LIST_MORE_KEY);
            s.open_menu(if tx.by_keys() { menu.keyed() } else { menu });
        }),
    )
}

pub(super) fn body(s: &State, d: &DetailsView, t: &Theme) -> El {
    let mut out = col().w_full().key("details-members");
    if d.can_invite {
        out = out.child(add_row(t));
    }
    match &d.members {
        Loadable::Loading => out.child(note("Loading members\u{2026}", t)),
        Loadable::Failed(e) => out.child(failed(e, t)),
        Loadable::Ready(rows) if rows.is_empty() => out.child(note(
            &format!("No one matches \u{201c}{}\u{201d}.", d.member_query),
            t,
        )),
        Loadable::Ready(rows) => out.children(
            rows.iter()
                .map(|r| person(s, r, t, State::open_full_profile)),
        ),
    }
}

fn note(label: &str, t: &Theme) -> El {
    text(label.to_string())
        .key("details-members-note")
        .font(TextStyle::new(TEXT_FONT, 400.0).lh(TEXT_LINE))
        .color(t.text_secondary)
        .py(16.0)
}

/// A failed load: core's line and a way to ask again (showing the tab asks).
fn failed(error: &str, t: &Theme) -> El {
    let again = |s: &mut State| s.command(Command::SetDetailsTab(DetailsTab::Members));
    let (key, retry) = ("details-members-error", "details-members-retry");
    empty::failed(key, retry, error, false, Some(again), t).py(16.0)
}

/// The first row: a plus tile and "Add people".
fn add_row(t: &Theme) -> El {
    clickable(
        row()
            .key("details-add-people")
            .role("button")
            .label("Add people")
            .help("Add people")
            .w_full()
            .h(ROW_H)
            .gap(12.0)
            .center_y()
            .child(
                row()
                    .size(AVATAR, AVATAR)
                    .radius(AVATAR_RADIUS)
                    .fill(t.tile_bg)
                    .center()
                    .child(icon(&icons::PLUS, 18.0).color(t.text_strong)),
            )
            .child(
                text("Add people")
                    .font(TextStyle::new(TEXT_FONT, 700.0).lh(TEXT_LINE))
                    .color(t.text_strong),
            ),
        t.hover_pane,
        Some(|s: &mut State, tx: &mut Tx| s.open_add_people(tx)),
    )
}

/// A person in a dialog: a press does `open` with their id.
pub(in crate::ui) fn person(
    s: &State,
    m: &MemberRow,
    t: &Theme,
    open: fn(&mut State, &str, &mut Tx),
) -> El {
    let user = m.user.clone();
    clickable(
        member(s, m, t).role("button").label(person_label(
            &m.name,
            &m.second_name,
            m.status.as_ref().map_or("", |c| &c.label),
            false,
        )),
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| open(s, &user, tx)),
    )
}

/// A person: picture, presence and names.
pub(in crate::ui) fn member(s: &State, m: &MemberRow, t: &Theme) -> El {
    let tile = avatar::tile(
        s,
        m.avatar.as_ref(),
        initial(&m.name),
        AVATAR,
        AVATAR_RADIUS,
        SECONDARY_FONT,
        (t.badge_text, t.badge_bg),
    )
    .a11y_hidden();
    let dot = avatar::Dot {
        place: avatar::Place::Pane,
        size: DOT,
        ring: 2.0,
        ring_color: t.pane_bg,
        away_ink: t.text_secondary,
    };
    let tile = avatar::with_presence(
        &format!("member-{}", m.user),
        tile,
        AVATAR,
        m.presence,
        dot,
        t,
    );
    let mut names = fit::fit(row().gap(8.0).center_y())
        .child(
            text(m.name.clone())
                .font(TextStyle::new(TEXT_FONT, 700.0).lh(TEXT_LINE))
                .color(t.text_strong)
                .truncate(),
        )
        .children(m.status.as_ref().map(|c| {
            // In the row's name.
            profile::name_chip(s, c, format!("member-status-{}", m.user), t).a11y_hidden()
        }));
    if !m.second_name.is_empty() {
        names = names.child(
            text(m.second_name.clone())
                .font(TextStyle::new(TEXT_FONT, 400.0).lh(TEXT_LINE))
                .color(t.text_secondary)
                .truncate()
                // In the row's name.
                .a11y_hidden(),
        );
    }
    let mut line = row()
        .key(format!("member-{}", m.user))
        .w_full()
        .h(ROW_H)
        .gap(12.0)
        .center_y()
        .hover_group()
        .hover_motion(
            Motion::fade(Motion::SHORT, Duration::ZERO),
            Motion::fade(Motion::SHORT, Duration::ZERO),
        )
        .child(tile)
        .child(names)
        .child(el().grow(1.0));
    if m.can_remove {
        line = line.child(more_button(s, m, t));
    }
    line
}

/// The "…" button: shown while the row is hovered, or its menu is open.
fn more_button(s: &State, m: &MemberRow, t: &Theme) -> El {
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let key = format!("member-more-{}", m.user);
    let (user, name) = (m.user.clone(), m.name.clone());
    let anchor_key = key.clone();
    let target = user.clone();
    let button = clickable(
        row()
            .key(key)
            .role("button")
            .label(format!("More actions for {name}"))
            .help(format!("More actions for {name}"))
            .size(MORE, MORE)
            .radius(MODAL_BUTTON_RADIUS)
            .center()
            .child(icon(&icons::MORE, 16.0).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(move |s: &mut State| {
            let (user, name) = (user.clone(), name.clone());
            let remove = Item::new("member-remove", "Remove from channel")
                .danger()
                .on(move |s: &mut State, tx: &mut Tx| {
                    let what = Confirm::Remove {
                        user: user.clone(),
                        name: name.clone(),
                    };
                    s.ask_details_confirm(what, tx)
                });
            let anchor = Anchor::Element {
                key: anchor_key.clone(),
                placement: Placement::BottomEnd,
                gap: MENU_GAP,
            };
            s.open_menu(Menu::new("member-menu", anchor, vec![remove]).target(&target));
        }),
    );
    let mut shown = row()
        .group_opacity(0.0, 1.0)
        .group_motion(Motion::fade(Motion::INSTANT, Duration::ZERO), fade)
        .child(button);
    // Kept while its menu is open.
    if s.menu_target() == Some(m.user.as_str()) {
        shown = shown.group_opacity(1.0, 1.0);
    }
    shown
}
