//! The conversation details scenes (phase 8 T9a): About, Settings, a DM, the edit topic dialog
//! and the archive confirm.

use super::{sections_ready, wait};
use rune::Runtime;
use rusty_slack::ui::State;
use slack_core::DetailsTab;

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
