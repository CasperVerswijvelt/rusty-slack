//! The profile and status scenes (phase 7 T8).

use super::{open_channel, wait};
use rune::{Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{EmojiRef, Loadable, Span, StatusChip};

const BARBARA: &str = "UDEMO6";

/// #announcements: Barbara's name carries her status emoji.
pub fn names(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOANN");
}

/// Barbara's profile popover over #announcements.
pub fn profile(rt: &mut Runtime<State>) {
    names(rt);
    let ts = rt
        .state
        .view_state()
        .messages
        .iter()
        .filter(|m| m.show_header && m.author_id.as_deref() == Some(BARBARA))
        .map(|m| m.ts.clone())
        .find(|ts| {
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(&format!("author-{ts}")))
        })
        .expect("a drawn message of Barbara's");
    rt.click(&format!("author-{ts}"));
    wait(rt, "the profile", |s| s.view_state().profile.is_some());
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
}

/// Barbara's full profile, from the card.
pub fn full_profile(rt: &mut Runtime<State>) {
    profile(rt);
    click(rt, "profile-full");
    wait(rt, "the full profile", |s| {
        let p = s.view_state().full_profile.as_ref();
        p.is_some_and(|p| p.load == Loadable::Ready(()) && !p.fields.is_empty())
    });
}

/// As [`full_profile`], scrolled to the end.
pub fn full_profile_end(rt: &mut Runtime<State>) {
    full_profile(rt);
    let p = rt
        .state
        .view_state()
        .full_profile
        .clone()
        .expect("a profile");
    let last = p.fields.last().expect("a field").id.clone();
    rt.update(|_, tx| tx.scroll_into_view(format!("full-profile-field-{last}")));
}

/// Your own profile's edit form, from the rail's menu.
pub fn full_profile_edit(rt: &mut Runtime<State>) {
    wait(rt, "your name", |s| !s.view_state().self_name.is_empty());
    click(rt, "rail-self");
    click(rt, "profile-menu-profile");
    wait(rt, "your profile", |s| {
        let p = s.view_state().full_profile.as_ref();
        p.is_some_and(|p| p.load == Loadable::Ready(()) && !p.fields.is_empty())
    });
    click(rt, "full-profile-edit");
}

/// As [`full_profile_edit`] on a real account, scrolled to the read only fields.
pub fn full_profile_edit_end(rt: &mut Runtime<State>) {
    full_profile_edit(rt);
    rt.state.lock_custom_profile_fields();
    rt.invalidate();
    let form = rt.state.view_state().full_profile.as_ref();
    let form = form.and_then(|p| p.edit_form()).expect("your form");
    let Some(slack_core::FieldId::Custom(last)) = form.fields.last().map(|f| f.id.clone()) else {
        panic!("a custom field");
    };
    rt.update(|_, tx| tx.scroll_into_view(format!("profile-edit-{last}")));
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

/// As [`full_profile_edit`], with the name cleared and a name Slack refused.
pub fn full_profile_edit_error(rt: &mut Runtime<State>) {
    full_profile_edit(rt);
    retype(rt, "profile-edit-display-name", "slackbot");
    click(rt, "profile-edit-save");
    wait(rt, "the refusal", |s| {
        let p = s.view_state().full_profile.as_ref();
        p.is_some_and(|p| matches!(p.save, slack_core::SaveState::Failed(_)))
    });
    retype(rt, "profile-edit-full-name", "@you");
}

fn retype(rt: &mut Runtime<State>, key: &str, text: &str) {
    click(rt, key);
    for (key, mods) in [
        (Key::Command('a'), Mods::CMD),
        (Key::Text(text.into()), Mods::NONE),
    ] {
        rt.key(KeyEvent { key, mods });
        rt.frame(1.0 / 60.0);
    }
}

/// The dialog of @design over #announcements, opened from a mention in the newest message.
pub fn group(rt: &mut Runtime<State>) {
    names(rt);
    rt.state.edit_view(|v| {
        let m = v.messages.last_mut().expect("a message");
        std::sync::Arc::make_mut(m).spans = vec![Span::GroupMention {
            id: "SDEMODSN".into(),
            name: "design".into(),
            is_self: true,
            style: Default::default(),
        }];
    });
    rt.invalidate();
    for _ in 0..20 {
        rt.frame(0.05);
    }
    rt.click(&slack_core::group_link("SDEMODSN"));
    wait(rt, "the group", |s| {
        let group = s.view_state().group.as_ref();
        group.is_some_and(|g| matches!(&g.members, Loadable::Ready(rows) if !rows.is_empty()))
    });
}

/// The set-status modal with its recents and presets.
pub fn status(rt: &mut Runtime<State>) {
    names(rt);
    open_status(rt);
}

/// The modal over whatever shows: a narrow window has no channel to open.
pub fn open_status(rt: &mut Runtime<State>) {
    rt.on_key = Some(ui::on_key);
    rt.key(KeyEvent {
        key: Key::Command('y'),
        mods: Mods {
            shift: true,
            ..Mods::CMD
        },
    });
    rt.frame(1.0 / 60.0);
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.update(|_, tx| tx.scroll_into_view(key.to_string()));
    for _ in 0..20 {
        rt.frame(0.05);
    }
    rt.click(key);
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

/// A typed status, a chosen date and time, and "Pause notifications" ticked.
pub fn status_custom(rt: &mut Runtime<State>) {
    status(rt);
    fill_custom(rt);
}

pub fn fill_custom(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Text("Heads down on the quarterly planning document until the review".into()),
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
    click(rt, "status-clear-after");
    click(rt, "status-clear-menu-custom");
    click(rt, "status-pause");
}

pub fn status_low_custom(rt: &mut Runtime<State>) {
    open_status(rt);
    fill_custom(rt);
}

pub fn status_low_calendar(rt: &mut Runtime<State>) {
    status_low_custom(rt);
    click(rt, "status-date");
}

pub fn status_calendar(rt: &mut Runtime<State>) {
    status_custom(rt);
    click(rt, "status-date");
}

/// A chosen time that has passed, and no pause.
pub fn status_past(rt: &mut Runtime<State>) {
    status(rt);
    click(rt, "status-clear-after");
    click(rt, "status-clear-menu-custom");
    click(rt, "status-date");
    for key in [Key::Left, Key::Enter] {
        rt.key(KeyEvent {
            key,
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
    }
    click(rt, "status-time");
    scroll_to(rt, "status-time-menu-0");
    click(rt, "status-time-menu-0");
}

/// The DMs view, scrolled to the people with a status.
pub fn status_dms(rt: &mut Runtime<State>) {
    super::view_dms(rt);
    scroll_to(rt, "dm-row-DDEMO4");
}

/// The members list; two of the demo's members are given a status here.
pub fn status_members(rt: &mut Runtime<State>) {
    super::details::members_tab(rt);
    let mut v = rt.state.view_state().clone();
    let chip = |name: &str, unicode: &str| StatusChip {
        emoji: EmojiRef {
            name: name.into(),
            unicode: Some(unicode.into()),
            custom: None,
        },
        label: "In a meeting".into(),
    };
    let Some(Loadable::Ready(rows)) = v.details.as_mut().map(|d| &mut d.members) else {
        panic!("the members");
    };
    rows[1].status = Some(chip("calendar", "\u{1f4c5}"));
    rows[2].status = Some(chip("palm_tree", "\u{1f334}"));
    rows[2].name = "Somebody With A Very Long Name That Cannot Fit The Row At All".into();
    rt.state.publish_view(std::sync::Arc::new(v));
}

/// The profile menu: no status, not paused.
pub fn profile_menu(rt: &mut Runtime<State>) {
    wait(rt, "your profile and presence", |s| {
        let v = s.view_state();
        v.self_presence.is_some() && !v.self_name.is_empty()
    });
    click(rt, "rail-self");
}

/// The profile menu while away by hand.
pub fn status_menu_away(rt: &mut Runtime<State>) {
    profile_menu(rt);
    click(rt, "profile-menu-away");
    wait(rt, "away", |s| s.view_state().self_away);
    click(rt, "rail-self");
}

/// The profile menu with a long status and notifications paused.
pub fn profile_menu_paused(rt: &mut Runtime<State>) {
    profile_menu(rt);
    click(rt, "profile-menu-pause");
    click(rt, "pause-0");
    wait(rt, "the pause", |s| s.view_state().dnd_badge);
    rt.state.edit_view(|v| {
        v.self_status = Some(slack_core::SelfStatus {
            emoji: Some(EmojiRef {
                name: "palm_tree".into(),
                unicode: Some("\u{1f334}".into()),
                custom: None,
            }),
            label: "On holiday until further notice, reachable by carrier pigeon".into(),
            text: "On holiday".into(),
            until_label: String::new(),
            expires_at: None,
            end_label: String::new(),
        });
    });
    rt.invalidate();
    click(rt, "rail-self");
}

/// The profile menu in the smallest window.
pub fn profile_menu_small(rt: &mut Runtime<State>) {
    profile_menu_paused(rt);
}

/// A small window with the sidebar at its narrowest: a long name truncates, the emoji stays.
pub fn status_narrow_sidebar(rt: &mut Runtime<State>) {
    super::sidebar_narrow(rt);
    rt.state.edit_view(|v| {
        for row in v.sections.iter_mut().flat_map(|s| s.rows.iter_mut()) {
            if row.id == "DDEMO4" {
                row.name = "Somebody With A Very Long Name".into();
                row.a11y_label = row.read_label();
            }
        }
    });
    rt.invalidate();
    scroll_to(rt, "DDEMO4");
}

fn scroll_to(rt: &mut Runtime<State>, key: &'static str) {
    rt.update(|_, tx| tx.scroll_into_view(key.to_string()));
    for _ in 0..20 {
        rt.frame(0.05);
    }
}
