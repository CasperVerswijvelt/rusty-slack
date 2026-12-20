//! The conversation details modal (phase 8 T9a): open, About edits, Settings and the confirms.
//! Headless, on the main demo (you may do everything there).

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, DetailsTab, Level};
use support::{count, demo_runtime_keys, has_key, has_text, press, settle, type_text, wait};

/// `#random`: not #general, so it can be renamed, left and archived.
const RANDOM: &str = "CDEMORND";
const SHIFT_CMD: Mods = Mods {
    shift: true,
    ..Mods::CMD
};

fn ready() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.click(RANDOM);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(RANDOM)
    });
    rt
}

/// Cmd+Shift+I, then until Slack's facts and permissions are in.
fn open(rt: &mut Runtime<State>) {
    press(rt, Key::Command('i'), SHIFT_CMD);
    loaded(rt);
}

fn loaded(rt: &mut Runtime<State>) {
    wait(rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.loaded)
    });
}

fn settings(rt: &mut Runtime<State>) {
    rt.click("details-tab-settings");
    wait(rt, "the settings tab", |s| {
        s.view_state()
            .details
            .as_ref()
            .is_some_and(|d| d.tab == DetailsTab::Settings)
    });
}

#[test]
fn cmd_shift_i_opens_details() {
    let mut rt = ready();
    assert!(!has_key(&rt, "details-modal"));
    open(&mut rt);
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::OpenDetails {
            conversation: RANDOM.into(),
            tab: DetailsTab::About
        })
    );
    assert!(has_key(&rt, "details-modal"));
    assert!(has_text(&rt, "#random"));
    assert!(has_key(&rt, "details-edit-topic"), "allowed, so Edit shows");
    // Members and Integrations wait for T9b: their tabs are disabled.
    rt.click("details-tab-members");
    assert_eq!(count(&rt, |c| matches!(c, Command::SetDetailsTab(_))), 0);
    // Esc closes it.
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(count(&rt, |c| *c == Command::CloseDetails), 1);
    wait(&mut rt, "it closed", |s| s.view_state().details.is_none());
    assert!(!has_key(&rt, "details-modal"));
}

#[test]
fn header_name_opens_details() {
    let mut rt = ready();
    rt.click("header-name");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::OpenDetails {
            conversation: RANDOM.into(),
            tab: DetailsTab::About
        })
    );
    loaded(&mut rt);
    assert!(has_key(&rt, "details-modal"));
    // Settings is a working tab.
    settings(&mut rt);
    assert!(has_key(&rt, "details-level-mute"));
}

#[test]
fn edit_topic_saves() {
    let mut rt = ready();
    open(&mut rt);
    let old = rt
        .state
        .view_state()
        .details
        .as_ref()
        .unwrap()
        .topic
        .clone();
    rt.click("details-edit-topic");
    rt.frame(1.0 / 60.0);
    assert!(has_key(&rt, "form-modal"), "the edit dialog stacks on it");
    assert_eq!(rt.state.form_field_text(), old);
    type_text(&mut rt, " now");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::SetTopic {
            conversation: RANDOM.into(),
            topic: format!("{old} now")
        })
    );
    settle(&mut rt);
    assert!(!has_key(&rt, "form-modal"));
    assert!(has_key(&rt, "details-modal"), "the details stay");
    wait(&mut rt, "the topic", |s| {
        s.view_state()
            .details
            .as_ref()
            .is_some_and(|d| d.topic.ends_with(" now"))
    });
}

#[test]
fn rename_shows_error_copy() {
    let mut rt = ready();
    open(&mut rt);
    rt.click("details-edit-name");
    rt.frame(1.0 / 60.0);
    assert!(has_text(&rt, "Rename this channel"));
    // Unchanged: Save Changes waits.
    rt.click("form-submit");
    assert_eq!(count(&rt, |c| matches!(c, Command::Rename { .. })), 0);
    type_text(&mut rt, "!");
    assert_eq!(
        rt.state.form_field_text(),
        "random!",
        "typed as Slack takes it"
    );
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::Rename {
            conversation: RANDOM.into(),
            name: "random!".into()
        })
    );
    wait(&mut rt, "the refusal", |s| {
        s.view_state()
            .details
            .as_ref()
            .is_some_and(|d| d.error.is_some())
    });
    assert!(has_key(&rt, "form-error"));
    assert!(has_text(
        &rt,
        "Channel names can’t support special characters (i.e. !#$%&)."
    ));
    assert!(has_key(&rt, "form-modal"), "the form stays open");
}

#[test]
fn settings_level_sets_channel_level() {
    let mut rt = ready();
    open(&mut rt);
    settings(&mut rt);
    let level = rt.state.view_state().details.as_ref().unwrap().notify.level;
    let (key, want) = if level == Level::Everything {
        ("details-level-mentions", Level::Mentions)
    } else {
        ("details-level-all", Level::Everything)
    };
    rt.click(key);
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::SetChannelLevel {
            channel: RANDOM.into(),
            level: want
        })
    );
}

#[test]
fn settings_mute_mutes() {
    let mut rt = ready();
    open(&mut rt);
    settings(&mut rt);
    // The row toggles: it mutes what is not muted and unmutes what is.
    let muted = rt.state.view_state().details.as_ref().unwrap().notify.muted;
    rt.click("details-level-mute");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::SetMuted {
            channel: RANDOM.into(),
            muted: !muted
        })
    );
}

#[test]
fn archive_confirm_archives() {
    let mut rt = ready();
    open(&mut rt);
    settings(&mut rt);
    rt.click("details-archive");
    rt.frame(1.0 / 60.0);
    assert!(has_text(&rt, "Archive this channel?"));
    assert!(has_text(
        &rt,
        "No one will be able to send messages to the channel"
    ));
    assert_eq!(count(&rt, |c| matches!(c, Command::Archive { .. })), 0);
    // Cancel asks nothing.
    rt.click("details-confirm-cancel");
    settle(&mut rt);
    assert!(!has_key(&rt, "details-confirm"));
    rt.click("details-archive");
    rt.frame(1.0 / 60.0);
    rt.click("details-confirm-ok");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::Archive {
            conversation: RANDOM.into()
        })
    );
    wait(&mut rt, "archived", |s| {
        s.view_state()
            .details
            .as_ref()
            .is_some_and(|d| d.is_archived)
    });
}

#[test]
fn leave_private_confirms() {
    let mut rt = ready();
    open(&mut rt);
    // The demo has no private channel with you in it: show this one as private.
    rt.state
        .edit_view(|v| v.details.as_mut().unwrap().is_private = true);
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.click("details-leave");
    rt.frame(1.0 / 60.0);
    assert!(has_text(&rt, "Leave #random"));
    assert!(has_text(
        &rt,
        "When you leave a private channel, you’ll no longer be able to see any of its messages. To rejoin this channel later, you’ll need to be invited."
    ));
    assert_eq!(count(&rt, |c| matches!(c, Command::Leave { .. })), 0);
    rt.click("details-confirm-ok");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::Leave {
            channel: RANDOM.into()
        })
    );
}
