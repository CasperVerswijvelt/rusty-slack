//! The conversation details scenes (phase 8 T9a, T9b): About, Settings, Members, Integrations,
//! Add people, a DM, the edit topic dialog and the archive confirm.

use super::{sections_ready, wait};
use rune::Runtime;
use rusty_slack::ui::State;
use slack_core::{DetailsTab, Loadable};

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
