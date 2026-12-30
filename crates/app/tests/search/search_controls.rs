//! The filter chips and the sort on the results page. Headless, on demo data.

use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, SearchSort, SearchStatus, SearchTab, today_in};

use crate::support;
use support::{demo_runtime_keys, focused_key, has_key, has_text, press, settle, type_text, wait};

fn done(s: &State) -> bool {
    s.view_state()
        .search
        .as_ref()
        .is_some_and(|v| v.current().status == SearchStatus::Done)
}

fn query(s: &State) -> Option<&str> {
    s.view_state().search.as_ref().map(|v| v.query.as_str())
}

/// Cmd+G, `q` typed, Enter, and the first page in.
fn search_for(q: &str) -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('g'), Mods::CMD);
    type_text(&mut rt, q);
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "results", done);
    rt
}

fn refined(rt: &Runtime<State>) -> Vec<(String, SearchSort)> {
    rt.state
        .sent_commands()
        .iter()
        .filter_map(|c| match c {
            Command::RefineSearch { query, sort } => Some((query.clone(), *sort)),
            _ => None,
        })
        .collect()
}

/// The query of the last change, run and answered.
fn refined_to(rt: &mut Runtime<State>) -> String {
    let last = refined(rt).last().expect("a change").0.clone();
    wait(rt, "the changed search", |s| {
        query(s) == Some(last.as_str()) && (done(s) || last.is_empty())
    });
    last
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    rt.frame(1.0 / 60.0);
    settle(rt);
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    support::info(rt, key)
        .and_then(|e| e.label)
        .unwrap_or_default()
}

/// The keys of the picker's rows, top first.
fn options(rt: &Runtime<State>) -> Vec<String> {
    let mut rows: Vec<(f32, String)> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| Some((e.rect[1], e.key?)))
        .filter(|(_, k)| k.starts_with("search-opt-"))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|r| r.1).collect()
}

fn open_people(rt: &mut Runtime<State>) {
    click(rt, "search-chip-from-open");
    wait(rt, "people", |s| {
        s.view_state()
            .search
            .as_ref()
            .and_then(|v| v.people_options.as_ref())
            .is_some_and(|o| !o.options.is_empty())
    });
}

#[test]
fn picking_a_person_updates_the_field_and_searches() {
    let mut rt = search_for("the");
    open_people(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("search-pick-field"));
    // "Me" is first; the next one is somebody else.
    let other = options(&rt)[1].clone();
    click(&mut rt, &other);
    assert!(!has_key(&rt, "search-picker"));
    let q = refined_to(&mut rt);
    assert!(q.starts_with("the from:@"), "{q}");
    assert_eq!(rt.state.search_text(), q);
    let name = label(&rt, "search-chip-from-open");
    assert!(name.starts_with("From filter, "), "{name}");
    assert_eq!(label(&rt, "search-chip-from-clear"), "Clear From filter");
}

#[test]
fn the_place_picker_takes_arrows_and_enter() {
    let mut rt = search_for("the");
    click(&mut rt, "search-chip-in-open");
    let second = options(&rt)[1].clone();
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    let q = refined_to(&mut rt);
    assert!(q.starts_with("the in:"), "{q}");
    // The second row was picked: it is the checked one now.
    click(&mut rt, "search-chip-in-open");
    wait(&mut rt, "the checked row", |s| {
        let v = s.view_state();
        v.place_options("")
            .iter()
            .any(|o| o.checked && second == format!("search-opt-{}", o.id))
    });
    let checked = rt.state.view_state().place_options("");
    assert_eq!(checked.iter().filter(|o| o.checked).count(), 1);
    type_text(&mut rt, "zzzqqq");
    settle(&mut rt);
    assert!(options(&rt).is_empty());
    assert!(has_text(&rt, "No matches"));
}

#[test]
fn typed_modifier_shows_on_its_chip_and_clears() {
    let mut rt = search_for("the from:me");
    assert_eq!(label(&rt, "search-chip-from-open"), "From filter, Me");
    click(&mut rt, "search-chip-from-clear");
    assert_eq!(refined_to(&mut rt), "the");
    assert_eq!(rt.state.search_text(), "the");
    assert_eq!(label(&rt, "search-chip-from-open"), "From filter");
    assert!(!has_key(&rt, "search-chip-from-clear"));
}

/// Focuses the title field of an open results page and types `more` after the query.
fn draft(rt: &mut Runtime<State>, more: &str) {
    click(rt, "search-field");
    assert!(rt.state.search_focused());
    press(rt, Key::End, Mods::NONE);
    type_text(rt, more);
    settle(rt);
}

/// A press on the header's end, which the open menu's panel leaves free: it closes the menu.
fn press_beside_menu(rt: &mut Runtime<State>) {
    let [x, y, w, h] = support::info(rt, "search-header").unwrap().rect;
    let menu = support::info(rt, "search-menu").expect("the menu").rect;
    let (x, y) = (x + w - 4.0, y + h / 2.0);
    assert!(x > menu[0] + menu[2]);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn chip_change_keeps_an_unsent_draft() {
    let mut rt = search_for("the");
    draft(&mut rt, " deploy");
    // The open menu's panel lies over the chips.
    press_beside_menu(&mut rt);
    click(&mut rt, "search-chip-date-open");
    // Taken as the app takes its own, so midnight cannot come between.
    let today = today_in(chrono_tz::Tz::UTC);
    click(&mut rt, "search-date-today");
    assert_eq!(refined_to(&mut rt), format!("the deploy on:{today}"));
    assert_eq!(rt.state.search_text(), format!("the deploy on:{today}"));
}

#[test]
fn draft_survives_a_press_outside_but_escape_restores() {
    let mut rt = search_for("the");
    draft(&mut rt, " deploy");
    press_beside_menu(&mut rt);
    assert!(!rt.state.search_focused());
    assert_eq!(rt.state.search_text(), "the deploy");
    draft(&mut rt, " now");
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(rt.state.search_text(), "the");
    assert!(has_key(&rt, "search-pane"));
}

#[test]
fn sort_change_sends_the_sort_and_scrolls_to_the_top() {
    let mut rt = search_for("the");
    let top_row = |rt: &Runtime<State>| {
        let v = rt.state.view_state().search.clone().unwrap();
        let r = &v.tabs.messages.rows[0];
        support::info(rt, &format!("{}-{}", r.channel_id, r.ts)).map(|e| e.rect[1])
    };
    let at_top = top_row(&rt).expect("the first row");
    for _ in 0..5 {
        rt.wheel(600.0, 400.0, -300.0);
        rt.frame(1.0 / 60.0);
    }
    assert!(top_row(&rt).is_none_or(|y| y < at_top - 100.0), "scrolled");
    click(&mut rt, "search-sort");
    click(&mut rt, "search-sort-newest");
    assert_eq!(refined(&rt), [("the".to_string(), SearchSort::Newest)]);
    wait(&mut rt, "newest", |s| {
        done(s)
            && s.view_state()
                .search
                .as_ref()
                .is_some_and(|v| v.sort == SearchSort::Newest)
    });
    assert_eq!(top_row(&rt), Some(at_top), "at the top");
}

#[test]
fn list_end_loads_page_two_after_a_sort_change() {
    let mut rt = search_for("the");
    let pages =
        |rt: &Runtime<State>| support::count(rt, |c| matches!(c, Command::Search { page: 2, .. }));
    let to_end = |rt: &mut Runtime<State>, asked: usize| {
        for _ in 0..200 {
            rt.wheel(600.0, 400.0, -600.0);
            rt.frame(1.0 / 60.0);
            if pages(rt) > asked {
                break;
            }
        }
        assert_eq!(pages(rt), asked + 1, "page 2 asked once");
        wait(rt, "page 2", |s| {
            done(s)
                && s.view_state()
                    .search
                    .as_ref()
                    .is_some_and(|v| v.current().page == 2)
        });
    };
    to_end(&mut rt, 0);
    click(&mut rt, "search-sort");
    click(&mut rt, "search-sort-oldest");
    wait(&mut rt, "oldest", |s| {
        done(s)
            && s.view_state()
                .search
                .as_ref()
                .is_some_and(|v| v.sort == SearchSort::Oldest && v.current().page == 1)
    });
    to_end(&mut rt, 1);
}

#[test]
fn escape_closes_the_picker_then_the_results() {
    let mut rt = search_for("the");
    for (chip, open) in [
        ("search-chip-from-open", "search-picker"),
        ("search-chip-in-open", "search-picker"),
        ("search-chip-date-open", "search-filter-menu"),
        ("search-chip-has-open", "search-filter-menu"),
        ("search-sort", "search-filter-menu"),
    ] {
        click(&mut rt, chip);
        assert!(has_key(&rt, open), "{chip}");
        assert!(rt.state.overlay_open(), "{chip}");
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
        assert!(!has_key(&rt, open), "{chip}");
        assert!(has_key(&rt, "search-pane"), "{chip}");
    }
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "results closed", |s| {
        s.view_state().search.is_none()
    });
}

#[test]
fn a_day_from_the_calendar_filters() {
    let mut rt = search_for("the");
    click(&mut rt, "search-chip-date-open");
    let today = today_in(chrono_tz::Tz::UTC);
    click(&mut rt, "search-date-before");
    let cell = format!("search-calendar-day-{today}");
    assert_eq!(focused_key(&rt).as_deref(), Some(cell.as_str()));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "search-calendar-surface"));
    assert!(has_key(&rt, "search-pane"), "Esc closed the calendar only");
    click(&mut rt, "search-chip-date-open");
    click(&mut rt, "search-date-before");
    click(&mut rt, &cell);
    assert!(!has_key(&rt, "search-calendar-surface"));
    assert_eq!(refined_to(&mut rt), format!("the before:{today}"));
}

#[test]
fn clear_filters_from_the_empty_state() {
    let mut rt = search_for("zzzqqqxxx from:me");
    assert!(has_text(&rt, "No messages found"));
    assert!(has_text(&rt, "Try removing a filter."));
    click(&mut rt, "search-empty-clear");
    assert_eq!(refined_to(&mut rt), "zzzqqqxxx");
    assert!(!has_text(&rt, "Try removing a filter."));
    assert!(!has_key(&rt, "search-clear"));
}

#[test]
fn clearing_everything_sends_nothing() {
    let mut rt = search_for("from:me");
    let before = support::count(&rt, |c| matches!(c, Command::Search { .. }));
    click(&mut rt, "search-clear");
    assert_eq!(refined_to(&mut rt), "");
    assert_eq!(rt.state.search_text(), "");
    assert!(has_text(&rt, "Type a word or pick a filter to search."));
    let v = rt.state.view_state().search.clone().unwrap();
    assert_eq!(v.current().status, SearchStatus::Idle);
    assert_eq!(
        support::count(&rt, |c| matches!(c, Command::Search { .. })),
        before
    );
    // The chips stay usable.
    open_people(&mut rt);
    let me = options(&rt)[0].clone();
    click(&mut rt, &me);
    assert!(refined_to(&mut rt).starts_with("from:@"));
}

#[test]
fn only_my_channels_toggles_and_clears() {
    let mut rt = search_for("e");
    click(&mut rt, "search-tab-Channels");
    wait(&mut rt, "channels", |s| {
        done(s)
            && s.view_state()
                .search
                .as_ref()
                .is_some_and(|v| v.tab == SearchTab::Channels)
    });
    assert!(!has_key(&rt, "search-sort"));
    click(&mut rt, "search-chip-mine-open");
    assert_eq!(
        support::count(&rt, |c| matches!(c, Command::SearchOnlyMine(true))),
        1
    );
    wait(&mut rt, "only mine", |s| {
        s.view_state()
            .search
            .as_ref()
            .is_some_and(|v| v.chips.iter().any(|c| c.active))
    });
    click(&mut rt, "search-clear");
    assert_eq!(
        support::count(&rt, |c| matches!(c, Command::SearchOnlyMine(false))),
        1
    );
    assert!(refined(&rt).is_empty(), "the query is not touched");
    click(&mut rt, "search-tab-People");
    wait(&mut rt, "people", |s| {
        s.view_state()
            .search
            .as_ref()
            .is_some_and(|v| v.tab == SearchTab::People)
    });
    assert!(!has_key(&rt, "search-controls"));
}

#[test]
fn a_refined_query_is_not_remembered_by_another_tab() {
    let mut rt = search_for("the");
    click(&mut rt, "search-chip-date-open");
    click(&mut rt, "search-date-today");
    let refined = refined_to(&mut rt);
    click(&mut rt, "search-tab-Files");
    wait(&mut rt, "files", |s| {
        done(s)
            && s.view_state()
                .search
                .as_ref()
                .is_some_and(|v| v.tab == SearchTab::Files)
    });
    let recents = &rt.state.view_state().searches;
    assert!(recents.iter().any(|q| q == "the"), "{recents:?}");
    assert!(!recents.contains(&refined), "{recents:?}");
}

#[test]
fn after_offers_no_today() {
    let mut rt = search_for("the");
    click(&mut rt, "search-chip-date-open");
    let today = today_in(chrono_tz::Tz::UTC);
    click(&mut rt, "search-date-after");
    let yesterday = today.pred_opt().unwrap();
    let cell = format!("search-calendar-day-{yesterday}");
    assert_eq!(focused_key(&rt).as_deref(), Some(cell.as_str()));
    // Today does nothing.
    rt.click(&format!("search-calendar-day-{today}"));
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    assert!(has_key(&rt, "search-calendar-surface"));
    assert!(refined(&rt).is_empty());
}

#[test]
fn a_cleared_people_tab_asks_for_a_name() {
    let mut rt = search_for("from:me");
    click(&mut rt, "search-clear");
    refined_to(&mut rt);
    click(&mut rt, "search-tab-People");
    wait(&mut rt, "people", |s| {
        s.view_state()
            .search
            .as_ref()
            .is_some_and(|v| v.tab == SearchTab::People)
    });
    assert!(has_text(&rt, "Type a name to search."));
}

/// Tabs to the control keyed `key` and presses Enter on it.
fn enter_on(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..80 {
        if focused_key(rt).as_deref() == Some(key) {
            press(rt, Key::Enter, Mods::NONE);
            settle(rt);
            return;
        }
        press(rt, Key::Tab, Mods::NONE);
    }
    panic!("Tab never reaches {key}");
}

#[test]
fn enter_opens_a_focused_chip_and_the_sort() {
    let mut rt = search_for("the");
    for (chip, open) in [
        ("search-chip-from-open", "search-picker"),
        ("search-chip-date-open", "search-filter-menu"),
        ("search-sort", "search-filter-menu"),
    ] {
        enter_on(&mut rt, chip);
        assert!(has_key(&rt, open), "{chip}");
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
        assert!(!has_key(&rt, open), "{chip}");
    }
}

#[test]
fn enter_clears_from_a_chip_and_the_clear_button() {
    for key in ["search-chip-from-clear", "search-clear"] {
        let mut rt = search_for("the from:me");
        enter_on(&mut rt, key);
        assert_eq!(refined_to(&mut rt), "the", "{key}");
    }
}

#[test]
fn a_count_is_said_once_per_search_tab_and_toggle() {
    let mut rt = search_for("e");
    let counts = |rt: &mut Runtime<State>| {
        settle(rt);
        let said = rt.take_announcements().into_iter().map(|a| a.0);
        said.filter(|s| s.ends_with("results") || s.ends_with("result"))
            .count()
    };
    let channels = |rt: &mut Runtime<State>| {
        click(rt, "search-tab-Channels");
        wait(rt, "channels", |s| {
            let v = s.view_state().search.as_ref();
            done(s) && v.is_some_and(|v| v.tab == SearchTab::Channels)
        });
    };
    assert_eq!(counts(&mut rt), 1, "messages");
    channels(&mut rt);
    assert_eq!(counts(&mut rt), 1, "channels");
    click(&mut rt, "search-chip-mine-open");
    wait(&mut rt, "only mine", |s| {
        let v = s.view_state().search.as_ref();
        v.is_some_and(|v| v.chips.iter().any(|c| c.active))
    });
    assert_eq!(counts(&mut rt), 1, "the toggle's count");
    click(&mut rt, "search-tab-Messages");
    assert_eq!(counts(&mut rt), 0, "said before");
}
