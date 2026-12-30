//! The hover toolbar beside an open edit box. Headless, on demo data.

use crate::compact::pick;
use crate::support::{self, info, settle, type_text, wait, windows};
use rune::Runtime;
use rusty_slack::ui::State;
use slack_core::{Doc, MessageLayout, MessageRow, ViewBody, ViewState};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Place {
    List,
    Thread,
    Card,
    Window,
}

fn rect(rt: &Runtime<State>, k: &str) -> [f32; 4] {
    info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect
}

/// The rows the pane under test shows.
fn rows(v: &ViewState, place: Place) -> &[Arc<MessageRow>] {
    match place {
        Place::List | Place::Window => &v.messages,
        Place::Thread => &v.thread.as_ref().unwrap().rows,
        Place::Card => {
            let cards = v.view.as_ref().unwrap().threads().unwrap();
            let card = cards.items.iter().find(|i| i.rows.len() > 1);
            &card.expect("a card with replies").rows
        }
    }
}

/// Makes message `ts` yours, wherever it shows, and a bare continuation row: its toolbar rises
/// highest and nothing is below its edit box.
fn make_own(v: &mut ViewState, ts: &str) {
    let own = |m: &mut Arc<MessageRow>| {
        if m.ts == ts {
            let m = Arc::make_mut(m);
            m.is_own = true;
            m.show_header = false;
            m.reactions.clear();
            m.reply_count = 0;
            m.day = None;
            m.new_divider = false;
            m.files.clear();
            m.attachments.clear();
            m.blocks.clear();
            m.edit_doc = Some(Doc::from_mrkdwn("my words"));
        }
    };
    v.open.messages.iter_mut().for_each(own);
    if let Some(t) = &mut v.open.thread {
        t.rows.iter_mut().for_each(own);
    }
    if let Some(data) = &mut v.view
        && let ViewBody::Threads(t) = &mut Arc::make_mut(data).body
    {
        t.items.iter_mut().flat_map(|i| &mut i.rows).for_each(own);
    }
}

/// Edits `edited` of the pane, hovers its neighbour `near` and presses Save.
fn check(rt: &mut Runtime<State>, place: Place, edited: &str, near: &str) {
    let pre = match place {
        Place::List | Place::Window => "",
        Place::Thread => "thread-",
        Place::Card => "card-",
    };
    support::hover(rt, &format!("{pre}line-{edited}"));
    settle(rt);
    rt.click(&format!("{pre}more-{edited}"));
    settle(rt);
    rt.click("menu-edit");
    settle(rt);
    type_text(rt, "!");
    support::hover(rt, &format!("{pre}line-{near}"));
    settle(rt);
    let bar = rect(rt, &format!("{pre}actions-{near}"));
    let edit = rect(rt, "edit");
    let meets = bar[0] < edit[0] + edit[2]
        && edit[0] < bar[0] + bar[2]
        && bar[1] < edit[1] + edit[3] - 0.5
        && edit[1] + 0.5 < bar[1] + bar[3];
    assert!(
        !meets,
        "{place:?}: toolbar {bar:?} over the edit box {edit:?}"
    );
    rt.state.record_commands();
    support::click(rt, "edit-save");
    settle(rt);
    assert_eq!(rt.state.editing(), None, "{place:?}: Save");
    // A conversation window wraps its command.
    let sent = format!("{:?}", rt.state.sent_commands());
    assert!(sent.contains("EditDoc"), "{place:?}: {sent}");
}

/// The last two neighbouring rows of the pane that are both well in sight.
fn pair(rt: &Runtime<State>, place: Place) -> (String, String) {
    let pre = match place {
        Place::List | Place::Window => "",
        Place::Thread => "thread-",
        Place::Card => "card-",
    };
    let seen = |m: &MessageRow| {
        info(rt, &format!("{pre}line-{}", m.ts)).is_some_and(|i| {
            place == Place::Card || (i.rect[1] > 150.0 && i.rect[1] + i.rect[3] < 620.0)
        })
    };
    let rows = rows(rt.state.view_state(), place);
    let two = rows.windows(2).rev().find(|w| seen(&w[0]) && seen(&w[1]));
    let two = two.unwrap_or_else(|| panic!("{place:?}: two rows in sight"));
    (two[0].ts.clone(), two[1].ts.clone())
}

/// The row below the edited one, then the row above it.
fn both_sides(rt: &mut Runtime<State>, place: Place) {
    let (upper, lower) = pair(rt, place);
    // Nothing core publishes from here on undoes the rows made above.
    windows::hold_core(rt);
    for ts in [&upper, &lower] {
        rt.state.edit_view(|v| make_own(v, ts));
    }
    rt.invalidate();
    settle(rt);
    check(rt, place, &upper, &lower);
    check(rt, place, &lower, &upper);
    rt.state.core_held = false;
}

#[test]
fn a_neighbouring_rows_toolbar_stays_off_the_edit_box() {
    for layout in [MessageLayout::Clean, MessageLayout::Compact] {
        let mut rt = windows::launch();
        pick(&mut rt, layout);
        rt.click("CDEMOGEN");
        wait(&mut rt, "the channel", |s| {
            s.view_state().selected.as_deref() == Some("CDEMOGEN")
        });
        settle(&mut rt);
        both_sides(&mut rt, Place::List);

        let root = rows(rt.state.view_state(), Place::List)
            .iter()
            .rfind(|m| m.reply_count > 1 && info(&rt, &format!("replies-{}", m.ts)).is_some())
            .expect("a thread root in sight")
            .ts
            .clone();
        rt.click(&format!("replies-{root}"));
        wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
        settle(&mut rt);
        // A demo reply can share its ts with a message of the channel, whose keys then match too.
        rt.state.edit_view(|v| {
            let thread = v.open.thread.as_ref().unwrap();
            let replies: Vec<String> = thread.rows[1..].iter().map(|m| m.ts.clone()).collect();
            v.open.messages.retain(|m| !replies.contains(&m.ts));
        });
        both_sides(&mut rt, Place::Thread);

        // Every card drawn.
        rt.set_viewport((1200.0, 4000.0), 1.0);
        support::press(
            &mut rt,
            rune::Key::Command('t'),
            rune::Mods {
                shift: true,
                ..support::primary()
            },
        );
        wait(&mut rt, "threads", |s| {
            let view = s.view_state().view.as_ref();
            view.is_some_and(|d| d.threads().is_some_and(|t| !t.items.is_empty()))
        });
        settle(&mut rt);
        both_sides(&mut rt, Place::Card);

        let key = windows::open(&mut rt, "CDEMOGEN");
        windows::in_window(&mut rt, &key, |w| both_sides(w, Place::Window));
    }
}
