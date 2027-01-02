//! Preferences > VIP: the "Always allow notifications" switch, a search that adds people and
//! the list. Core owns the list and the matches (`ViewState.vip`); without writes
//! (`VipView::writable`) the list is read only.

use super::{
    Prefs, Section, heading,
    notifications::{note, section},
    page,
    picked::{self, Adder},
    rows::switch_row,
};
use crate::ui::{State, avatar, theme::*};
use rune::{El, Tx, col};
use slack_core::{Command, VIP_MAX, VipCommand, VipRow, initial};

pub(super) const SECTION: Section = Section {
    label: "VIP",
    nav: "prefs-nav-vip",
    body: "prefs-vip",
    pane,
};

const AVATAR: f32 = 32.0;

pub(super) const ADDER: Adder = Adder {
    name: "vip",
    label: "Add a VIP",
    placeholder: "Search for a person",
    matches_label: "People",
    get: |p| &p.vip,
    get_mut: |p| &mut p.vip,
    offered: |s| s.vip_matches().iter().map(|m| m.id.clone()).collect(),
    answered: State::vip_answered,
    add: |s, user, _| s.command(Command::Vip(VipCommand::Set { user, vip: true })),
    typed: State::vip_search,
};

impl State {
    fn vip_search(&mut self) {
        let Some(p) = &self.prefs else { return };
        let query = p.vip.text().to_string();
        self.command(Command::Vip(VipCommand::Search { query }));
    }

    /// The people offered for the typed text; an empty field offers none.
    fn vip_matches(&self) -> &[VipRow] {
        match &self.prefs {
            Some(p) if !p.vip.text().trim().is_empty() => &self.view_state().vip.matches,
            _ => &[],
        }
    }

    fn vip_answered(&self) -> bool {
        let asked = &self.view_state().vip.matches_for;
        (self.prefs.as_ref()).is_some_and(|p| p.vip.text() == asked)
    }

    fn vip_remove(&mut self, user: String, tx: &mut Tx) {
        let ids = self.view_state().vip.rows.iter().map(|r| r.id.as_str());
        picked::focus_after_remove(&ADDER, ids, &user, tx);
        self.command(Command::Vip(VipCommand::Set { user, vip: false }));
    }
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
    let found = s.vip_matches().iter().map(|m| {
        let content = vec![face(s, m, t).a11y_hidden(), picked::name(&m.name, t)];
        (m.id.clone(), m.name.clone(), content)
    });
    let no_match = |typed: &str| format!("No one to add matches \"{typed}\".");
    section("Add VIPs", t)
        .child(picked::field(&ADDER, p, t))
        .child(picked::matches(&ADDER, s, p, found.collect(), no_match, t))
}

fn list_section(s: &State, t: &Theme) -> El {
    let vip = &s.view_state().vip;
    let rows = vip.rows.iter().map(|r| {
        let remove = vip.writable.then(|| {
            let user = r.id.clone();
            let remove = move |s: &mut State, tx: &mut Tx| s.vip_remove(user.clone(), tx);
            picked::remove_button(&ADDER, &r.id, &r.name, remove, t)
        });
        let content = vec![face(s, r, t), picked::name(&r.name, t)];
        picked::line(&ADDER, &r.id, content, remove)
    });
    col()
        .w_full()
        .gap(8.0)
        .child(heading(t, "Your VIPs"))
        .children(picked::list(ADDER.name, rows.collect(), "No VIPs yet", t))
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
