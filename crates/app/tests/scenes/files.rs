//! The Files view's filters: narrowed, the person picker, nothing found.

use super::shell::view_files;
use crate::support::{click, hover, press, type_text, wait};
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;

fn listed(s: &State) -> bool {
    let v = s.view_state();
    !v.files_bar.loading
        && (v.view.as_ref()).is_some_and(|d| d.state == slack_core::ViewStatus::Ready)
}

fn choose_snippets(rt: &mut Runtime<State>) {
    click(rt, "files-chip-type-open");
    click(rt, "files-type-snippets");
    wait(rt, "snippets", |s| {
        listed(s) && s.view_state().files_bar.kind.is_some()
    });
}

fn open_people(rt: &mut Runtime<State>) {
    click(rt, "files-chip-person-open");
    wait(rt, "people", |s| {
        (s.view_state().files_bar.people.as_ref()).is_some_and(|p| !p.options.is_empty())
    });
}

/// Snippets of one person.
pub fn filtered(rt: &mut Runtime<State>) {
    view_files(rt);
    choose_snippets(rt);
    open_people(rt);
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, "the person's", |s| {
        listed(s) && s.view_state().files_bar.person.is_some()
    });
}

pub fn picker(rt: &mut Runtime<State>) {
    view_files(rt);
    open_people(rt);
}

pub fn no_match(rt: &mut Runtime<State>) {
    view_files(rt);
    choose_snippets(rt);
    click(rt, "files-find");
    type_text(rt, "zzzqqqxxx");
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, "nothing found", |s| {
        listed(s)
            && (s.view_state().view.as_ref())
                .is_some_and(|d| d.files().is_some_and(|f| f.is_empty()))
    });
}

/// The first file's row, the pointer on it.
fn first_row(rt: &mut Runtime<State>) -> String {
    view_files(rt);
    let files = rt
        .state
        .view_state()
        .view
        .as_ref()
        .unwrap()
        .files()
        .unwrap();
    let row = format!("file-row-{}", files[0].id);
    hover(rt, &row);
    row
}

pub fn menu(rt: &mut Runtime<State>) {
    let row = first_row(rt);
    click(rt, &format!("{row}-more"));
}

pub fn share(rt: &mut Runtime<State>) {
    let row = first_row(rt);
    click(rt, &format!("{row}-share"));
    wait(rt, "the destinations", |s| {
        !s.view_state().forward_targets.is_empty()
    });
    let to = rt.state.view_state().forward_targets[1].id.clone();
    rt.click(&format!("forward-target-{to}"));
}
