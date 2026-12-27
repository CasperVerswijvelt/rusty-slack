//! The VIP scenes: Preferences, the profile toggle, the row menu, "VIP unreads" and Activity.

use super::profile::{full_profile, profile};
use super::shell::{right_click, sections_ready, view_activity, wait};
use super::type_text;
use crate::support::{press, primary};
use rune::{Key, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, VipCommand};

fn frames(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

fn small(rt: &mut Runtime<State>) {
    rt.set_viewport(slack_core::MIN_WINDOW, 1.0);
    rt.frame(1.0 / 60.0);
}

pub fn prefs(rt: &mut Runtime<State>) {
    sections_ready(rt);
    press(rt, Key::Command(','), primary());
    rt.click("prefs-nav-vip");
    frames(rt);
}

pub fn prefs_search(rt: &mut Runtime<State>) {
    prefs(rt);
    rt.click("vip-search");
    type_text(rt, "a");
    wait(rt, "the matches", |s| {
        !s.view_state().vip.matches.is_empty()
    });
    frames(rt);
}

pub fn prefs_no_match(rt: &mut Runtime<State>) {
    prefs(rt);
    rt.click("vip-search");
    type_text(rt, "zzzz");
    wait(rt, "no match", |s| s.view_state().vip.matches_for == "zzzz");
    frames(rt);
}

pub fn prefs_locked(rt: &mut Runtime<State>) {
    prefs(rt);
    crate::support::lock_vips(&mut rt.state);
    rt.invalidate();
    frames(rt);
}

pub fn prefs_small(rt: &mut Runtime<State>) {
    small(rt);
    prefs_search(rt);
}

/// Barbara's card with the toggle pressed.
pub fn card(rt: &mut Runtime<State>) {
    profile(rt);
    rt.click("profile-vip");
    wait(rt, "added", |s| {
        s.view_state().profile.as_ref().is_some_and(|p| p.vip)
    });
    frames(rt);
}

pub fn card_small(rt: &mut Runtime<State>) {
    small(rt);
    profile(rt);
    frames(rt);
}

pub fn full(rt: &mut Runtime<State>) {
    full_profile(rt);
    rt.click("full-profile-vip");
    wait(rt, "added", |s| {
        s.view_state().full_profile.as_ref().is_some_and(|p| p.vip)
    });
    frames(rt);
}

pub fn full_small(rt: &mut Runtime<State>) {
    small(rt);
    full_profile(rt);
    frames(rt);
}

pub fn row_menu(rt: &mut Runtime<State>) {
    sections_ready(rt);
    crate::snap::reveal(rt, "DDEMO3");
    right_click(rt, "DDEMO3");
    frames(rt);
}

/// Two VIPs with unread messages: the demo opens without the section.
pub fn sidebar(rt: &mut Runtime<State>) {
    sections_ready(rt);
    let unread: Vec<String> = (rt.state.view_state().sections.iter())
        .flat_map(|s| &s.rows)
        .filter(|r| r.vip_can_change && r.unread)
        .map(|r| r.id.clone())
        .collect();
    for channel in unread {
        rt.state
            .send(Command::Vip(VipCommand::SetDm { channel, vip: true }));
    }
    wait(rt, "the section", |s| {
        let mut sections = s.view_state().sections.iter();
        sections.any(|x| x.id == "vip_unreads")
    });
    frames(rt);
}

pub fn sidebar_small(rt: &mut Runtime<State>) {
    small(rt);
    sidebar(rt);
}

/// Activity with only VIPs, its menu open again.
pub fn activity_menu(rt: &mut Runtime<State>) {
    view_activity(rt);
    frames(rt);
    rt.click("side-kinds");
    rt.frame(1.0 / 60.0);
    rt.click("kind-vip");
    wait(rt, "only VIPs", |s| {
        let side = s.view_state().side.as_ref();
        side.and_then(|d| d.activity()).is_some_and(|a| a.vip_only)
    });
    frames(rt);
    rt.click("side-kinds");
    frames(rt);
}
