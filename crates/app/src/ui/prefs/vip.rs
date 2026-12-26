//! Preferences > VIP: the "Always allow notifications" switch, a search that adds people and
//! the list. Core owns the list and the matches (`ViewState.vip`); without writes
//! (`VipView::writable`) the list is read only.

use super::{
    FONT, Prefs, Section, heading,
    notifications::{note, section},
    page,
    rows::{input_box, switch_row},
};
use crate::ui::{
    State, avatar, icons, list_counts, modal,
    motion::Motion,
    pick_list,
    switcher::{fade_through_slot, listed},
    theme::*,
};
use rune::{
    El, Key, KeyEvent, Mods, TextStyle, Tx, col, edit_access_opt, icon, row, spacer, text,
    text_input,
};
use slack_core::{Command, VIP_MAX, VipCommand, VipRow, initial};

pub(super) const SECTION: Section = Section {
    label: "VIP",
    nav: "prefs-nav-vip",
    body: "prefs-vip",
    pane,
};

const FIELD_KEY: &str = "vip-search";
const ROW_H: f32 = 44.0;
const AVATAR: f32 = 32.0;

impl State {
    /// Empties the search field, when the page or Preferences goes.
    pub(in crate::ui) fn clear_vip_search(&mut self) {
        let Some(p) = &mut self.prefs else { return };
        if p.vip_query.text.is_empty() {
            return;
        }
        p.vip_query.clear();
        self.vip_search();
    }

    fn vip_search(&mut self) {
        let Some(p) = &mut self.prefs else { return };
        p.vip_at = 0;
        let query = p.vip_query.text.clone();
        self.command(Command::Vip(VipCommand::Search { query }));
    }

    /// The people offered for the typed text; an empty field offers none.
    fn vip_matches(&self) -> &[VipRow] {
        match &self.prefs {
            Some(p) if !p.vip_query.text.trim().is_empty() => &self.view_state().vip.matches,
            _ => &[],
        }
    }

    /// Whether what is offered answers what the field says.
    fn vip_answered(&self) -> bool {
        let asked = &self.view_state().vip.matches_for;
        (self.prefs.as_ref()).is_some_and(|p| p.vip_query.text == *asked)
    }

    pub(in crate::ui) fn vip_listed(&self) -> Option<(usize, bool)> {
        let q = &self.prefs.as_ref()?.vip_query;
        (q.focused && !q.text.trim().is_empty())
            .then(|| (self.vip_matches().len(), !self.vip_answered()))
    }

    fn vip_move(&mut self, down: bool, tx: &mut Tx) -> bool {
        let n = self.vip_matches().len();
        let Some(p) = &mut self.prefs else {
            return false;
        };
        if n == 0 {
            return false;
        }
        let at = p.vip_at.min(n - 1);
        p.vip_at = if down {
            (at + 1).min(n - 1)
        } else {
            at.saturating_sub(1)
        };
        let to = p.vip_at;
        if let Some(m) = self.vip_matches().get(to) {
            tx.scroll_into_view(match_key(&m.id));
        }
        true
    }

    /// Enter: adds the highlighted person, once the matches are those of the typed text.
    fn vip_enter(&mut self) {
        let at = self.prefs.as_ref().map_or(0, |p| p.vip_at);
        let matches = self.vip_matches();
        let pick = matches.get(at.min(matches.len().saturating_sub(1)));
        if let Some(id) = pick.map(|m| m.id.clone())
            && self.vip_answered()
        {
            self.vip_add(id);
        }
    }

    /// Removes `user`. From the keyboard the focus goes on to the next row's "Remove", else
    /// to the search field.
    fn vip_remove(&mut self, user: String, tx: &mut Tx) {
        if tx.focus_visible() {
            let rows = self.view_state().vip.rows.iter();
            match rows.skip_while(|r| r.id != user).nth(1) {
                Some(next) => tx.focus(remove_key(&next.id), true),
                None => tx.focus_when_shown(FIELD_KEY, true),
            }
        }
        self.command(Command::Vip(VipCommand::Set { user, vip: false }));
    }

    fn vip_add(&mut self, user: String) {
        self.command(Command::Vip(VipCommand::Set { user, vip: true }));
        self.clear_vip_search();
    }
}

fn remove_key(id: &str) -> String {
    format!("vip-remove-{id}")
}

fn match_key(id: &str) -> String {
    format!("vip-match-{id}")
}

fn pane(s: &State, p: &Prefs, t: &Theme, _: bool) -> El {
    let vip = &s.view_state().vip;
    let on = vip.always_notify;
    let switch = col()
        .w_full()
        .gap(8.0)
        .child(switch_row(
            "vip-always-notify",
            "Always allow notifications from VIPs",
            on,
            Some(move |s: &mut State| s.command(Command::Vip(VipCommand::SetAlwaysNotify(!on)))),
            None,
            t,
        ))
        .child(note(
            "Direct messages and mentions from your VIPs notify you even while notifications are \
             paused or outside your schedule. This setting is kept on this computer.",
            t,
        ));
    let mut out = page(22.0).child(switch);
    if !vip.writable {
        out = out.child(note(
            "Add or remove VIPs in Slack. Changes show up here.",
            t,
        ));
    } else if vip.full {
        out = out.child(
            note(
                &format!(
                    "You have {VIP_MAX} VIPs, the most there can be. Remove one to add another."
                ),
                t,
            )
            .key("vip-full"),
        );
    } else {
        out = out.child(add_section(s, p, t));
    }
    out.child(list_section(s, t))
}

fn add_section(s: &State, p: &Prefs, t: &Theme) -> El {
    let field = text_input(&p.vip_query, TextStyle::new(FONT + 1.0, 400.0))
        .key(FIELD_KEY)
        .grow(1.0)
        .min_w(0.0)
        .single_line()
        .color(t.text_body)
        .placeholder("Search for a person", t.text_tertiary)
        .no_focus_ring()
        .label("Add a VIP")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.prefs.as_mut().map(|p| &mut p.vip_query)
        }))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods != Mods::NONE {
                return false;
            }
            match ev.key {
                Key::Down => s.vip_move(true, tx),
                Key::Up => s.vip_move(false, tx),
                // Empties the field first.
                Key::Escape => {
                    if s.prefs
                        .as_ref()
                        .is_some_and(|p| p.vip_query.text.is_empty())
                    {
                        s.close_prefs();
                    } else {
                        s.clear_vip_search();
                    }
                    true
                }
                _ => false,
            }
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.vip_enter());
    let field = list_counts::counted(field, |s, _| s.vip_search());
    let boxed = input_box(false, t)
        .w_full()
        .gap(8.0)
        .child(icon(&icons::SEARCH, 14.0).color(t.text_tertiary))
        .child(field);
    let matches = s.vip_matches();
    let found = if !matches.is_empty() {
        let at = p.vip_at.min(matches.len() - 1);
        let rows = matches.iter().enumerate().map(|(i, m)| {
            let line = pick_list::row_line(match_key(&m.id))
                .label(m.name.clone())
                .child(face(s, m, t).a11y_hidden())
                .child(name(m, t));
            let id = m.id.clone();
            let add = move |s: &mut State| s.vip_add(id.clone());
            pick_list::option(line, i == at, p.vip_query.focused, Some(add), t)
        });
        let list = col()
            .role("listbox")
            .label("People")
            .w_full()
            .padding(MENU_PAD)
            .radius(SEARCH_DROPDOWN_RADIUS)
            .border(1.0, t.border_strong)
            .children(rows);
        Some(("vip-matches".to_string(), list))
    } else if !p.vip_query.text.trim().is_empty() && s.vip_answered() {
        let typed = p.vip_query.text.trim();
        let line = note(&format!("No one to add matches \"{typed}\"."), t).w_full();
        Some(("vip-no-match".to_string(), line))
    } else {
        None
    };
    section("Add VIPs", t)
        .child(boxed)
        .child(fade_through_slot(found).w_full())
}

fn list_section(s: &State, t: &Theme) -> El {
    let vip = &s.view_state().vip;
    let rows = vip.rows.iter().map(|r| {
        let mut line = row()
            .w_full()
            .h(ROW_H)
            .px(8.0)
            .gap(10.0)
            .center_y()
            .child(face(s, r, t))
            .child(name(r, t))
            .child(spacer());
        if vip.writable {
            let user = r.id.clone();
            let remove = modal::button(
                &remove_key(&r.id),
                "Remove",
                modal::Kind::Outline,
                modal::SMALL,
                t,
                move |s: &mut State, tx: &mut Tx| s.vip_remove(user.clone(), tx),
            );
            line = line.child(remove.label(format!("Remove {}", r.name)));
        }
        listed(format!("vip-row-{}", r.id), line)
    });
    let list = col()
        .key("vip-list")
        .w_full()
        .mount_whole()
        .frame_motion(Motion::size(Motion::MEDIUM))
        .children(rows);
    let empty = (vip.rows.is_empty()).then(|| ("vip-empty".to_string(), note("No VIPs yet", t)));
    col()
        .w_full()
        .gap(8.0)
        .child(heading(t, "Your VIPs"))
        .child(list)
        .child(fade_through_slot(empty).w_full())
}

fn face(s: &State, r: &VipRow, t: &Theme) -> El {
    avatar::tile(
        s,
        r.avatar.as_ref(),
        initial(&r.name),
        AVATAR,
        4.0,
        SECONDARY_FONT,
        (t.badge_text, t.badge_bg),
    )
}

fn name(r: &VipRow, t: &Theme) -> El {
    text(r.name.clone())
        .font(TextStyle::new(FONT + 1.0, 700.0))
        .color(t.text_strong)
        .truncate()
        .min_w(0.0)
        .shrink()
}
