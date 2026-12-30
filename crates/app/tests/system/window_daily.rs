//! Saved drafts and thread reply boxes, with a conversation in its own window.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, ViewBody, Win};
use support::windows::{self, in_window};
use support::{click, has_key, press, settle, type_text, wait};

const RANDOM: &str = "CDEMORND";
const SAVED: &str = "composer-saved-drafts";

fn held(w: &mut Runtime<State>) -> String {
    windows::read(w, |s| s.composer_text().to_string())
}

#[test]
fn saved_drafts_of_an_extra_window_are_those_of_its_conversation() {
    let mut rt = windows::launch();
    let main = rt.state.composer_text().to_string();
    let key = windows::open(&mut rt, RANDOM);
    in_window(&mut rt, &key, |w| {
        click(w, "composer-input");
        type_text(w, "beside");
        click(w, "composer-plus");
        settle(w);
        click(w, "save-draft");
        wait(w, "the button", |s| {
            s.view_state().saved_drafts.contains_key(RANDOM)
        });
        settle(w);
        assert_eq!(held(w), "");
        click(w, SAVED);
        settle(w);
        press(w, Key::Escape, Mods::NONE);
        settle(w);
        assert!(windows::read(w, |s| s.composer_focused()));
        click(w, SAVED);
        settle(w);
        let id = windows::read(w, |s| s.view_state().saved_drafts[RANDOM].items[0].id);
        click(w, &format!("saved-draft-{id}"));
        settle(w);
        assert_eq!(held(w), "beside");
    });
    settle(&mut rt);
    assert!(!has_key(&rt, SAVED));
    assert_eq!(rt.state.composer_text(), main);
}

/// One box for one thread: an extra window that shows it takes the card's box.
#[test]
fn a_thread_in_an_extra_window_has_no_box_on_its_card() {
    let mut rt = windows::launch();
    rt.set_viewport((1800.0, 4000.0), 1.0);
    let mods = Mods {
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Command('t'), mods);
    wait(&mut rt, "threads", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.threads().is_some_and(|t| !t.items.is_empty()))
    });
    settle(&mut rt);
    let body = &rt.state.view_state().view.as_ref().unwrap().body;
    let ViewBody::Threads(list) = body else {
        panic!("threads");
    };
    let item = list.items.iter().find(|i| i.can_reply).unwrap();
    let (channel, root) = (item.channel.clone(), item.thread_ts.clone());
    let line = format!("card-reply-line-{channel}-{root}");
    click(&mut rt, &line);
    settle(&mut rt);
    type_text(&mut rt, "from the card");
    assert!(has_key(&rt, "card-composer-input"));

    let key = windows::open(&mut rt, &channel);
    let open = Command::OpenThread {
        channel: channel.clone(),
        ts: root,
    };
    rt.state.send(Win::Conv(channel.clone()).address(open));
    wait(&mut rt, "the thread beside", |s| {
        let extra = s.view_state().extra.get(&channel);
        extra.is_some_and(|c| c.thread.is_some())
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "card-composer-input"));

    // The reply line goes to the window's box.
    rt.window_focus(true);
    settle(&mut rt);
    click(&mut rt, &line);
    settle(&mut rt);
    assert!(!has_key(&rt, "card-composer-input"));
    in_window(&mut rt, &key, |w| {
        settle(w);
        type_text(w, " and on");
        settle(w);
        let text = windows::read(w, |s| s.thread_composer_text().to_string());
        assert_eq!(text, "from the card and on");
    });
}
