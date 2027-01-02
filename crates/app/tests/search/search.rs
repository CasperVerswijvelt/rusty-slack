//! The title bar search field, its hints and the results view. Headless, on demo data.

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, DemoWorkspace, SearchStatus, SearchTab, Source};

use crate::support;
use support::{focused_key, has_key, press, settle, type_text, wait};

pub(crate) fn runtime() -> Runtime<State> {
    let mut state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    state.record_commands();
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    // What Rune's host does with a key nothing focused handled.
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

fn cmd(rt: &mut Runtime<State>, c: char) {
    press(rt, Key::Command(c), Mods::CMD);
}

pub(crate) fn searches(rt: &Runtime<State>) -> Vec<(String, u32)> {
    rt.state
        .sent_commands()
        .iter()
        .filter_map(|c| match c {
            Command::Search { query, page, .. } => Some((query.clone(), *page)),
            _ => None,
        })
        .collect()
}

fn rows(s: &State) -> usize {
    s.view_state()
        .search
        .as_ref()
        .map_or(0, |v| v.tabs.messages.rows.len())
}

fn done(s: &State) -> bool {
    s.view_state()
        .search
        .as_ref()
        .is_some_and(|v| v.current().status == SearchStatus::Done)
}

/// Cmd+G, the query typed, Enter, and the first page in.
pub(crate) fn search_for(rt: &mut Runtime<State>, query: &str) {
    cmd(rt, 'g');
    type_text(rt, query);
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, "results", done);
}

#[test]
fn cmd_f_prefills_in_channel() {
    let mut rt = runtime();
    let title = rt.state.view_state().channel_title.clone();
    assert!(title.starts_with('#'), "demo opens a channel: {title}");
    cmd(&mut rt, 'f');
    assert_eq!(rt.state.search_text(), format!("in:{title} "));
    assert_eq!(focused_key(&rt).as_deref(), Some("search-field"));
    // Cmd+G focuses it empty.
    cmd(&mut rt, 'g');
    assert_eq!(rt.state.search_text(), "");
    assert_eq!(focused_key(&rt).as_deref(), Some("search-field"));
}

#[test]
fn enter_runs_search_and_shows_results() {
    let mut rt = runtime();
    cmd(&mut rt, 'g');
    assert!(has_key(&rt, "search-menu"), "menu on focus");
    type_text(&mut rt, "the");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(searches(&rt), [("the".to_string(), 1)]);
    wait(&mut rt, "results", done);
    assert!(has_key(&rt, "search-pane"));
    let first = rt
        .state
        .view_state()
        .search
        .as_ref()
        .unwrap()
        .tabs
        .messages
        .rows[0]
        .clone();
    assert!(has_key(&rt, &format!("{}-{}", first.channel_id, first.ts)));
    assert!(!has_key(&rt, "search-menu"), "menu closed");
    assert!(rows(&rt.state) > 0);
}

#[test]
fn no_results_and_error_states() {
    let mut rt = runtime();
    search_for(&mut rt, "zzzqqqxxx");
    assert_eq!(rows(&rt.state), 0);
    let found = |rt: &Runtime<State>, t: &str| {
        rt.elements()
            .into_iter()
            .any(|e| e.text.as_deref() == Some(t))
    };
    assert!(found(&rt, "No messages found"));
    rt.state.edit_view(|v| {
        let v = &mut v.search.as_mut().unwrap().tabs.messages.state;
        v.status = SearchStatus::Error("Couldn't search.".into());
        // A failed first page: nothing loaded.
        v.page = 0;
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(found(&rt, "Couldn't search."));
    // Try again asks for page 1 again (nothing loaded).
    rt.click("search-retry");
    assert!(matches!(
        rt.state.sent_commands().last(),
        Some(Command::SearchTab {
            tab: slack_core::SearchTab::Messages
        })
    ));
}

#[test]
fn modifier_hint_inserts_prefix() {
    let mut rt = runtime();
    cmd(&mut rt, 'g');
    assert!(has_key(&rt, "sm-hint-from:"));
    rt.click("sm-hint-from:");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search_text(), "from:");
    assert!(rt.state.search_focused(), "the field keeps the focus");
    // The next hints are people.
    settle(&mut rt);
    assert!(
        rt.elements().into_iter().any(|e| e
            .key
            .as_deref()
            .is_some_and(|k| k.starts_with("sm-hint-from:@"))),
        "people offered after from:"
    );
}

#[test]
fn results_page_appends_on_scroll_end() {
    let mut rt = runtime();
    search_for(&mut rt, "the");
    let first = rows(&rt.state);
    assert_eq!(first, 20, "a full page");
    assert!(
        rt.state
            .view_state()
            .search
            .as_ref()
            .unwrap()
            .current()
            .has_more
    );
    for _ in 0..200 {
        rt.wheel(600.0, 400.0, -600.0);
        rt.frame(1.0 / 60.0);
        if searches(&rt).len() > 1 {
            break;
        }
    }
    assert_eq!(searches(&rt).last(), Some(&("the".to_string(), 2)));
    wait(&mut rt, "page 2", |s| done(s) && rows(s) > first);
    // Asked once for the page, however long the end shows.
    assert_eq!(searches(&rt).iter().filter(|s| s.1 == 2).count(), 1);
}

/// A message result is one sentence with a role, a list item when its text has something to
/// press.
#[test]
fn a_message_result_has_a_role_and_a_sentence() {
    let mut rt = runtime();
    search_for(&mut rt, "the");
    settle(&mut rt);
    let results = &rt.state.view_state().search.as_ref().unwrap().tabs.messages;
    let mut drawn = 0;
    for r in results.rows.iter() {
        let key = format!("{}-{}", r.channel_id, r.ts);
        let Some(row) = support::info(&rt, &key) else {
            continue;
        };
        drawn += 1;
        assert_eq!(row.label.as_deref(), Some(r.a11y_label().as_str()), "{key}");
        assert!(row.role == "button" || row.role == "listitem", "{key}");
    }
    assert!(drawn > 0);
}

#[test]
fn sidebar_click_closes_results() {
    let mut rt = runtime();
    search_for(&mut rt, "the");
    assert!(has_key(&rt, "search-pane"));
    // Another conversation than the open one: click its sidebar row.
    let open = rt.state.view_state().selected.clone();
    let other = ["CDEMOGEN", "CDEMOENG"]
        .into_iter()
        .find(|id| Some(*id) != open.as_deref())
        .unwrap();
    rt.click(other);
    wait(&mut rt, "results closed", |s| {
        s.view_state().search.is_none() && s.view_state().selected.as_deref() == Some(other)
    });
    assert!(!has_key(&rt, "search-pane"));
    assert!(has_key(&rt, "channel-header"));
}

#[test]
fn esc_closes_results() {
    let mut rt = runtime();
    search_for(&mut rt, "the");
    assert!(!rt.state.search_focused());
    press(&mut rt, Key::Escape, Mods::NONE);
    assert!(
        rt.state
            .sent_commands()
            .iter()
            .any(|c| matches!(c, Command::CloseSearch))
    );
    wait(&mut rt, "results closed", |s| {
        s.view_state().search.is_none()
    });
    assert!(!has_key(&rt, "search-pane"));
    assert!(has_key(&rt, "channel-header"));
}

#[test]
fn esc_in_field_closes_the_menu_and_gives_the_focus_back() {
    let mut rt = runtime();
    cmd(&mut rt, 'g');
    type_text(&mut rt, "fr");
    assert!(has_key(&rt, "search-menu"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "search-menu"));
    assert_eq!(rt.state.search_text(), "");
    assert!(!rt.state.search_focused());
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}

#[test]
fn results_over_a_focused_message_take_its_keys() {
    let mut rt = runtime();
    rt.state.edit_view(|v| {
        let last = std::sync::Arc::make_mut(v.messages.last_mut().unwrap());
        last.is_own = true;
        last.edit_text = Some("mine".into());
    });
    rt.invalidate();
    settle(&mut rt);
    press(&mut rt, Key::Up, Mods::SHIFT);
    assert!(rt.state.focused_message().is_some());
    cmd(&mut rt, 'g');
    assert_eq!(rt.state.focused_message(), None, "search takes the focus");
    type_text(&mut rt, "the");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "results", done);
    // Backspace and E go nowhere while the results cover the list.
    press(&mut rt, Key::Backspace, Mods::NONE);
    press(&mut rt, Key::Text("e".into()), Mods::NONE);
    assert!(!has_key(&rt, "delete-confirm"));
    assert_eq!(rt.state.editing(), None);
    // Esc closes the results, and the hidden message does not come back.
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "results closed", |s| {
        s.view_state().search.is_none()
    });
    assert_eq!(rt.state.focused_message(), None);
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "delete-confirm"));
}

fn tab_is(s: &State, tab: SearchTab) -> bool {
    s.view_state()
        .search
        .as_ref()
        .is_some_and(|v| v.tab == tab && v.current().status == SearchStatus::Done)
}

/// Search, open each tab, open a result, and Back lands on the same tab with its rows.
#[test]
fn back_from_a_result_returns_to_its_tab() {
    let mut rt = runtime();
    search_for(&mut rt, "eng");
    for (tab, name) in [
        (SearchTab::Files, "Files"),
        (SearchTab::People, "People"),
        (SearchTab::Channels, "Channels"),
    ] {
        rt.click(&format!("search-tab-{name}"));
        wait(&mut rt, name, |s| tab_is(s, tab));
    }
    let v = rt.state.view_state().search.clone().unwrap();
    let rows = v.tabs.channels.rows.len();
    let channel = v
        .tabs
        .channels
        .rows
        .iter()
        .find(|r| r.joined)
        .expect("a joined channel result")
        .id
        .clone();
    rt.click(&format!("sr-channel-{channel}"));
    wait(&mut rt, "channel open", |s| {
        s.view_state().search.is_none() && s.view_state().selected.as_deref() == Some(&channel)
    });
    rt.click("nav-back");
    wait(&mut rt, "search back", |s| tab_is(s, SearchTab::Channels));
    let v = rt.state.view_state().search.clone().unwrap();
    assert_eq!(v.tabs.channels.rows.len(), rows);
    assert!(has_key(&rt, &format!("sr-channel-{channel}")));
}

/// A channel you are not in: the row opens a preview, the Join button only joins.
#[test]
fn a_channel_result_you_are_not_in_previews() {
    const BOOK_CLUB: &str = "CDEMOBOOK";
    let row = format!("sr-channel-{BOOK_CLUB}");
    let join = format!("sr-join-{BOOK_CLUB}");
    let channels = || {
        let mut rt = runtime();
        search_for(&mut rt, "book");
        rt.click("search-tab-Channels");
        wait(&mut rt, "channels", |s| tab_is(s, SearchTab::Channels));
        settle(&mut rt);
        rt
    };
    let sent = |rt: &Runtime<State>| {
        let count = |pick: fn(&Command) -> bool| support::count(rt, pick);
        (
            count(|c| matches!(c, Command::Join { .. })),
            count(|c| matches!(c, Command::OpenLinked { .. })),
        )
    };

    let mut rt = channels();
    let label = support::info(&rt, &row).expect("the row").label;
    let label = label.expect("a name");
    assert!(label.starts_with("book-club, opens a preview, "), "{label}");
    let name = support::info(&rt, &join).expect("Join").label;
    assert_eq!(name.as_deref(), Some("Join #book-club"));
    rt.click(&row);
    wait(&mut rt, "the preview", |s| {
        let v = s.view_state();
        v.search.is_none() && v.selected.as_deref() == Some(BOOK_CLUB)
    });
    settle(&mut rt);
    assert!(has_key(&rt, "join-bar") && !has_key(&rt, "composer-input"));
    assert_eq!(sent(&rt), (0, 1));

    let mut rt = channels();
    for _ in 0..40 {
        if focused_key(&rt).as_deref() == Some(row.as_str()) {
            break;
        }
        press(&mut rt, Key::Tab, Mods::NONE);
    }
    assert_eq!(focused_key(&rt).as_deref(), Some(row.as_str()));
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(sent(&rt), (0, 1), "Enter on the row");

    let mut rt = channels();
    rt.click(&join);
    assert_eq!(sent(&rt), (1, 0), "a press on Join");

    let mut rt = channels();
    for _ in 0..40 {
        if focused_key(&rt).as_deref() == Some(join.as_str()) {
            break;
        }
        press(&mut rt, Key::Tab, Mods::NONE);
    }
    assert_eq!(focused_key(&rt).as_deref(), Some(join.as_str()));
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(sent(&rt), (1, 0), "Enter on Join");
}

/// The first result that starts in sight: its key and where.
fn top_result(rt: &Runtime<State>) -> (String, f32) {
    let results = |e: &rune::ElementInfo| {
        let key = e.key.as_deref();
        key.is_some_and(|k| k.starts_with("results-"))
    };
    let list = rt.elements().into_iter().find(results);
    let list = list.expect("the results").rect;
    let results = &rt.state.view_state().search.as_ref().unwrap().tabs.messages;
    let keys = results.rows.iter();
    let keys = keys.map(|r| format!("{}-{}", r.channel_id, r.ts));
    let at = keys.filter_map(|k| support::info(rt, &k).map(|e| (k, e.rect[1])));
    let in_sight = at.filter(|(_, y)| *y >= list[1]);
    in_sight
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .expect("a result")
}

#[test]
fn a_switch_that_changes_row_heights_keeps_the_results_in_place() {
    let mut rt = runtime();
    search_for(&mut rt, "the");
    // Enough values that their squares wrap each result onto more lines.
    rt.state.edit_view(|v| {
        let search = v.search.as_mut().unwrap();
        for r in std::sync::Arc::make_mut(&mut search.tabs.messages.rows) {
            r.spans.truncate(1);
            r.spans[0].highlights.clear();
            r.spans[0].span = slack_core::Span::Text {
                text: "#1264A3 ".repeat(40),
                style: Default::default(),
            };
        }
    });
    rt.invalidate();
    settle(&mut rt);
    for _ in 0..6 {
        rt.wheel(600.0, 400.0, -200.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    let before = top_result(&rt);
    cmd(&mut rt, ',');
    settle(&mut rt);
    rt.click("prefs-nav-messages");
    settle(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-color-swatches".to_string()));
    settle(&mut rt);
    rt.click("prefs-color-swatches");
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    let after = top_result(&rt);
    assert_eq!(after.0, before.0);
    assert!((after.1 - before.1).abs() < 1.0, "{before:?} {after:?}");
}
