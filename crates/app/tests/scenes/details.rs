//! The conversation details scenes (phase 8 T9a, T9b): About, Settings, Members, Integrations,
//! Add people, a DM, the edit topic dialog and the archive confirm; and channel admin's:
//! posting permissions, the convert and unarchive dialogs and the archived bar.

use super::{sections_ready, wait};
use rune::Runtime;
use rusty_slack::ui::State;
use slack_core::{ComposerBar, DetailsTab, Loadable, SettingRight};

fn open(rt: &mut Runtime<State>, conversation: &str) {
    sections_ready(rt);
    rt.click(conversation);
    let id = conversation.to_string();
    wait(rt, "the conversation", move |s| {
        s.view_state().selected.as_deref() == Some(id.as_str())
    });
    rt.click("header-name");
    wait(rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.loaded)
    });
}

fn settings(rt: &mut Runtime<State>) {
    rt.click("details-tab-settings");
    wait(rt, "the settings", |s| {
        s.view_state()
            .details
            .as_ref()
            .is_some_and(|d| d.tab == DetailsTab::Settings)
    });
}

pub fn about(rt: &mut Runtime<State>) {
    open(rt, "CDEMORND");
}

pub fn settings_tab(rt: &mut Runtime<State>) {
    open(rt, "CDEMORND");
    settings(rt);
}

pub fn dm(rt: &mut Runtime<State>) {
    open(rt, "DDEMO3");
}

pub fn edit_topic(rt: &mut Runtime<State>) {
    open(rt, "CDEMORND");
    rt.click("details-edit-topic");
    rt.frame(1.0 / 60.0);
}

pub fn archive_confirm(rt: &mut Runtime<State>) {
    open(rt, "CDEMORND");
    settings(rt);
    rt.click("details-archive");
    rt.frame(1.0 / 60.0);
}

pub fn remove_confirm(rt: &mut Runtime<State>) {
    open(rt, "CDEMORND");
    tab(rt, "details-tab-members", DetailsTab::Members);
    crate::support::settle(rt);
    let user = match &rt.state.view_state().details.as_ref().unwrap().members {
        Loadable::Ready(rows) => rows.iter().find(|m| m.can_remove).map(|m| m.user.clone()),
        _ => None,
    };
    let user = user.expect("a removable member");
    rt.click(&format!("member-more-{user}"));
    rt.frame(1.0 / 60.0);
    rt.click("member-remove");
    rt.frame(1.0 / 60.0);
}

fn tab(rt: &mut Runtime<State>, key: &str, want: DetailsTab) {
    rt.click(key);
    wait(rt, "the tab", move |s| {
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

/// The Members tab with the list's menu open.
pub fn members_menu(rt: &mut Runtime<State>) {
    members_tab(rt);
    rt.click("details-members-more");
    rt.frame(1.0 / 60.0);
}

pub fn members_tab(rt: &mut Runtime<State>) {
    open(rt, "CDEMORND");
    tab(rt, "details-tab-members", DetailsTab::Members);
    // The tab finished swapping, then the pointer on a removable row shows its "...".
    crate::support::settle(rt);
    let user = match &rt.state.view_state().details.as_ref().unwrap().members {
        Loadable::Ready(rows) => rows.iter().find(|m| m.can_remove).map(|m| m.user.clone()),
        _ => None,
    };
    if let Some(user) = user {
        super::hover_key(rt, &format!("member-{user}"));
        crate::support::settle(rt);
    }
}

pub fn add_people(rt: &mut Runtime<State>) {
    open(rt, "CDEMORND");
    tab(rt, "details-tab-members", DetailsTab::Members);
    rt.click("details-add-people");
    rt.frame(1.0 / 60.0);
    super::type_text(rt, "a");
    wait(rt, "the people", |s| {
        s.view_state().add_people.iter().any(|p| !p.already_member)
    });
    let id = rt
        .state
        .view_state()
        .add_people
        .iter()
        .find(|p| !p.already_member)
        .unwrap()
        .person
        .id
        .clone();
    rt.click(&format!("add-people-person-{id}"));
    super::type_text(rt, "e");
    wait(rt, "the people", |s| {
        let v = s.view_state();
        v.add_people.iter().any(|p| p.already_member) && v.add_people.len() > 1
    });
    rt.frame(1.0 / 60.0);
}

pub fn integrations_tab(rt: &mut Runtime<State>) {
    open(rt, "CDEMORND");
    tab(rt, "details-tab-integrations", DetailsTab::Integrations);
}

/// Posting permissions, narrowed to admins so both groups can be chosen.
pub fn posting(rt: &mut Runtime<State>) {
    settings_tab(rt);
    wait(rt, "the permissions", |s| {
        let details = s.view_state().details.as_ref();
        details.is_some_and(|d| d.posting.is_some())
    });
    rt.click("details-edit-posting");
    rt.frame(1.0 / 60.0);
    rt.click("posting-post-admins");
    rt.frame(1.0 / 60.0);
}

pub fn convert_confirm(rt: &mut Runtime<State>) {
    settings_tab(rt);
    rt.click("details-make-private");
    rt.frame(1.0 / 60.0);
}

/// The settings as a real account has them: what this app cannot do is drawn disabled.
pub fn settings_off(rt: &mut Runtime<State>) {
    settings_tab(rt);
    rt.state.edit_view(|v| {
        let d = v.details.as_mut().unwrap();
        d.make_private = SettingRight::Off;
        d.edit_posting = SettingRight::Off;
        d.posting = None;
    });
}

pub fn settings_archived(rt: &mut Runtime<State>) {
    settings_tab(rt);
    rt.click("details-archive");
    rt.frame(1.0 / 60.0);
    rt.click("details-confirm-ok");
    wait(rt, "archived", |s| {
        let details = s.view_state().details.as_ref();
        details.is_some_and(|d| d.is_archived)
    });
}

pub fn unarchive_confirm(rt: &mut Runtime<State>) {
    settings_archived(rt);
    rt.click("details-unarchive");
    rt.frame(1.0 / 60.0);
}

/// The bar in place of the message box.
pub fn archived_bar(rt: &mut Runtime<State>) {
    settings_archived(rt);
    rt.click("details-close");
    wait(rt, "the bar", |s| {
        let v = s.view_state();
        v.details.is_none() && v.composer_bar.is_some()
    });
}

pub fn archived_bar_long_name(rt: &mut Runtime<State>) {
    archived_bar(rt);
    lengthen(rt);
}

/// The bar in the thread pane and beside it in the channel, with a long name.
pub fn archived_thread(rt: &mut Runtime<State>) {
    archived_bar(rt);
    let root = rt.state.view_state().messages[0].ts.clone();
    rt.state.notification_clicked("CDEMORND", Some(&root));
    wait(rt, "the thread", |s| {
        let thread = s.view_state().thread.as_ref();
        thread.is_some_and(|t| t.composer_bar.is_some())
    });
    lengthen(rt);
}

fn lengthen(rt: &mut Runtime<State>) {
    rt.state.edit_view(|v| {
        let thread = v.open.thread.as_mut().and_then(|t| t.composer_bar.as_mut());
        for bar in [v.open.composer_bar.as_mut(), thread].into_iter().flatten() {
            if let ComposerBar::Archived(bar) = bar {
                bar.name = "quarterly-planning-and-budget-follow-ups".into();
            }
        }
    });
}
