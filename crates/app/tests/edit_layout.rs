//! The edit box's layout, read from the headless layout: in the narrowest thread pane nothing of
//! it overlaps or draws outside the box, and in the channel its sizes match the measurements of
//! Slack's own box (docs/reference/slack-ui.md, "Edit box in the message row").

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::Doc;
use std::sync::Arc;
use support::{demo_state, info, launch_lato, press, settle, wait};

type Rect = [f32; 4];

fn rect(rt: &Runtime<State>, k: &str) -> Rect {
    info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect
}

fn right(r: Rect) -> f32 {
    r[0] + r[2]
}

fn bottom(r: Rect) -> f32 {
    r[1] + r[3]
}

fn centre_y(r: Rect) -> f32 {
    r[1] + r[3] / 2.0
}

/// Makes the last row of the channel yours with a header and nothing above it, so the row is
/// the band.
fn own_last_channel_row(rt: &mut Runtime<State>) -> String {
    let mut own = String::new();
    rt.state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().unwrap());
        m.is_own = true;
        m.show_header = true;
        m.day_separator = None;
        m.new_divider = false;
        m.reactions.clear();
        m.edit_doc = Some(Doc::from_mrkdwn("one line of text"));
        own = m.ts.clone();
        v.last_own_ts = Some(own.clone());
    });
    rt.invalidate();
    settle(rt);
    own
}

#[test]
fn edit_box_matches_slacks_measurements() {
    let mut rt = launch_lato(demo_state(), true);
    let ts = own_last_channel_row(&mut rt);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    let (row, avatar, bx) = (
        rect(&rt, &ts),
        rect(&rt, &format!("author-avatar-{ts}")),
        rect(&rt, "edit"),
    );
    let strip = rect(&rt, "edit-strip");
    let input = rect(&rt, "edit-input");
    let (aa, emoji) = (rect(&rt, "edit-aa"), rect(&rt, "edit-emoji"));
    let (cancel, save) = (rect(&rt, "edit-cancel"), rect(&rt, "edit-save"));
    let pane = rect(&rt, "message-list");
    // Each within a pixel of Slack's own box (measured in pt at 100%).
    let n = |what: &str, got: f32, want: f32| {
        assert!(
            (got - want).abs() <= 1.0,
            "{what}: {got:.2}, Slack {want:.2}"
        );
    };
    n("avatar width", avatar[2], 36.0);
    n("avatar left from pane", avatar[0] - pane[0], 15.8);
    n("box top minus avatar top", bx[1] - avatar[1], 0.0);
    n("avatar to box", bx[0] - right(avatar), 7.7);
    n("box right from pane right", right(pane) - right(bx), 16.5);
    n("box height (strip, one line)", bx[3], 115.7);
    n("strip centre below box top", centre_y(strip) - bx[1], 19.5);
    n("text centre below box top", centre_y(input) - bx[1], 57.9);
    n(
        "bottom row centre below box top",
        centre_y(save) - bx[1],
        95.9,
    );
    n(
        "bottom row centre above box bottom",
        bottom(bx) - centre_y(save),
        19.8,
    );
    n("Cancel width", cancel[2], 63.0);
    n("Cancel height", cancel[3], 27.0);
    n("Save width", save[2], 56.0);
    n("Save height", save[3], 27.0);
    n("Cancel to Save gap", save[0] - right(cancel), 8.0);
    n("Save right inset", right(bx) - right(save), 6.4);
    n("Save bottom inset", bottom(bx) - bottom(save), 6.7);
    n(
        "Aa centre vs Save centre",
        centre_y(aa) - centre_y(save),
        0.0,
    );
    n(
        "emoji centre vs Save centre",
        centre_y(emoji) - centre_y(save),
        0.0,
    );
    n("band height", row[3], 132.6);
    n("box top below band top", bx[1] - row[1], 8.4);
    n(
        "box bottom above band bottom",
        bottom(row) - bottom(bx),
        8.4,
    );
}

/// The thread pane at its narrowest, with the newest reply yours and its edit box open.
fn narrow_thread_edit() -> (Runtime<State>, String) {
    let mut rt = launch_lato(demo_state(), true);
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    let grip = rect(&rt, "inspector-grip");
    let (x, y) = (grip[0] + grip[2] / 2.0, grip[1] + grip[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 600.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x + 600.0, y);
    let mut own = String::new();
    rt.state.edit_view(|v| {
        let t = v.thread.as_mut().unwrap();
        let m = Arc::make_mut(t.rows.last_mut().unwrap());
        m.is_own = true;
        m.show_header = true;
        m.edit_doc = Some(Doc::from_mrkdwn(
            "a reply that is long enough to wrap in a narrow pane",
        ));
        own = m.ts.clone();
        t.last_own_ts = Some(own.clone());
    });
    rt.invalidate();
    settle(&mut rt);
    rt.click("thread-composer-input");
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(own.as_str()));
    (rt, own)
}

#[test]
fn narrow_thread_edit_box_keeps_its_parts_inside() {
    let (rt, ts) = narrow_thread_edit();
    let bx = rect(&rt, "edit");
    let pane = rect(&rt, "inspector-grip");
    let row = rect(&rt, &format!("thread-{ts}"));
    assert!(bx[0] > pane[0], "the box is right of the grip");
    assert!(
        right(bx) <= right(row) + 0.5,
        "inside the row: {bx:?} in {row:?}"
    );
    let inside = |k: &str| {
        let r = rect(&rt, k);
        assert!(
            r[0] >= bx[0] - 0.5 && right(r) <= right(bx) + 0.5,
            "{k} {r:?} passes the box {bx:?}"
        );
        assert!(
            r[1] >= bx[1] - 0.5 && bottom(r) <= bottom(bx) + 0.5,
            "{k} {r:?} passes the box {bx:?}"
        );
        r
    };
    let strip = inside("edit-strip");
    let input = inside("edit-input");
    let cancel = inside("edit-cancel");
    let save = inside("edit-save");
    // Cancel and Save sit side by side under the field, in the bottom row.
    assert!(
        right(cancel) <= save[0] + 0.5,
        "Cancel left of Save without overlap"
    );
    assert!(cancel[1] >= bottom(input) - 0.5, "buttons under the field");
    assert!(input[1] >= bottom(strip) - 0.5, "field under the strip");
    // What is shown of the left buttons stays clear of Cancel.
    for k in ["edit-aa", "edit-emoji"] {
        if let Some(e) = info(&rt, k).filter(|e| e.rect[3] > 0.0) {
            let r = e.rect;
            if r[0] >= bx[0] && right(r) <= right(bx) + 0.5 && bottom(r) <= bottom(bx) + 0.5 {
                assert!(right(r) <= cancel[0] + 0.5, "{k} overlaps Cancel: {r:?}");
            }
        }
    }
}
