//! Channels left out of search results: set in Preferences > Advanced, said over the results,
//! and no page fetched after page for results that do not show.

use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, LeftOutCommand, SearchRow};

use crate::search::{runtime, search_for, searches};
use crate::support;
use support::{focused_key, has_key, press, settle, space, type_text, wait};

fn rows(rt: &Runtime<State>) -> Vec<SearchRow> {
    let v = rt.state.view_state().search.as_ref();
    v.map_or_else(Vec::new, |v| v.tabs.messages.rows.to_vec())
}

#[test]
fn a_channel_left_out_in_preferences_is_hidden_until_show() {
    let mut rt = runtime();
    search_for(&mut rt, "deploy");
    let found = rows(&rt);
    let hit = found
        .iter()
        .find(|r| r.channel_label.starts_with('#'))
        .expect("a channel hit")
        .clone();
    let of_it = |rt: &Runtime<State>| {
        let all = rows(rt);
        all.iter()
            .filter(|r| r.channel_id == hit.channel_id)
            .count()
    };
    rt.click("search-close");
    settle(&mut rt);

    press(&mut rt, Key::Command(','), support::primary());
    settle(&mut rt);
    rt.click("prefs-nav-advanced");
    settle(&mut rt);
    rt.update(|_, tx| tx.focus("left-out-search", true));
    settle(&mut rt);
    type_text(&mut rt, &hit.channel_label);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, &format!("left-out-row-{}", hit.channel_id)));
    let said = format!("{} left out of search results", hit.channel_label);
    assert_eq!(rt.state.list_said(), Some(said.as_str()));
    // The field is empty again, so Escape closes Preferences.
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "prefs"));

    search_for(&mut rt, "deploy");
    assert_eq!(of_it(&rt), 0);
    assert!(has_key(&rt, "search-left-out"));
    rt.update(|_, tx| tx.focus("search-left-out", true));
    settle(&mut rt);
    space(&mut rt);
    wait(&mut rt, "the results shown", |s| {
        let v = s.view_state().search.as_ref();
        v.is_some_and(|v| v.left_out.shown)
    });
    assert!(of_it(&rt) > 0);
    assert_eq!(focused_key(&rt).as_deref(), Some("search-left-out"));
}

fn leave_out(rt: &mut Runtime<State>, ids: Vec<String>) {
    rt.state
        .send(Command::LeftOut(LeftOutCommand::Channels(ids)));
    settle(rt);
}

#[test]
fn pages_that_show_nothing_are_asked_by_a_press() {
    let mut rt = runtime();
    search_for(&mut rt, "the");
    // Every conversation but the one with the fewest hits on the first page.
    let found = rows(&rt);
    let of = |id: &str| found.iter().filter(|r| r.channel_id == id).count();
    let kept = found
        .iter()
        .min_by_key(|r| (of(&r.channel_id), r.channel_id.clone()))
        .expect("results")
        .channel_id
        .clone();
    let view = rt.state.view_state();
    let listed = view.sections.iter().flat_map(|s| &s.rows).map(|r| &r.id);
    let joined = view.open.autocomplete.channels.iter().map(|c| &c.id);
    let mut all: Vec<String> = listed.chain(joined).cloned().collect();
    all.extend(found.iter().map(|r| r.channel_id.clone()));
    let others = all.iter().filter(|id| **id != kept).cloned().collect();
    // Settling fails if the list keeps asking.
    leave_out(&mut rt, others);
    let asked = searches(&rt).len();
    assert!(asked < 5, "stopped by itself after {asked} pages");
    assert!(!rows(&rt).is_empty() && has_key(&rt, "search-load-more"));

    // Nothing left to show: a press asks exactly one page more.
    all.extend(rows(&rt).into_iter().map(|r| r.channel_id));
    leave_out(&mut rt, all);
    let asked = searches(&rt).len();
    let line = |rt: &Runtime<State>| {
        let v = rt.state.view_state().search.as_ref();
        v.and_then(|v| v.left_out_line()).expect("the line")
    };
    let before = line(&rt);
    rt.take_announcements();
    rt.click("search-load-more");
    settle(&mut rt);
    assert_eq!(searches(&rt).len(), asked + 1);
    assert_ne!(line(&rt), before, "another page hidden whole");
    let heard: Vec<String> = rt.take_announcements().into_iter().map(|a| a.0).collect();
    assert_eq!(heard, [line(&rt)]);
}
