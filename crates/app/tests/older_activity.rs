//! "Show older activity", on a demo with older Activity pages. Its own binary: the pages are
//! the process's.

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{ActivityList, Command};
use support::folds::{FRAME, answered};
use support::{demo_runtime_keys, has_key, info, press, settle, step, wait};

/// The first page, three that load by themselves and one more for the row.
const PAGES: usize = 5;

fn list(s: &State) -> Option<&ActivityList> {
    s.view_state().side.as_ref().and_then(|d| d.activity())
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
}

#[test]
fn the_older_row_shows_under_a_short_or_empty_filtered_list_and_loads_more() {
    slack_core::set_demo_older_activity(PAGES);
    let mut rt = demo_runtime_keys();
    press(
        &mut rt,
        Key::Command('m'),
        Mods {
            cmd: true,
            shift: true,
            ..Mods::NONE
        },
    );
    wait(&mut rt, "activity", |s| {
        list(s).is_some_and(|l| !l.items.is_empty() && !l.loading_more)
    });
    click(&mut rt, "side-unreads");
    answered(&mut rt, "the budget", |s| {
        list(s).is_some_and(|l| l.unreads && !l.loading_more && l.offers_older())
    });
    settle(&mut rt);
    assert!(has_key(&rt, "activity-older"), "under the short list");

    rt.pointer_move(700.0, 400.0);
    step(&mut rt, FRAME);
    let unread: Vec<String> = (list(&rt.state).unwrap().items.iter())
        .filter(|i| i.unread)
        .map(|i| i.key.clone())
        .collect();
    for key in unread {
        rt.state.send(Command::ActivityMarkRead { key, read: true });
    }
    answered(&mut rt, "all read", |s| {
        list(s).is_some_and(|l| l.items.iter().all(|i| i.out_of_sight))
    });
    settle(&mut rt);
    assert!(has_key(&rt, "side-clear-filter"), "the empty copy");
    let loaded = list(&rt.state).unwrap().items.len();
    click(&mut rt, "activity-older");
    answered(&mut rt, "the last page", move |s| {
        list(s).is_some_and(|l| l.items.len() > loaded && !l.loading_more)
    });
    settle(&mut rt);
    let last = format!("activity-item-older-{PAGES}-7");
    assert!(has_key(&rt, &last), "the older unread item shows");
    assert!(!has_key(&rt, "activity-older"), "nothing older is left");
}
