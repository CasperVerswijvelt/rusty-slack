//! The conversation details modal (phase 8 T9a): open, About edits, Settings and the confirms.
//! Headless, on the main demo (you may do everything there).

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{ChannelAdminCommand, Command, DetailsTab, Level, Loadable, MemberRow};
use support::{
    count, demo_runtime_keys, focused_key, has_key, has_text, press, settle, type_text, wait,
};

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

/// The form closes over the open details: typing must not reach the hidden channel composer.
#[test]
fn saving_topic_keeps_focus_in_details() {
    let mut rt = ready();
    open(&mut rt);
    let before = rt.state.composer_text().to_string();
    rt.click("details-edit-topic");
    rt.frame(1.0 / 60.0);
    type_text(&mut rt, " now");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "form-modal"));
    assert!(has_key(&rt, "details-modal"));
    assert!(!rt.state.composer_focused(), "the composer is hidden below");
    type_text(&mut rt, "zzz");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.composer_text(), before);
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
    // A radio: picking Mute and hide mutes, whatever the state was.
    rt.click("details-level-mute");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::SetMuted {
            channel: RANDOM.into(),
            muted: true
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
    assert!(has_key(&rt, "details-confirm"));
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
fn unarchive_asks_first_and_sends_one_command() {
    let unarchives = |rt: &Runtime<State>| {
        count(rt, |c| {
            matches!(
                c,
                Command::ChannelAdmin(ChannelAdminCommand::Unarchive { .. })
            )
        })
    };
    let archived = |rt: &mut Runtime<State>, want: bool| {
        wait(rt, "archived or not", |s| {
            let details = s.view_state().details.as_ref();
            details.is_some_and(|d| d.is_archived == want)
        });
    };
    let mut rt = ready();
    open(&mut rt);
    settings(&mut rt);
    rt.click("details-archive");
    rt.frame(1.0 / 60.0);
    rt.click("details-confirm-ok");
    archived(&mut rt, true);
    // Where Archive was.
    assert!(!has_key(&rt, "details-archive"));
    rt.click("details-unarchive");
    rt.frame(1.0 / 60.0);
    assert!(has_key(&rt, "details-confirm"));
    assert_eq!(unarchives(&rt), 0);
    rt.click("details-confirm-ok");
    assert_eq!(unarchives(&rt), 1);
    archived(&mut rt, false);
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
    assert!(has_key(&rt, "details-confirm"));
    assert_eq!(count(&rt, |c| matches!(c, Command::Leave { .. })), 0);
    rt.click("details-confirm-ok");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::Leave {
            channel: RANDOM.into()
        })
    );
}

fn tab(rt: &mut Runtime<State>, key: &str, want: DetailsTab) {
    rt.click(key);
    wait(rt, "the tab", |s| {
        s.view_state().details.as_ref().is_some_and(|d| {
            d.tab == want
                && match want {
                    DetailsTab::Members => matches!(d.members, Loadable::Ready(_)),
                    DetailsTab::Integrations => matches!(d.integrations, Loadable::Ready(_)),
                    _ => true,
                }
        })
    });
}

fn members(rt: &Runtime<State>) -> Vec<MemberRow> {
    match &rt.state.view_state().details.as_ref().unwrap().members {
        Loadable::Ready(rows) => rows.clone(),
        other => panic!("members not ready: {other:?}"),
    }
}

#[test]
fn members_tab_lists_and_filters() {
    let mut rt = ready();
    open(&mut rt);
    tab(&mut rt, "details-tab-members", DetailsTab::Members);
    let all = members(&rt);
    assert!(all.len() > 2);
    assert!(has_key(&rt, "details-member-search"));
    assert!(has_key(&rt, "details-add-people"));
    for m in &all {
        assert!(has_key(&rt, &format!("member-{}", m.user)), "{}", m.name);
    }
    // Typing filters through core, not here.
    rt.click("details-member-search");
    let other = all.iter().find(|m| !m.is_self).unwrap().clone();
    type_text(&mut rt, &other.name.to_lowercase());
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::SetMemberQuery {
            query: other.name.to_lowercase()
        })
    );
    wait(&mut rt, "the filter", |s| {
        s.view_state()
            .details
            .as_ref()
            .is_some_and(|d| matches!(&d.members, Loadable::Ready(r) if r.len() < all.len()))
    });
    assert!(has_key(&rt, &format!("member-{}", other.user)));
    assert!(!has_key(&rt, &format!("member-{}", all[0].user)) || all[0].user == other.user);
    // No match: a line says so.
    type_text(&mut rt, "zzzzqq");
    wait(&mut rt, "no match", |s| {
        s.view_state()
            .details
            .as_ref()
            .is_some_and(|d| matches!(&d.members, Loadable::Ready(r) if r.is_empty()))
    });
    assert!(has_key(&rt, "details-members-note"));
}

#[test]
fn a_pasted_list_is_picked_and_waits_for_add() {
    let mut rt = ready();
    // Ken is not in #engineering.
    rt.click("CDEMOENG");
    wait(&mut rt, "#engineering", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    open(&mut rt);
    tab(&mut rt, "details-tab-members", DetailsTab::Members);
    rt.click("details-add-people");
    rt.frame(1.0 / 60.0);
    rt.paste("ken@example.com; nobody at all");
    rt.frame(1.0 / 60.0);
    wait(&mut rt, "looked up", |s| {
        s.view_state().add_people_many.is_some()
    });
    rt.update(|s, tx| s.wake_refresh(tx, false));
    settle(&mut rt);
    let found = rt.state.view_state().add_people_many.clone().unwrap();
    assert_eq!(found.rest, "nobody at all");
    let ids: Vec<String> = found.added.iter().map(|p| p.id.clone()).collect();
    assert_eq!(ids.len(), 1);
    assert_eq!(focused_key(&rt).as_deref(), Some("add-people-field"));
    // Picked, and the dialog still open: nobody is added yet.
    assert_eq!(rt.state.add_people_picked(), Some(ids));
}

#[test]
fn a_paste_during_a_lookup_is_looked_up_after_it() {
    let mut rt = ready();
    rt.click("CDEMOENG");
    wait(&mut rt, "#engineering", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    open(&mut rt);
    tab(&mut rt, "details-tab-members", DetailsTab::Members);
    rt.click("details-add-people");
    rt.frame(1.0 / 60.0);
    // Nothing takes the first answer between the two.
    rt.paste("ken@example.com; zed");
    rt.frame(1.0 / 60.0);
    rt.paste("Maggie; qq");
    // The app takes the first answer, which starts the second lookup.
    wait(&mut rt, "the first lookup", |s| {
        s.view_state().add_people_many.is_some()
    });
    wait(&mut rt, "both looked up", |s| {
        let many = s.view_state().add_people_many.as_ref();
        many.is_some_and(|m| m.rest == "zed, qq")
    });
    settle(&mut rt);
    let picked = rt.state.add_people_picked().unwrap_or_default();
    assert_eq!(picked, ["UDEMO5", "UDEMO4"]);
}

#[test]
fn add_people_invites_selected() {
    let mut rt = ready();
    open(&mut rt);
    tab(&mut rt, "details-tab-members", DetailsTab::Members);
    rt.click("details-add-people");
    rt.frame(1.0 / 60.0);
    assert!(has_key(&rt, "add-people-modal"));
    assert_eq!(focused_key(&rt).as_deref(), Some("add-people-field"));
    // Add waits for a person.
    rt.click("add-people-add");
    assert_eq!(count(&rt, |c| matches!(c, Command::Invite { .. })), 0);
    let mut picked = Vec::new();
    for query in ["a", "e"] {
        type_text(&mut rt, query);
        let known = picked.clone();
        wait(&mut rt, "the people", move |s| {
            s.view_state()
                .add_people
                .iter()
                .any(|p| !p.already_member && !known.contains(&p.person.id))
        });
        let id = rt
            .state
            .view_state()
            .add_people
            .iter()
            .find(|p| !p.already_member && !picked.contains(&p.person.id))
            .unwrap()
            .person
            .id
            .clone();
        rt.click(&format!("add-people-person-{id}"));
        picked.push(id);
        assert_eq!(rt.state.add_people_picked(), Some(picked.clone()));
    }
    rt.click("add-people-add");
    assert_eq!(
        rt.state
            .sent_commands()
            .iter()
            .rev()
            .find(|c| matches!(c, Command::Invite { .. })),
        Some(&Command::Invite {
            conversation: RANDOM.into(),
            users: picked
        })
    );
    settle(&mut rt);
    assert!(!has_key(&rt, "add-people-modal"));
    assert!(has_key(&rt, "details-modal"), "the details stay");
}

#[test]
fn remove_from_channel_removes() {
    let mut rt = ready();
    open(&mut rt);
    tab(&mut rt, "details-tab-members", DetailsTab::Members);
    let all = members(&rt);
    let me = all.iter().find(|m| m.is_self).unwrap();
    assert!(!me.can_remove);
    assert!(
        !has_key(&rt, &format!("member-more-{}", me.user)),
        "never yourself"
    );
    let target = all
        .iter()
        .find(|m| m.can_remove)
        .expect("a removable member")
        .clone();
    rt.click(&format!("member-more-{}", target.user));
    rt.frame(1.0 / 60.0);
    assert!(has_key(&rt, "member-menu"));
    let removes = |rt: &Runtime<State>| count(rt, |c| matches!(c, Command::Remove { .. }));
    rt.click("member-remove");
    rt.frame(1.0 / 60.0);
    // Slack asks first; Cancel removes nobody.
    assert!(has_key(&rt, "details-confirm"));
    assert_eq!(removes(&rt), 0);
    rt.click("details-confirm-cancel");
    rt.frame(1.0 / 60.0);
    assert!(!has_key(&rt, "details-confirm"));
    assert_eq!(removes(&rt), 0);
    rt.click(&format!("member-more-{}", target.user));
    rt.frame(1.0 / 60.0);
    rt.click("member-remove");
    rt.frame(1.0 / 60.0);
    rt.click("details-confirm-ok");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::Remove {
            conversation: RANDOM.into(),
            user: target.user.clone()
        })
    );
    wait(&mut rt, "the removal", |s| {
        s.view_state().details.as_ref().is_some_and(
            |d| matches!(&d.members, Loadable::Ready(r) if r.iter().all(|m| m.user != target.user)),
        )
    });
    assert!(!has_key(&rt, &format!("member-{}", target.user)));
}

#[test]
fn integrations_lists_apps() {
    let mut rt = ready();
    open(&mut rt);
    tab(
        &mut rt,
        "details-tab-integrations",
        DetailsTab::Integrations,
    );
    let apps = match &rt.state.view_state().details.as_ref().unwrap().integrations {
        Loadable::Ready(a) => a.clone(),
        other => panic!("apps not ready: {other:?}"),
    };
    assert!(!apps.is_empty(), "the demo has apps");
    assert!(has_text(&rt, "Apps"));
    for (i, a) in apps.iter().enumerate() {
        assert!(has_key(&rt, &format!("app-{i}")));
        assert!(has_text(&rt, &a.name));
    }
    // Read-only: no way to add one yet.
    let before = rt.state.sent_commands().len();
    rt.click("details-add-app");
    assert_eq!(rt.state.sent_commands().len(), before);
}

/// The whole list goes on the clipboard, not only what the find field shows.
#[test]
fn copy_member_names_takes_the_whole_list() {
    let mut rt = ready();
    open(&mut rt);
    tab(&mut rt, "details-tab-members", DetailsTab::Members);
    let all: Vec<String> = members(&rt).into_iter().map(|m| m.name).collect();
    wait(&mut rt, "every name", |s| {
        let d = s.view_state().details.as_ref();
        d.is_some_and(|d| d.copy_names.is_some())
    });
    rt.click("details-member-search");
    type_text(&mut rt, "zzzzqq");
    wait(&mut rt, "no match", |s| {
        let d = s.view_state().details.as_ref();
        d.is_some_and(|d| matches!(&d.members, Loadable::Ready(r) if r.is_empty()))
    });
    rt.click("details-members-more");
    settle(&mut rt);
    assert!(has_text(&rt, "Copy member names"));
    rt.click("member-list-copy");
    let copied = rt.take_copy_request().map(|c| String::from(&*c));
    assert_eq!(copied, Some(all.join("\n")));
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::ShowToast {
            text: "Member names copied".into()
        })
    );
}

/// Opens `dialog` from the focused `opener` by keyboard and closes it with its X.
fn closes_by_its_x(rt: &mut Runtime<State>, opener: &str, x: &str, dialog: &str) {
    rt.update(|_, tx| tx.focus(opener.to_string(), true));
    settle(rt);
    press(rt, Key::Text(" ".into()), Mods::NONE);
    settle(rt);
    assert!(has_key(rt, dialog), "{opener} opens {dialog}");
    rt.update(|_, tx| tx.focus(x.to_string(), true));
    settle(rt);
    press(rt, Key::Text(" ".into()), Mods::NONE);
    settle(rt);
    assert!(!has_key(rt, dialog), "{x} closes {dialog}");
    assert_eq!(focused_key(rt).as_deref(), Some(opener));
}

#[test]
fn the_x_of_add_people_closes_it_and_gives_the_focus_back() {
    let mut rt = ready();
    open(&mut rt);
    tab(&mut rt, "details-tab-members", DetailsTab::Members);
    closes_by_its_x(
        &mut rt,
        "details-add-people",
        "add-people-close",
        "add-people-modal",
    );
}

#[test]
fn the_x_of_posting_permissions_closes_it_and_gives_the_focus_back() {
    let mut rt = ready();
    open(&mut rt);
    settings(&mut rt);
    wait(&mut rt, "the posting permissions", |s| {
        let details = s.view_state().details.as_ref();
        details.is_some_and(|d| d.posting.is_some())
    });
    closes_by_its_x(
        &mut rt,
        "details-edit-posting",
        "posting-close",
        "details-posting",
    );
}
