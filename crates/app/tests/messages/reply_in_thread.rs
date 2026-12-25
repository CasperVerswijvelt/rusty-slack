//! "Reply in thread" in the message toolbar never does nothing: on a message without replies,
//! the second of a grouped run, in a DM, a group DM and a channel, the thread pane opens and is
//! seen, also in a narrow window (Casper's beta: the click did nothing).

use crate::support;
use rune::{Env, Runtime};
use rusty_slack::ui::{
    self,
    theme::{CHANNEL_MIN_W, THREAD_MIN_W},
};
use support::{demo_state, hover, info, settle, wait};

/// Clicks "Reply in thread" on the last grouped (headerless) message without replies of each of
/// `ids` that shows, in a window of `size`; returns the thread header's width after each.
fn reply_widths(size: (f32, f32), ids: &[&str]) -> Vec<(String, f32)> {
    let mut rt = Runtime::new(demo_state(), ui::view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    let mut out = Vec::new();
    for id in ids {
        rt.click(id);
        wait(&mut rt, "the conversation", |s| {
            s.view_state().selected.as_deref() == Some(id)
        });
        let list = info(&rt, "message-list").expect("the list").rect;
        let ts = rt
            .state
            .view_state()
            .messages
            .iter()
            .rev()
            .filter(|m| m.reply_count == 0 && (!m.show_header || id == &"CDEMOGEN"))
            .map(|m| m.ts.clone())
            .find(|ts| {
                info(&rt, ts).is_some_and(|e| {
                    e.rect[1] > list[1] + 60.0 && e.rect[1] + e.rect[3] < list[1] + list[3]
                })
            })
            .unwrap_or_else(|| panic!("{id}: no visible message to reply to"));
        hover(&mut rt, &ts);
        rt.click(&format!("reply-{ts}"));
        wait(&mut rt, "the thread", |s| {
            s.view_state()
                .thread
                .as_ref()
                .is_some_and(|t| t.root_ts == ts)
        });
        out.push((
            id.to_string(),
            info(&rt, "thread-header").map_or(0.0, |e| e.rect[2]),
        ));
        rt.click("thread-close");
        wait(&mut rt, "the pane closing", |s| {
            s.view_state().thread.is_none()
        });
    }
    out
}

const KINDS: [&str; 3] = ["DDEMO1", "GDEMO1", "CDEMOGEN"];

#[test]
fn reply_in_thread_opens_the_pane_in_a_dm_a_group_dm_and_a_channel() {
    for (id, w) in reply_widths((1200.0, 800.0), &KINDS) {
        assert!(w >= THREAD_MIN_W, "{id}: pane width {w}");
    }
}

#[test]
fn reply_in_thread_shows_the_pane_at_every_window_width() {
    // Beside the channel when both fit, else over the whole message area.
    for w in [732.0, 1000.0, 1060.0, 1080.0, 1100.0, 1400.0] {
        let size = (w, 800.0);
        for (id, hw) in reply_widths(size, &KINDS) {
            assert!(hw >= THREAD_MIN_W, "{id} at {size:?}: thread width {hw}");
        }
    }
}

/// Beside the channel the channel keeps `CHANNEL_MIN_W`; below that the thread has the area.
#[test]
fn the_thread_takes_the_message_area_when_the_channel_would_be_cramped() {
    let widths = |w: f32| -> (f32, f32) {
        let mut rt = Runtime::new(demo_state(), ui::view, (w, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        rt.click("DDEMO1");
        wait(&mut rt, "the dm", |s| {
            s.view_state().selected.as_deref() == Some("DDEMO1")
        });
        let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
        hover(&mut rt, &ts);
        rt.click(&format!("reply-{ts}"));
        wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
        let r = |k: &str| info(&rt, k).map_or(0.0, |e| e.rect[2]);
        (r("thread-header"), r("channel-header"))
    };
    let (thread, channel) = widths(1400.0);
    assert!(
        thread < 500.0 && channel >= CHANNEL_MIN_W,
        "{thread} {channel}"
    );
    let (thread, channel) = widths(1100.0);
    assert!(thread > 500.0 && channel == 0.0, "{thread} {channel}");
}
