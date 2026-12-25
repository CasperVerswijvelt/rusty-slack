//! A snippet in its message (D10, D11): the preview lines, expanding and folding, a failed
//! load, the large view behind the card, and the row easing its height. Headless, demo data.

use rune::{Cursor, Key, Mods, Runtime, Tx};
use rusty_slack::ui::State;
use slack_core::{Command, MessageRow, TextFilesCommand, TextPreview};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::support;
use support::{
    click, demo_runtime_keys, focused_key, has_key, has_text, hover, info, press, settle, step,
    wait,
};

const SNIPPET: &str = "FDEMOTEXT1";
const LOG: &str = "FDEMOTEXT2";

/// The DM with the text files open.
fn dm() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    click(&mut rt, "DDEMO2");
    wait(&mut rt, "the DM", |s| {
        s.view_state().selected.as_deref() == Some("DDEMO2") && !s.view_state().messages.is_empty()
    });
    rt
}

fn row_of(rows: &[Arc<MessageRow>]) -> &Arc<MessageRow> {
    (rows.iter())
        .find(|m| m.files.iter().any(|f| f.id == SNIPPET))
        .expect("the snippet's message")
}

fn preview(s: &State) -> &TextPreview {
    let files = &row_of(&s.view_state().messages).files;
    files[0].text.as_ref().expect("a text file")
}

/// Lets core answer in wake-up commits, as in the app, until `done`.
fn answered(rt: &mut Runtime<State>, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(&rt.state) {
        assert!(Instant::now() < deadline, "core never answered");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx: &mut Tx| {
            tx.instant();
            s.wake_refresh(tx, false)
        });
        rt.frame(0.0);
    }
}

/// Changes the snippet's preview as core would publish it.
fn set(rt: &mut Runtime<State>, change: impl Fn(&mut TextPreview)) {
    rt.state.edit_view(|v| {
        let i = (v.messages.iter())
            .position(|m| m.files.iter().any(|f| f.id == SNIPPET))
            .expect("the snippet");
        let row = Arc::make_mut(&mut v.messages[i]);
        change(row.files[0].text.as_mut().expect("a text file"));
    });
    rt.invalidate();
    settle(rt);
}

fn sent(rt: &Runtime<State>) -> Vec<TextFilesCommand> {
    (rt.state.sent_commands().iter())
        .filter_map(|c| match c {
            Command::TextFiles(c) => Some(c.clone()),
            _ => None,
        })
        .collect()
}

fn expand_command(rt: &Runtime<State>) -> TextFilesCommand {
    TextFilesCommand::Expand {
        channel: "DDEMO2".into(),
        ts: row_of(&rt.state.view_state().messages).ts.clone(),
        file_id: SNIPPET.into(),
    }
}

fn lines(rt: &Runtime<State>, prefix: &str) -> usize {
    let start = format!("{prefix}snippet-line-{SNIPPET}-");
    (rt.elements().iter())
        .filter(|e| (e.key.as_deref()).is_some_and(|k| k.starts_with(&start)) && !e.exiting)
        .count()
}

fn more() -> String {
    format!("text-more-{SNIPPET}")
}

fn expand(rt: &mut Runtime<State>) {
    click(rt, &more());
    answered(rt, |s| preview(s).expanded);
    settle(rt);
}

#[test]
fn the_preview_is_drawn_and_a_file_without_one_stays_a_card() {
    let rt = dm();
    assert_eq!(lines(&rt, ""), 5);
    assert!(has_key(&rt, &more()) && has_text(&rt, "Show 95 more lines"));
    assert!(has_key(&rt, &format!("file-open-{SNIPPET}")));
    assert!(has_key(&rt, &format!("download-{SNIPPET}")));
    assert!(has_key(&rt, &format!("file-{LOG}")));
    assert!(!has_key(&rt, &format!("snippet-box-{LOG}")));
}

#[test]
fn show_more_expands_and_show_less_folds() {
    let mut rt = dm();
    let expand_sent = expand_command(&rt);
    expand(&mut rt);
    assert_eq!(sent(&rt), [expand_sent]);
    assert_eq!(lines(&rt, ""), 100);
    assert!(has_text(&rt, "Show less") && has_text(&rt, "Open to see all 140 lines"));
    click(&mut rt, &more());
    answered(&mut rt, |s| !preview(s).expanded);
    settle(&mut rt);
    assert_eq!(
        sent(&rt).last(),
        Some(&TextFilesCommand::Fold {
            file_id: SNIPPET.into()
        })
    );
    assert_eq!(lines(&rt, ""), 5);
}

#[test]
fn the_control_is_reached_and_pressed_by_keyboard() {
    let mut rt = dm();
    click(&mut rt, &format!("file-open-{SNIPPET}"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    // From the card's head, past its Download button.
    for _ in 0..4 {
        if focused_key(&rt) == Some(more()) {
            break;
        }
        press(&mut rt, Key::Tab, Mods::NONE);
    }
    assert_eq!(focused_key(&rt), Some(more()));
    // Space, as on the other buttons of a message.
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    answered(&mut rt, |s| preview(s).expanded);
}

#[test]
fn a_load_in_flight_takes_no_press_and_a_failed_one_offers_retry() {
    let mut rt = dm();
    set(&mut rt, |p| p.loading = true);
    assert!(has_text(&rt, "Loading…"));
    click(&mut rt, &more());
    assert_eq!(sent(&rt), []);
    set(&mut rt, |p| {
        p.loading = false;
        p.error = Some("Couldn't load the file".into());
    });
    assert!(has_text(&rt, "Couldn't load the file") && has_text(&rt, "Retry"));
    let again = expand_command(&rt);
    click(&mut rt, &more());
    assert_eq!(sent(&rt), [again]);
}

#[test]
fn where_core_gives_no_button_there_is_none() {
    let mut rt = dm();
    set(&mut rt, |p| p.more_label = None);
    assert_eq!(lines(&rt, ""), 5);
    assert!(!has_key(&rt, &more()));
}

#[test]
fn the_head_and_the_footer_open_the_large_view_and_get_the_focus_back() {
    let mut rt = dm();
    expand(&mut rt);
    let footer = format!("text-open-{SNIPPET}");
    // The footer is below the window's edge until the list shows it.
    for key in [footer, format!("file-open-{SNIPPET}")] {
        rt.update(|_, tx| tx.scroll_into_view(key.clone()));
        settle(&mut rt);
        click(&mut rt, &key);
        settle(&mut rt);
        assert_eq!(rt.state.viewer_file(), Some(SNIPPET), "{key}");
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
        assert_eq!(focused_key(&rt), Some(key));
    }
}

#[test]
fn a_click_on_the_lines_opens_the_large_view_and_a_drag_selects() {
    let mut rt = dm();
    let line = format!("snippet-line-{SNIPPET}-0");
    let r = info(&rt, &line).expect("a line").rect;
    let y = r[1] + r[3] / 2.0;
    rt.pointer_move(r[0] + 2.0, y);
    assert_eq!(rt.cursor(), Cursor::Pointer);
    rt.pointer_down(r[0] + 2.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(r[0] + 60.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(r[0] + 60.0, y);
    settle(&mut rt);
    assert!(rt.selected_text().is_some_and(|t| !t.is_empty()));
    assert_eq!(rt.state.viewer_file(), None, "a selection");
    click(&mut rt, &line);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(SNIPPET));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(format!("file-open-{SNIPPET}")));
}

#[test]
fn the_thread_pane_expands_it_too() {
    let mut rt = dm();
    let ts = row_of(&rt.state.view_state().messages).ts.clone();
    hover(&mut rt, &ts);
    click(&mut rt, &format!("reply-{ts}"));
    wait(&mut rt, "the thread", |s| {
        (s.view_state().thread.as_ref()).is_some_and(|t| !t.rows.is_empty())
    });
    assert_eq!(lines(&rt, "thread-"), 5);
    click(&mut rt, &format!("thread-{}", more()));
    wait(&mut rt, "the lines", |s| {
        let t = s.view_state().thread.as_ref().unwrap();
        row_of(&t.rows).files[0].text.as_ref().unwrap().expanded
    });
    assert_eq!(lines(&rt, "thread-"), 100);
}

/// Presses the button and lets core answer in a wake-up commit, as in the app; then the
/// snippet's [row height, row below's top] per frame, from before the press.
fn frames(rt: &mut Runtime<State>, ts: &str, below: &str) -> Vec<[f32; 2]> {
    let at = |rt: &Runtime<State>| {
        let row = info(rt, ts).expect("the row").rect;
        [row[3], info(rt, below).expect("the row below").rect[1]]
    };
    let was = preview(&rt.state).expanded;
    let mut out = vec![at(rt)];
    click(rt, &more());
    answered(rt, |s| preview(s).expanded != was);
    out.push(at(rt));
    for _ in 0..30 {
        step(rt, 1.0 / 60.0);
        out.push(at(rt));
    }
    out
}

/// The height moves over frames, never more than a third of the way in one, and the row below
/// stays (the list is at its bottom).
fn assert_eases(f: &[[f32; 2]], what: &str) {
    let (first, last) = (f[0], f[f.len() - 1]);
    let by = (last[0] - first[0]).abs();
    assert!(by > 60.0, "{what}: {f:?}");
    let step = (f.windows(2).map(|w| (w[1][0] - w[0][0]).abs())).fold(0.0, f32::max);
    assert!(step < by * 0.35, "{what}: jumps {step}: {f:?}");
    assert!(
        f.iter().all(|r| (r[1] - first[1]).abs() < 0.5),
        "{what}: the row below stays: {f:?}"
    );
}

#[test]
fn expanding_and_folding_ease_the_row() {
    let mut rt = dm();
    let rows = &rt.state.view_state().messages;
    let i = rows.len() - 2;
    let (ts, below) = (rows[i].ts.clone(), rows[i + 1].ts.clone());
    assert_eq!(row_of(rows).ts, ts);
    assert_eases(&frames(&mut rt, &ts, &below), "more");
    // "Show less" is at the end of 100 lines, the row's top long out of sight.
    rt.update(|_, tx| tx.scroll_into_view(more()));
    settle(&mut rt);
    assert_eases(&frames(&mut rt, &ts, &below), "less");
    assert!(has_key(&rt, &more()));

    // Reduce Motion is one global switch: this runs last in the same test.
    rt.set_system_reduced_motion(true);
    rt.frame(1.0 / 60.0);
    let f = frames(&mut rt, &ts, &below);
    let last = f[f.len() - 1];
    assert!(last[0] - f[0][0] > 60.0, "it opens: {f:?}");
    assert!(
        f[1..].iter().all(|r| (r[0] - last[0]).abs() < 0.5),
        "final at the first frame: {f:?}"
    );
    // And the button under the lines still takes its press.
    frames(&mut rt, &ts, &below);
    assert_eq!(lines(&rt, ""), 5);
}
