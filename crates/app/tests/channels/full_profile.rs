//! The full profile pane and the ways into it. Headless, on demo data: Barbara (UDEMO6)
//! posts in #announcements and has a direct message (DDEMO3).

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{ChannelTab, Command, FullProfileView, Loadable};
use std::sync::Arc;
use support::{
    count, demo_runtime_keys, focused_key, has_key, has_text, press, settle, type_text, wait,
};

const ANNOUNCEMENTS: &str = "CDEMOANN";
const HELP_DESK: &str = "CDEMOHLP";
const BARBARA: &str = "UDEMO6";
const BARBARA_DM: &str = "DDEMO3";

fn open(channel: &str) -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click(channel);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(channel)
    });
    settle(&mut rt);
    rt
}

fn profile(rt: &Runtime<State>) -> &FullProfileView {
    rt.state
        .view_state()
        .full_profile
        .as_ref()
        .expect("a full profile")
}

fn loaded(rt: &mut Runtime<State>) {
    wait(rt, "the full profile", |s| {
        let p = s.view_state().full_profile.as_ref();
        p.is_some_and(|p| p.load == Loadable::Ready(()) && !p.fields.is_empty())
    });
    settle(rt);
    assert!(has_key(rt, "profile-pane"));
}

fn closed(rt: &mut Runtime<State>) {
    wait(rt, "the profile to close", |s| {
        s.view_state().full_profile.is_none()
    });
    settle(rt);
    assert!(!rt.state.right_pane_is_open());
}

/// Barbara's profile card from the header avatar of her DM, then its button.
fn open_from_dm() -> Runtime<State> {
    let mut rt = open(BARBARA_DM);
    rt.click("header-avatar-button");
    wait(&mut rt, "the card", |s| s.view_state().profile.is_some());
    settle(&mut rt);
    rt.click("profile-full");
    loaded(&mut rt);
    rt
}

fn members(rt: &mut Runtime<State>) -> Vec<String> {
    press(
        rt,
        Key::Command('i'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    wait(rt, "the details", |s| s.view_state().details.is_some());
    settle(rt);
    rt.click("details-tab-members");
    wait(rt, "the members", |s| {
        let d = s.view_state().details.as_ref();
        d.is_some_and(|d| matches!(&d.members, Loadable::Ready(r) if !r.is_empty()))
    });
    settle(rt);
    match &rt.state.view_state().details.as_ref().unwrap().members {
        Loadable::Ready(rows) => rows
            .iter()
            .filter(|r| !r.is_self)
            .map(|r| r.user.clone())
            .collect(),
        _ => Vec::new(),
    }
}

#[test]
fn a_member_row_opens_the_profile_in_place_of_the_details() {
    let mut rt = open(ANNOUNCEMENTS);
    let user = members(&mut rt).remove(0);
    rt.click(&format!("member-{user}"));
    loaded(&mut rt);
    assert_eq!(profile(&rt).user_id, user);
    assert!(rt.state.view_state().details.is_none());
    assert!(!has_key(&rt, "details-modal"));
    press(&mut rt, Key::Escape, Mods::NONE);
    closed(&mut rt);
    // The focus is back in the message box the details were opened from.
    assert!(focused_key(&rt).is_some_and(|k| k.contains("composer")));
}

#[test]
fn the_dm_avatar_opens_the_card_and_message_closes_the_profile() {
    let mut rt = open_from_dm();
    assert_eq!(profile(&rt).user_id, BARBARA);
    assert!(rt.state.view_state().profile.is_none());
    rt.click("full-profile-message");
    assert_eq!(
        count(
            &rt,
            |c| matches!(c, Command::OpenDm { users } if users == &[BARBARA.to_string()])
        ),
        1
    );
    closed(&mut rt);
    assert_eq!(rt.state.view_state().selected.as_deref(), Some(BARBARA_DM));
}

#[test]
fn the_details_of_a_dm_open_the_profile() {
    let mut rt = open(BARBARA_DM);
    rt.click("header-name");
    wait(&mut rt, "the details", |s| s.view_state().details.is_some());
    settle(&mut rt);
    rt.click("details-full-profile");
    loaded(&mut rt);
    assert!(rt.state.view_state().details.is_none());
}

#[test]
fn a_group_member_opens_the_profile_after_the_group_closes() {
    let mut rt = open(HELP_DESK);
    rt.state.edit_view(|v| {
        let m = v.messages.last_mut().expect("a message");
        Arc::make_mut(m).spans = vec![slack_core::Span::GroupMention {
            id: "SDEMODSN".into(),
            name: "design".into(),
            is_self: false,
            style: Default::default(),
        }];
    });
    rt.invalidate();
    settle(&mut rt);
    rt.click(&slack_core::group_link("SDEMODSN"));
    wait(&mut rt, "the members", |s| {
        let g = s.view_state().group.as_ref();
        g.is_some_and(|g| matches!(&g.members, Loadable::Ready(r) if !r.is_empty()))
    });
    settle(&mut rt);
    let user = match &rt.state.view_state().group.as_ref().unwrap().members {
        Loadable::Ready(rows) => rows[0].user.clone(),
        _ => unreachable!(),
    };
    rt.click(&format!("member-{user}"));
    wait(&mut rt, "the full profile", |s| {
        s.view_state().full_profile.is_some()
    });
    settle(&mut rt);
    assert!(rt.state.view_state().group.is_none());
    assert_eq!(profile(&rt).user_id, user);
}

#[test]
fn copies_put_the_right_text_on_the_clipboard() {
    let mut rt = open_from_dm();
    let p = profile(&rt).clone();
    let email = p.contact.email.expect("an email");
    let phone = p.contact.phone.expect("a phone");
    let copied = |rt: &mut Runtime<State>, key: &str| {
        rt.click(key);
        settle(rt);
        rt.take_copy_request()
            .as_deref()
            .expect("copied")
            .to_string()
    };
    assert_eq!(copied(&mut rt, "full-profile-copy-email"), email);
    assert_eq!(copied(&mut rt, "full-profile-copy-phone"), phone);
    rt.click("full-profile-more");
    assert_eq!(copied(&mut rt, "full-profile-copy-name"), p.name);
    rt.click("full-profile-more");
    assert_eq!(copied(&mut rt, "full-profile-copy-id"), BARBARA);
    let here = rt.state.view_state().workspace_url.clone();
    rt.click("full-profile-more");
    assert_eq!(
        copied(&mut rt, "full-profile-copy-link"),
        slack_core::profile_url(&here, BARBARA).unwrap()
    );
    for toast in [
        "Email address copied",
        "Phone number copied",
        "Name copied",
        "Member ID copied",
        "Link copied",
    ] {
        assert_eq!(
            count(
                &rt,
                |c| matches!(c, Command::ShowToast { text } if text == toast)
            ),
            1
        );
    }
}

#[test]
fn links_open_the_browser_and_people_open_their_profile() {
    let mut rt = open_from_dm();
    let p = profile(&rt).clone();
    let link = p.fields.iter().find(|f| f.link.is_some()).expect("a link");
    let key = format!("full-profile-link-{}", link.id);
    rt.update(|_, tx| tx.scroll_into_view(key.clone()));
    settle(&mut rt);
    rt.click(&key);
    assert_eq!(rt.take_url_requests(), [link.link.clone().unwrap()]);
    let person = p
        .fields
        .iter()
        .find_map(|f| f.people.first())
        .expect("a person")
        .user
        .clone();
    rt.update(|_, tx| tx.scroll_into_view(format!("member-{person}")));
    settle(&mut rt);
    rt.click(&format!("member-{person}"));
    wait(&mut rt, "their profile", |s| {
        let p = s.view_state().full_profile.as_ref();
        p.is_some_and(|p| p.user_id == person)
    });
}

#[test]
fn a_failed_load_offers_to_try_again() {
    let mut rt = open_from_dm();
    rt.state.edit_view(|v| {
        let p = v.full_profile.as_mut().expect("a full profile");
        p.load = Loadable::Failed("Couldn't load the profile.".into());
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(has_text(&rt, "Couldn't load the profile."));
    let opens = |rt: &Runtime<State>| {
        count(
            rt,
            |c| matches!(c, Command::OpenFullProfile { user_id } if user_id == BARBARA),
        )
    };
    let before = opens(&rt);
    rt.click("full-profile-retry");
    assert_eq!(opens(&rt), before + 1);
}

#[test]
fn a_deactivated_person_cannot_be_messaged() {
    let mut rt = open_from_dm();
    rt.state.edit_view(|v| {
        let p = v.full_profile.as_mut().expect("a full profile");
        p.deleted = true;
        p.dm_available = false;
    });
    rt.invalidate();
    settle(&mut rt);
    rt.click("full-profile-message");
    assert_eq!(count(&rt, |c| matches!(c, Command::OpenDm { .. })), 0);
}

#[test]
fn escape_closes_the_profile_from_the_message_box_too() {
    let mut rt = open_from_dm();
    rt.click("composer-input");
    press(&mut rt, Key::Escape, Mods::NONE);
    closed(&mut rt);
}

#[test]
fn set_a_status_on_yourself_opens_the_status_dialog() {
    let mut rt = open(ANNOUNCEMENTS);
    members(&mut rt);
    let me = match &rt.state.view_state().details.as_ref().unwrap().members {
        Loadable::Ready(rows) => rows.iter().find(|r| r.is_self).map(|r| r.user.clone()),
        _ => None,
    };
    rt.click(&format!("member-{}", me.expect("you")));
    loaded(&mut rt);
    assert!(!has_key(&rt, "full-profile-message"));
    rt.click("full-profile-set-status");
    settle(&mut rt);
    assert!(has_key(&rt, "status-modal"));
    assert!(has_key(&rt, "profile-pane"));
}

#[test]
fn a_switch_of_workspace_leaves_the_profile_as_it_does_a_thread() {
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let mut rt = support::launch(state, true);
    wait(&mut rt, "the channels", |s| {
        s.view_state().selected.is_some()
    });
    rt.click(BARBARA_DM);
    wait(&mut rt, "the dm", |s| {
        s.view_state().selected.as_deref() == Some(BARBARA_DM)
    });
    settle(&mut rt);
    rt.click("header-avatar-button");
    wait(&mut rt, "the card", |s| s.view_state().profile.is_some());
    settle(&mut rt);
    rt.click("profile-full");
    loaded(&mut rt);
    rt.state.notification_clicked_in("TDEMO2", "", None);
    assert_eq!(count(&rt, |c| matches!(c, Command::CloseFullProfile)), 0);
}

/// From a name in a thread the profile takes the pane, the message box beside it stays usable,
/// and the reply typed before is there when the thread comes back.
#[test]
fn a_profile_takes_the_threads_place_and_the_reply_draft_stays() {
    let mut rt = open(ANNOUNCEMENTS);
    let root = rt.state.view_state().messages.iter();
    let root = { root }.rfind(|m| m.author_id.is_some());
    let root = root.expect("a message").ts.clone();
    let thread = Command::OpenThread {
        channel: ANNOUNCEMENTS.into(),
        ts: root.clone(),
    };
    let open_thread = |rt: &mut Runtime<State>| {
        rt.state.send(thread.clone());
        wait(rt, "the thread", |s| s.view_state().thread.is_some());
        settle(rt);
    };
    open_thread(&mut rt);
    type_text(&mut rt, "half a reply");
    assert_eq!(rt.state.thread_composer_text(), "half a reply");
    rt.click(&format!("author-thread-{root}"));
    wait(&mut rt, "the card", |s| s.view_state().profile.is_some());
    settle(&mut rt);
    rt.click("profile-full");
    loaded(&mut rt);
    assert!(rt.state.view_state().thread.is_none());
    assert!(!has_key(&rt, "thread-header"));
    rt.click("composer-input");
    type_text(&mut rt, "beside it");
    assert!(has_text(&rt, "beside it"));
    assert!(has_key(&rt, "profile-pane"));

    open_thread(&mut rt);
    assert!(rt.state.view_state().full_profile.is_none());
    assert!(!has_key(&rt, "profile-pane"));
    assert_eq!(rt.state.thread_composer_text(), "half a reply");
    assert!(rt.state.right_pane_is_open());

    rt.click(&format!("author-thread-{root}"));
    wait(&mut rt, "the card", |s| s.view_state().profile.is_some());
    settle(&mut rt);
    rt.click("profile-full");
    loaded(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    closed(&mut rt);
    assert!(rt.state.view_state().thread.is_none());
    assert!(!has_key(&rt, "thread-header"));
}

/// The reply box's suggestions go with its thread: Esc closes the profile that took the pane,
/// and the channel behind is not marked read.
#[test]
fn suggestions_left_in_a_reply_box_do_not_take_the_profiles_escape() {
    let mut rt = open(ANNOUNCEMENTS);
    let root = rt.state.view_state().messages.iter();
    let root = { root }.rfind(|m| m.author_id.is_some());
    let root = root.expect("a message").ts.clone();
    rt.state.send(Command::OpenThread {
        channel: ANNOUNCEMENTS.into(),
        ts: root.clone(),
    });
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    settle(&mut rt);
    rt.click("thread-composer-input");
    type_text(&mut rt, "@");
    wait(&mut rt, "the suggestions", |s| {
        s.autocomplete_list().is_some()
    });
    rt.click(&format!("author-thread-{root}"));
    wait(&mut rt, "the card", |s| s.view_state().profile.is_some());
    settle(&mut rt);
    rt.click("profile-full");
    loaded(&mut rt);
    assert!(!has_key(&rt, "autocomplete"));
    escape_closes_it(&mut rt);
}

/// With a profile in the pane the details give their focus back to the message box when a member
/// takes the pane over.
#[test]
fn a_member_row_over_an_open_profile_gives_the_focus_back() {
    let mut rt = open(ANNOUNCEMENTS);
    let users = members(&mut rt);
    rt.click(&format!("member-{}", users[0]));
    loaded(&mut rt);
    rt.click("composer-input");
    members(&mut rt);
    rt.click(&format!("member-{}", users[1]));
    wait(&mut rt, "the other profile", |s| {
        let p = s.view_state().full_profile.as_ref();
        p.is_some_and(|p| p.user_id == users[1]) && s.view_state().details.is_none()
    });
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}

/// In a narrow window the profile covers the channel: the hidden message box takes no text and
/// no file, Esc closes the profile and the box has the keys and Cmd+O again.
#[test]
fn a_profile_covering_the_channel_leaves_the_message_box_alone() {
    let mut rt = open_from_dm();
    rt.click("composer-input");
    rt.set_viewport((1000.0, 800.0), 1.0);
    settle(&mut rt);
    assert!(has_key(&rt, "thread-main"), "it covers");
    type_text(&mut rt, "unseen");
    assert_eq!(rt.state.composer_text(), "");
    press(&mut rt, Key::Command('o'), Mods::CMD);
    assert!(rt.file_dialog().is_none());
    press(&mut rt, Key::Escape, Mods::NONE);
    closed(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    type_text(&mut rt, "seen");
    assert_eq!(rt.state.composer_text(), "seen");
    press(&mut rt, Key::Command('o'), Mods::CMD);
    assert!(rt.file_dialog().is_some());
}

#[test]
fn cmd_j_leaves_the_files_tab_under_a_covering_profile() {
    let mut rt = open_from_dm();
    rt.click("header-tab-files");
    wait(&mut rt, "the files tab", |s| {
        s.view_state().channel_tab == ChannelTab::Files
    });
    rt.set_viewport((1000.0, 800.0), 1.0);
    settle(&mut rt);
    assert!(has_key(&rt, "thread-main"), "it covers");
    rt.state.record_commands();
    press(&mut rt, Key::Command('j'), Mods::CMD);
    assert!(rt.state.sent_commands().is_empty());
}

const CMD_SHIFT: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};

/// `@` in the focused box, until its suggestions show.
fn suggest(rt: &mut Runtime<State>) {
    type_text(rt, "@");
    wait(rt, "the suggestions", |s| s.autocomplete_list().is_some());
}

/// Esc with `composer-input` empty or not the focus: the profile's to take, not a hidden list's.
fn escape_closes_it(rt: &mut Runtime<State>) {
    rt.state.record_commands();
    press(rt, Key::Escape, Mods::NONE);
    let marked = |c: &Command| matches!(c, Command::MarkRead { .. });
    assert!(
        !rt.state.sent_commands().iter().any(marked),
        "Esc fell through to the channel"
    );
    closed(rt);
}

#[test]
fn a_closed_new_message_keeps_no_hold_on_escape() {
    let mut rt = open(BARBARA_DM);
    press(&mut rt, Key::Command('n'), Mods::CMD);
    settle(&mut rt);
    rt.click("composer-input");
    suggest(&mut rt);
    rt.click("new-message-to");
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "new-message-to"));
    rt.click("header-avatar-button");
    wait(&mut rt, "the card", |s| s.view_state().profile.is_some());
    settle(&mut rt);
    rt.click("profile-full");
    loaded(&mut rt);
    rt.click("composer-input");
    escape_closes_it(&mut rt);
}

#[test]
fn a_list_behind_the_people_view_does_not_take_escape() {
    let mut rt = open(ANNOUNCEMENTS);
    rt.click("composer-input");
    suggest(&mut rt);
    press(&mut rt, Key::Command('e'), CMD_SHIFT);
    wait(&mut rt, "the people", |s| {
        let v = s.view_state().view.as_ref();
        v.and_then(|v| v.people())
            .is_some_and(|p| p.people.len() > 2)
    });
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    loaded(&mut rt);
    escape_closes_it(&mut rt);
    assert_eq!(rt.state.composer_text(), "@");
}

#[test]
fn a_list_under_a_covering_profile_does_not_take_escape() {
    let mut rt = open(BARBARA_DM);
    rt.set_viewport((1000.0, 800.0), 1.0);
    settle(&mut rt);
    rt.click("composer-input");
    suggest(&mut rt);
    rt.click("header-avatar-button");
    wait(&mut rt, "the card", |s| s.view_state().profile.is_some());
    settle(&mut rt);
    rt.click("profile-full");
    loaded(&mut rt);
    assert!(has_key(&rt, "thread-main"), "it covers");
    assert!(!has_key(&rt, "autocomplete"));
    escape_closes_it(&mut rt);
    assert_eq!(rt.state.composer_text(), "@");
}

#[test]
fn the_full_profiles_vip_button_adds_and_removes_and_is_not_on_yourself() {
    let mut rt = open_from_dm();
    let vip = |s: &State| s.view_state().full_profile.as_ref().map(|p| p.vip);
    rt.click("full-profile-vip");
    wait(&mut rt, "added", |s| vip(s) == Some(true));
    rt.click("full-profile-vip");
    wait(&mut rt, "removed", |s| vip(s) == Some(false));
    support::lock_vips(&mut rt.state);
    rt.invalidate();
    settle(&mut rt);
    assert!(!has_key(&rt, "full-profile-vip"));
    assert!(!has_key(&rt, "full-profile-vip-tag"));

    rt.click("rail-self");
    settle(&mut rt);
    rt.click("profile-menu-profile");
    wait(&mut rt, "your profile", |s| {
        let p = s.view_state().full_profile.as_ref();
        p.is_some_and(|p| p.is_self)
    });
    assert!(!has_key(&rt, "full-profile-vip"));
}

#[test]
fn escape_clears_the_files_search_before_it_closes_the_profile() {
    let mut rt = open_from_dm();
    rt.click("rail-tile-Files");
    wait(&mut rt, "the Files view", |s| {
        (s.view_state().view.as_ref()).is_some_and(|d| d.files().is_some())
    });
    settle(&mut rt);
    assert!(has_key(&rt, "profile-pane"));
    rt.click("files-find");
    type_text(&mut rt, "log");
    rt.state.record_commands();
    press(&mut rt, Key::Escape, Mods::NONE);
    let closes = |c: &Command| matches!(c, Command::CloseFullProfile);
    assert!(
        !rt.state.sent_commands().iter().any(closes),
        "the text first"
    );
    press(&mut rt, Key::Escape, Mods::NONE);
    closed(&mut rt);
}
