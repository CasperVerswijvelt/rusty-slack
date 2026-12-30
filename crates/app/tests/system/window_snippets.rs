//! "Create a text snippet" for one message box, open in two windows.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, SnippetCommand, SnippetPhase, SnippetSend};
use std::sync::Arc;
use support::windows::{self, in_window, read};
use support::{click, has_key, has_text, info, press, primary, settle, type_text, wait};

const RANDOM: &str = "CDEMORND";
const DIALOG: &str = "snippet-dialog";

fn open_dialog(w: &mut Runtime<State>) {
    let mods = Mods {
        shift: true,
        ..primary()
    };
    press(w, Key::Enter, mods);
    settle(w);
    assert!(has_key(w, DIALOG));
}

/// The dialog of #random with `text` in it, and the box's own text not.
fn fill(w: &mut Runtime<State>, text: &str) {
    open_dialog(w);
    click(w, "snippet-content");
    press(w, Key::Command('a'), primary());
    type_text(w, text);
    settle(w);
}

fn content(w: &mut Runtime<State>) -> Option<String> {
    read(w, |s| s.snippet_fields().map(|f| f.2.to_string()))
}

/// The main window shows #random, which is open beside it too: the key of that window.
fn both_on_random() -> (Runtime<State>, String) {
    let mut rt = windows::launch();
    rt.click(RANDOM);
    wait(&mut rt, "#random", |s| {
        s.view_state().selected.as_deref() == Some(RANDOM)
    });
    let key = windows::open(&mut rt, RANDOM);
    (rt, key)
}

/// Core says so of the last snippet sent from #random. The demo's own core is out of it.
fn publish(rt: &mut Runtime<State>, phase: SnippetPhase) {
    let send = |c: &Command| match c {
        Command::Snippet(SnippetCommand::Send { from, .. }) => Some(*from),
        _ => None,
    };
    let from = rt.state.sent_commands().iter().filter_map(send).max();
    let from = from.expect("one was sent");
    let mut v = rt.state.view_state().clone();
    let send = SnippetSend {
        seq: from,
        from,
        phase,
    };
    v.snippets = Arc::new([(RANDOM.to_string(), send)].into());
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(rt);
}

#[test]
fn a_snippet_begun_in_it_goes_on_after_it_closed() {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, RANDOM);
    in_window(&mut rt, &key, |w| {
        open_dialog(w);
        click(w, "snippet-content");
        type_text(w, "fn begun()");
    });
    assert!(rt.request_close_window(&key));
    settle(&mut rt);
    wait(&mut rt, "core let go", |s| s.view_state().extra.is_empty());
    let again = windows::open(&mut rt, RANDOM);
    in_window(&mut rt, &again, |w| {
        open_dialog(w);
        assert!(has_text(w, "fn begun()"));
    });
}

/// Two dialogs on one box: the answer goes to the one that sent.
#[test]
fn a_send_of_one_window_leaves_the_draft_of_the_other_alone() {
    let (mut rt, key) = both_on_random();
    in_window(&mut rt, &key, |w| fill(w, "from beside"));
    rt.window_focus(true);
    fill(&mut rt, "from main");
    windows::to_front(&mut rt, &key);
    windows::hold_core(&mut rt);
    in_window(&mut rt, &key, |w| {
        press(w, Key::Enter, primary());
        settle(w);
        assert!(has_text(w, "Creating the snippet\u{2026}"));
    });
    publish(&mut rt, SnippetPhase::Sending { can_cancel: true });
    // The main window's can be written on, not sent; closing it stops nothing.
    assert!(info(&rt, "snippet-create").unwrap().disabled);
    assert!(!has_text(&rt, "Creating the snippet\u{2026}"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    let cancel = |c: &Command| matches!(c, Command::Snippet(SnippetCommand::Cancel { .. }));
    assert!(!rt.state.sent_commands().iter().any(cancel));
    open_dialog(&mut rt);
    assert_eq!(content(&mut rt).as_deref(), Some("from main"));

    publish(&mut rt, SnippetPhase::Sent);
    assert_eq!(content(&mut rt).as_deref(), Some("from main"));
    assert!(!info(&rt, "snippet-create").unwrap().disabled);
    in_window(&mut rt, &key, |w| {
        settle(w);
        assert!(!has_key(w, DIALOG));
        open_dialog(w);
        assert_eq!(content(w).as_deref(), Some(""));
    });
}

/// What it sent runs on, apart from what is filled in in the main window. Refused, both are there.
#[test]
fn a_window_that_closes_during_its_send_loses_nothing_of_either() {
    for (end, left) in [
        (SnippetPhase::Sent, "from main"),
        (
            SnippetPhase::Failed("No.".into()),
            "from main\n\nfrom beside",
        ),
    ] {
        let (mut rt, key) = both_on_random();
        fill(&mut rt, "from main");
        windows::to_front(&mut rt, &key);
        windows::hold_core(&mut rt);
        in_window(&mut rt, &key, |w| {
            fill(w, "from beside");
            press(w, Key::Enter, primary());
        });
        publish(&mut rt, SnippetPhase::Sending { can_cancel: false });
        let mut v = rt.state.view_state().clone();
        v.extra = Default::default();
        rt.state.publish_view(Arc::new(v));
        settle(&mut rt);
        assert_eq!(content(&mut rt).as_deref(), Some("from main"));
        publish(&mut rt, end);
        assert_eq!(content(&mut rt).as_deref(), Some(left));
    }
}
