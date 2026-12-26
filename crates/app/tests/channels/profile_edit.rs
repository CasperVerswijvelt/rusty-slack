//! Editing your own profile, in a dialog over your profile pane. Headless, on demo data, where you are
//! UDEMO0 and custom fields can be edited.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, EditForm, FieldId, FullProfileView, Loadable};
use support::{
    count, demo_runtime_keys, focused_key, has_key, has_text, press, settle, type_text, wait,
    wait_sent,
};

const TITLE: &str = "profile-edit-title";
const NAME: &str = "profile-edit-full-name";

fn profile(rt: &Runtime<State>) -> &FullProfileView {
    rt.state
        .view_state()
        .full_profile
        .as_ref()
        .expect("a full profile")
}

/// Your profile from the rail's menu, then "Edit profile".
fn open_edit(rt: &mut Runtime<State>) {
    rt.click("rail-self");
    settle(rt);
    rt.click("profile-menu-profile");
    wait(rt, "your profile", |s| {
        let p = s.view_state().full_profile.as_ref();
        p.is_some_and(|p| p.load == Loadable::Ready(()) && !p.fields.is_empty())
    });
    rt.click("full-profile-edit");
    settle(rt);
}

fn editing() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "the channels", |s| {
        s.view_state().selected.is_some()
    });
    open_edit(&mut rt);
    assert!(has_key(&rt, NAME));
    rt
}

fn form(rt: &Runtime<State>) -> EditForm {
    profile(rt).edit_form().expect("your form")
}

fn custom(rt: &Runtime<State>, label: &str) -> String {
    let f = form(rt);
    let field = f.fields.iter().find(|f| f.label == label);
    let Some(FieldId::Custom(id)) = field.map(|f| f.id.clone()) else {
        panic!("no custom field {label}");
    };
    format!("profile-edit-{id}")
}

fn typed(rt: &Runtime<State>, key: &str) -> String {
    rt.state.profile_edit_text(key).expect(key).to_string()
}

/// Replaces the text of the field `key`.
fn retype(rt: &mut Runtime<State>, key: &str, text: &str) {
    rt.click(key);
    press(rt, Key::Command('a'), Mods::CMD);
    if text.is_empty() {
        press(rt, Key::Backspace, Mods::NONE);
    } else {
        type_text(rt, text);
    }
    assert_eq!(typed(rt, key), text);
}

fn saves(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::SaveProfile(_)))
}

fn saved(rt: &mut Runtime<State>) {
    wait(rt, "the view again", |s| {
        s.view_state().full_profile.is_some() && s.profile_edit_text(NAME).is_none()
    });
}

fn outside(rt: &mut Runtime<State>) {
    rt.pointer_move(5.0, 5.0);
    rt.pointer_down(5.0, 5.0);
    rt.pointer_up(5.0, 5.0);
    settle(rt);
}

#[test]
fn saving_shows_the_new_name_in_the_dialog_and_in_your_messages() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "the channels", |s| {
        s.view_state().selected.is_some()
    });
    settle(&mut rt);
    type_text(&mut rt, "mine");
    press(&mut rt, Key::Enter, Mods::NONE);
    let ts = wait_sent(&mut rt, "mine", |s| &s.view_state().messages);
    open_edit(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(NAME));
    retype(&mut rt, NAME, "Yara Demo");
    retype(&mut rt, "profile-edit-display-name", "Yara Demo");
    press(&mut rt, Key::Enter, Mods::NONE);
    saved(&mut rt);
    assert_eq!(profile(&rt).name, "Yara Demo");
    assert_eq!(focused_key(&rt).as_deref(), Some("full-profile-edit"));
    let mine = (rt.state.view_state().messages.iter()).find(|m| m.ts == ts);
    assert_eq!(mine.expect("your message").author, "Yara Demo");
    assert_eq!(
        count(
            &rt,
            |c| matches!(c, Command::ShowToast { text } if text == "Profile saved")
        ),
        1
    );
}

#[test]
fn a_refused_save_keeps_the_text_and_says_why() {
    let mut rt = editing();
    retype(&mut rt, "profile-edit-display-name", "slackbot");
    rt.click("profile-edit-save");
    wait(&mut rt, "the refusal", |s| {
        let p = s.view_state().full_profile.as_ref();
        p.is_some_and(|p| matches!(p.save, slack_core::SaveState::Failed(_)))
    });
    assert!(has_key(&rt, "profile-edit-failed"));
    assert_eq!(typed(&rt, "profile-edit-display-name"), "slackbot");
}

#[test]
fn a_change_of_you_elsewhere_leaves_the_open_form_alone() {
    let mut rt = editing();
    retype(&mut rt, NAME, "Half typed");
    let title = typed(&rt, TITLE);
    let mut elsewhere = form(&rt);
    elsewhere.set(&FieldId::Title, "Changed on the phone");
    rt.state.send(Command::SaveProfile(elsewhere));
    wait(&mut rt, "the new title", |s| {
        let p = s.view_state().full_profile.as_ref();
        p.is_some_and(|p| p.title.as_deref() == Some("Changed on the phone"))
    });
    assert_eq!(typed(&rt, NAME), "Half typed");
    assert_eq!(typed(&rt, TITLE), title);
}

#[test]
fn escape_drops_the_changes_and_a_click_outside_keeps_a_changed_form() {
    let mut rt = editing();
    let before = typed(&rt, NAME);
    retype(&mut rt, NAME, "Dropped");
    outside(&mut rt);
    assert!(has_key(&rt, "full-profile-dialog"));
    assert_eq!(typed(&rt, NAME), "Dropped");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "full-profile-dialog"));
    assert!(has_key(&rt, "profile-pane"));
    assert_eq!(saves(&rt), 0);
    rt.click("full-profile-edit");
    settle(&mut rt);
    assert_eq!(typed(&rt, NAME), before);
    // Unchanged: a click outside closes the dialog, and the pane stays.
    outside(&mut rt);
    assert!(!has_key(&rt, "full-profile-dialog"));
    assert!(has_key(&rt, "profile-pane"));
}

#[test]
fn a_read_only_person_field_shows_the_name() {
    let rt = editing();
    let manager = profile(&rt).fields.iter().find(|f| f.label == "Manager");
    let manager = manager.expect("a manager");
    assert!(has_text(&rt, &manager.text), "{}", manager.text);
    assert!(!has_text(&rt, &manager.people[0].user));
}

#[test]
fn nothing_is_sent_without_a_change_or_with_an_error() {
    let mut rt = editing();
    press(&mut rt, Key::Enter, Mods::NONE);
    rt.click("profile-edit-save");
    retype(&mut rt, NAME, "");
    press(&mut rt, Key::Enter, Mods::NONE);
    rt.click("profile-edit-save");
    assert!(has_key(&rt, &format!("{NAME}-error")));
    assert_eq!(saves(&rt), 0);
}

#[test]
fn a_second_enter_sends_nothing_more() {
    let mut rt = editing();
    retype(&mut rt, TITLE, "Once");
    press(&mut rt, Key::Enter, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(saves(&rt), 1);
    saved(&mut rt);
    assert_eq!(profile(&rt).title.as_deref(), Some("Once"));
}

#[test]
fn the_demo_saves_custom_fields() {
    let mut rt = editing();
    let department = custom(&rt, "Department");
    let website = custom(&rt, "Website");
    let next = {
        let f = form(&rt);
        let d = f.fields.iter().find(|f| f.label == "Department").unwrap();
        let next = d.options.iter().position(|o| *o != d.value).unwrap();
        (next, d.options[next].clone())
    };
    rt.click(&department);
    settle(&mut rt);
    rt.click(&format!("profile-edit-option-{}", next.0 + 1));
    settle(&mut rt);
    assert_eq!(typed(&rt, &department), next.1);
    retype(&mut rt, &website, "example.com/new");
    rt.click("profile-edit-save");
    saved(&mut rt);
    let p = profile(&rt);
    assert!(p.fields.iter().any(|f| f.text == next.1));
    let link = p.fields.iter().find_map(|f| f.link.as_deref()).unwrap();
    assert!(link.ends_with("example.com/new"), "{link}");
}

/// Saves `name` as the display name and closes the dialog before the answer is taken.
fn save_and_close(rt: &mut Runtime<State>, name: &str) {
    retype(rt, "profile-edit-display-name", name);
    rt.click("profile-edit-save");
    rt.click("full-profile-edit-close");
}

fn told(rt: &mut Runtime<State>, words: &str) {
    wait(rt, words, |s| {
        let toast = s.view_state().toast.as_ref();
        toast.is_some_and(|t| t.text == words)
    });
}

const RESERVED: &str = "That name is reserved. Choose another.";

#[test]
fn a_refused_save_is_told_after_the_dialog_closes() {
    let mut rt = editing();
    save_and_close(&mut rt, "slackbot");
    told(&mut rt, RESERVED);
}

#[test]
fn a_refused_save_is_told_when_the_dialog_opens_again_first() {
    let mut rt = editing();
    save_and_close(&mut rt, "slackbot");
    // The closed dialog, without taking core's answer yet.
    let mut closed = rt.state.view_state().clone();
    closed.full_profile = None;
    rt.state.publish_view(std::sync::Arc::new(closed));
    rt.invalidate();
    settle(&mut rt);
    rt.click("rail-self");
    settle(&mut rt);
    rt.click("profile-menu-profile");
    told(&mut rt, RESERVED);
}

#[test]
fn a_refused_save_is_told_in_the_workspace_switched_to() {
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let mut rt = support::launch(state, true);
    wait(&mut rt, "the channels", |s| {
        s.view_state().selected.is_some()
    });
    open_edit(&mut rt);
    retype(&mut rt, "profile-edit-display-name", "slackbot");
    rt.click("profile-edit-save");
    rt.state.notification_clicked_in("TDEMO2", "CNWLGEN", None);
    told(&mut rt, RESERVED);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
}

#[test]
fn a_form_already_left_does_not_take_the_focus_later() {
    let mut rt = editing();
    retype(&mut rt, TITLE, "Later");
    press(&mut rt, Key::Enter, Mods::NONE);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    // Elsewhere in the dialog by the time the answer comes.
    press(&mut rt, Key::Tab, Mods::NONE);
    let at = focused_key(&rt);
    assert_ne!(at.as_deref(), Some("full-profile-edit"));
    told(&mut rt, "Profile saved");
    assert_eq!(focused_key(&rt), at);
}

/// The keys Tab goes through from the first field, once around.
fn tab_stops(rt: &mut Runtime<State>) -> Vec<String> {
    rt.click(NAME);
    let mut stops = vec![NAME.to_string()];
    loop {
        press(rt, Key::Tab, Mods::NONE);
        let key = focused_key(rt).expect("a focus");
        if key == NAME {
            return stops;
        }
        assert!(stops.len() < 20, "{stops:?}");
        stops.push(key);
    }
}

#[test]
fn tab_goes_through_the_fields_and_skips_the_locked_ones() {
    let mut rt = editing();
    let manager = custom(&rt, "Manager");
    let department = custom(&rt, "Department");
    let stops = tab_stops(&mut rt);
    assert_eq!(
        stops[..4],
        [
            NAME,
            "profile-edit-display-name",
            TITLE,
            "profile-edit-phone"
        ]
    );
    assert!(stops.contains(&department), "{stops:?}");
    assert!(!stops.contains(&manager), "{stops:?}");
    assert_eq!(
        stops[stops.len() - 2..],
        ["profile-edit-cancel", "full-profile-edit-close"]
    );

    // As on a real account: no custom field takes the focus.
    rt.state.lock_custom_profile_fields();
    rt.invalidate();
    settle(&mut rt);
    let stops = tab_stops(&mut rt);
    assert_eq!(
        stops,
        [
            NAME,
            "profile-edit-display-name",
            TITLE,
            "profile-edit-phone",
            "profile-edit-cancel",
            "full-profile-edit-close"
        ]
    );
    rt.click(&department);
    assert_ne!(focused_key(&rt).as_deref(), Some(department.as_str()));
}
