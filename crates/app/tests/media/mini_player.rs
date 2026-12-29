//! The bar of a clip whose message is away: the space it takes, what it says and reaches, where
//! the focus goes, and "Go to message". Headless, on the demo's clips with a fake player.

use crate::clip_rig::*;
use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{ClipPhase, Pane, State};
use slack_core::{ClipKey, ClipLoadState, Command, MessageRow};
use std::sync::Arc;
use std::time::Duration;
use support::{count, focused_key, has_key, info, press, primary, settle, step, type_text, wait};

/// The window, narrow, and what a 13 inch screen holds at 200%.
const SIZES: [(&str, (f32, f32)); 3] = [
    ("normal", (1200.0, 800.0)),
    ("narrow", (732.0, 540.0)),
    ("zoom200", (640.0, 387.5)),
];
const BAR: &str = "clip-bar";
const BAR_PLAY: &str = "bar-clip-play-FDEMOCLIP1";
const GO: &str = "bar-clip-go-FDEMOCLIP1";
const CLOSE: &str = "bar-clip-close-FDEMOCLIP1";

fn bottom(r: [f32; 4]) -> f32 {
    r[1] + r[3]
}

/// Plays `file` and, where its message is then still in sight, leaves for another channel.
fn away(rt: &mut Runtime<State>, file: &str) -> ClipKey {
    let clip = play(rt, file);
    newest(rt);
    redraw(rt);
    if rt.state.clip_bar().is_none() {
        let other = other_channel(rt);
        open(rt, &other);
        redraw(rt);
    }
    assert!(rt.state.clip_bar().is_some(), "{}", clip.file_id);
    redraw(rt);
    clip
}

fn newest(rt: &mut Runtime<State>) {
    rt.update(|_, tx| tx.scroll_to_bottom_instant("message-list"));
    settle(rt);
}

/// The newest message's row ends above the message box.
fn at_newest(rt: &Runtime<State>, what: &str) {
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    let (row, field) = (rect(rt, &ts), rect(rt, "composer-input"));
    assert!(bottom(row) <= field[1] + 1.0, "{what}: {row:?} {field:?}");
    assert!(bottom(row) > field[1] - 80.0, "{what}: {row:?} {field:?}");
}

#[test]
fn the_bar_takes_its_own_space() {
    for (what, size) in SIZES {
        let (mut rt, _players) = rig_sized(size);
        at_newest(&rt, what);
        away(&mut rt, VIDEO);
        let bar = rect(&rt, BAR);
        assert_eq!(
            (bar[0], bar[2], bar[3], bottom(bar)),
            (0.0, size.0, 44.0, size.1),
            "{what}"
        );
        for k in ["composer-input", "composer-send"] {
            assert!(bottom(rect(&rt, k)) <= bar[1], "{what}: {k}");
        }
        at_newest(&rt, what);
        for k in [BAR_PLAY, "bar-clip-seek-FDEMOCLIP1", GO, CLOSE] {
            let r = rect(&rt, k);
            assert!(r[0] >= 0.0 && r[0] + r[2] <= size.0, "{what}: {k} {r:?}");
            assert!(r[1] >= bar[1] && bottom(r) <= size.1, "{what}: {k} {r:?}");
        }
        assert!(rect(&rt, "clip-bar-picture")[2] > 0.0, "{what}");
        if what == "zoom200" {
            // What is left to read in.
            let list = rect(&rt, "message-list");
            let seen = rect(&rt, "composer-input")[1] - list[1];
            assert!(seen >= 120.0, "{seen}");
        }
        rt.state.close_clip_bar();
        redraw(&mut rt);
        assert!(!has_key(&rt, BAR), "{what}");
        at_newest(&rt, what);
    }
}

#[test]
fn a_covering_thread_is_not_covered() {
    let (mut rt, _players) = rig_sized((732.0, 540.0));
    play(&mut rt, VIDEO);
    open_thread(&mut rt);
    redraw(&mut rt);
    let bar = rect(&rt, BAR);
    assert!(bottom(rect(&rt, "thread-composer-input")) <= bar[1]);
}

#[test]
fn the_rail_keeps_more_in_sight_over_the_bar_at_200_percent() {
    let (mut rt, _players) = rig_sized((640.0, 387.5));
    away(&mut rt, VOICE);
    let (more, scroll) = (rect(&rt, "rail-tile-More"), rect(&rt, "rail-scroll"));
    assert!(bottom(more) <= bottom(scroll) + 0.5, "{more:?} {scroll:?}");
    assert!(rect(&rt, "rail-tile-Home")[1] >= scroll[1], "{scroll:?}");
}

#[test]
fn the_bar_is_a_named_landmark_with_named_controls() {
    let (mut rt, _players) = rig_sized((732.0, 540.0));
    rt.on_key = Some(rusty_slack::ui::on_key);
    away(&mut rt, VIDEO);
    let bar = info(&rt, BAR).unwrap();
    assert_eq!(
        (bar.role, bar.accessible_name.as_deref()),
        ("region", Some("Clip player"))
    );
    let names = controls(&rt, BAR);
    let title = rt.state.clip_bar().unwrap().title;
    for verb in ["Pause", "Turn sound off", "Go to message", "Close"] {
        let found = names
            .iter()
            .any(|n| *n == format!("{verb} {title}") || *n == format!("{verb}, {title}"));
        assert!(found, "{verb}: {names:?}");
    }
    assert!(
        names
            .iter()
            .any(|n| n.ends_with(&format!(", {title}")) && n.contains("0:")),
        "{names:?}"
    );

    // Tab goes through them in the order they show.
    rt.update(|_, tx| tx.focus(BAR_PLAY, true));
    rt.frame(1.0 / 60.0);
    let mut seen = vec![focused_key(&rt).unwrap()];
    for _ in 0..4 {
        press(&mut rt, Key::Tab, Mods::NONE);
        seen.push(focused_key(&rt).unwrap());
    }
    let want = [
        BAR_PLAY,
        "bar-clip-seek-FDEMOCLIP1",
        "bar-clip-sound-FDEMOCLIP1",
        GO,
        CLOSE,
    ];
    assert_eq!(seen, want);

    // F6 reaches it from the message box.
    rt.update(|_, tx| tx.focus("composer-input", true));
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Function(6), Mods::NONE);
    let at = focused_key(&rt).unwrap_or_default();
    assert!(at.starts_with("bar-clip-"), "{at}");

    // Paused, its button says so.
    rt.state.press_bar_clip();
    redraw(&mut rt);
    let play = info(&rt, BAR_PLAY).unwrap().accessible_name;
    assert_eq!(play, Some(format!("Play {title}")));
}

#[test]
fn focus_in_the_bar_goes_on_when_it_goes() {
    let (mut rt, _players) = rig_sized((732.0, 540.0));
    away(&mut rt, VIDEO);
    // Opening it took no focus.
    let at = focused_key(&rt).unwrap_or_default();
    assert!(!at.starts_with("bar-"), "{at}");
    rt.update(|_, tx| tx.focus(CLOSE, true));
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));

    let clip = away(&mut rt, VIDEO).ts;
    // Held, so that it does not play to its end here.
    rt.state.press_bar_clip();
    redraw(&mut rt);
    rt.update(|_, tx| tx.focus(GO, true));
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    // The other channel is left for the message's, and its list draws.
    wait(&mut rt, "the message", |s| {
        s.view_state().messages.iter().any(|m| m.ts == clip)
    });
    redraw(&mut rt);
    assert!(!has_key(&rt, BAR));
    assert_eq!(focused_key(&rt).as_deref(), Some("clip-play-FDEMOCLIP1"));
}

/// Its row is loaded and the list stays mounted: the list is scrolled all the same.
#[test]
fn go_to_message_in_the_same_conversation() {
    // Low enough that the list's end has neither clip in sight.
    for (what, size) in [("low", (1200.0, 500.0)), SIZES[1], SIZES[2]] {
        for file in [VIDEO, VOICE] {
            let (mut rt, players) = rig_sized(size);
            let clip = play(&mut rt, file);
            newest(&mut rt);
            redraw(&mut rt);
            assert!(rt.state.clip_bar().is_some(), "{what}: {file} left no bar");
            rt.state.go_to_clip_message();
            redraw(&mut rt);
            wait(&mut rt, &format!("{what}: {file}"), |s| {
                s.clip_bar().is_none()
            });
            let (row, list) = (rect(&rt, &clip.ts), rect(&rt, "message-list"));
            assert!(
                row[1] < bottom(list) && bottom(row) > list[1],
                "{what}: {row:?}"
            );
            assert!(!has_key(&rt, BAR), "{what}");
            assert!(!player(&players, 0).borrow().dropped, "{what}");
        }
    }
}

/// The thread is open already, so opening it again shows nothing new.
#[test]
fn go_to_message_in_a_thread_scrolled_away_from_its_root() {
    let (mut rt, _players) = rig_sized((640.0, 387.5));
    open_thread(&mut rt);
    let clip = play_in(&mut rt, Pane::THREAD, VIDEO);
    publish(&mut rt, |view| {
        let thread = view.thread.as_mut().unwrap();
        let mut rows = thread.rows.to_vec();
        let reply: MessageRow = (*rows[1]).clone();
        for i in 0..30 {
            let mut more = reply.clone();
            more.ts = format!("2000000000.{i:06}");
            more.files = Default::default();
            rows.push(Arc::new(more));
        }
        thread.rows = rows;
    });
    redraw(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("thread-2000000000.000029"));
    settle(&mut rt);
    redraw(&mut rt);
    assert!(rt.state.clip_bar().is_some(), "{}", clip.ts);
    rt.state.go_to_clip_message();
    redraw(&mut rt);
    wait(&mut rt, "the root", |s| s.clip_bar().is_none());
}

/// New message's field takes it; a view with no message box gets its first control.
#[test]
fn focus_in_the_bar_goes_on_where_there_is_no_message_box() {
    let close = |rt: &mut Runtime<State>| {
        rt.update(|_, tx| tx.focus(CLOSE, true));
        rt.frame(1.0 / 60.0);
        press(rt, Key::Text(" ".into()), Mods::NONE);
        settle(rt);
        assert!(!has_key(rt, BAR));
    };

    let (mut rt, _players) = rig_sized((732.0, 540.0));
    rt.on_key = Some(rusty_slack::ui::on_key);
    away(&mut rt, VIDEO);
    press(&mut rt, Key::Command('n'), primary());
    settle(&mut rt);
    close(&mut rt);
    type_text(&mut rt, "hi");
    let typed = [rt.state.new_message_text()];
    let at = focused_key(&rt);
    assert_eq!(typed, [Some("hi")], "{at:?}");

    let (mut rt, _players) = rig_sized((1200.0, 800.0));
    play(&mut rt, VIDEO);
    rt.click("rail-tile-Files");
    wait(&mut rt, "files", |s| s.view_state().view.is_some());
    redraw(&mut rt);
    close(&mut rt);
    let at = focused_key(&rt).expect("a focus");
    let path = info(&rt, &at).unwrap().path;
    assert!(path.contains("/main-pane/"), "{path}");
}

/// The jump ends without the message, or with cached rows that have it out of sight: its later
/// return takes the focus from nobody.
#[test]
fn a_failed_go_to_message_is_forgotten() {
    for cached in [false, true] {
        let (mut rt, _players) = rig_sized((732.0, 540.0));
        let all = rt.state.view_state().messages.clone();
        let clip = away(&mut rt, VIDEO);
        rt.state.press_bar_clip();
        redraw(&mut rt);
        rt.update(|_, tx| tx.focus(GO, true));
        rt.frame(1.0 / 60.0);
        rt.state.go_to_clip_message();
        let later: Vec<_> = all.iter().filter(|m| m.ts > clip.ts).cloned().collect();
        // Core's answer: the conversation without the message, or as cached, not highlighted.
        let rows = if cached { all.clone() } else { later };
        publish(&mut rt, |v| {
            v.open.selected = Some(HELP_DESK.into());
            v.open.messages = rows;
            v.open.has_older = true;
            v.open.highlight = None;
            v.open.highlight_seq += 1;
            v.open.thread = None;
        });
        redraw(&mut rt);
        assert!(has_key(&rt, BAR), "cached: {cached}");
        rt.update(|_, tx| tx.focus("composer-input", true));
        rt.frame(1.0 / 60.0);
        publish(&mut rt, |v| v.open.messages = all);
        rt.update(|_, tx| tx.scroll_into_view(clip.ts.clone()));
        redraw(&mut rt);
        assert!(!has_key(&rt, BAR), "the message is back");
        let at = focused_key(&rt);
        assert_eq!(at.as_deref(), Some("composer-input"), "cached: {cached}");
    }
}

/// Its player is refused in the same view as the switch, before anything looked where it is.
#[test]
fn a_clip_that_cannot_play_as_you_leave_is_toasted() {
    let (mut rt, _players) = rig();
    let video = key(&rt, Pane::CHANNEL, VIDEO);
    rt.state.toggle_clip(Pane::CHANNEL, &video);
    let other = other_channel(&rt);
    publish(&mut rt, |v| {
        v.open.selected = Some(other);
        v.open.messages = Vec::new();
        v.clip_load = Some(slack_core::ClipLoad {
            key: video,
            seq: 1000,
            state: ClipLoadState::TooLarge,
        });
    });
    let toasted = |c: &Command| matches!(c, Command::ShowToast { .. });
    assert_eq!(count(&rt, toasted), 1);
}

/// A thread list that comes back during its exit fade: the bar follows it all the same.
#[test]
fn a_thread_swapped_away_and_back_mid_fade_leaves_no_bar() {
    let (mut rt, players) = tall();
    open_thread(&mut rt);
    let clip = play_in(&mut rt, Pane::THREAD, VIDEO);
    redraw(&mut rt);
    assert!(!has_key(&rt, BAR));
    let here = rt.state.view_state().thread.clone().unwrap();
    // Another thread, with its own message.
    let mut there = here.clone();
    there.root_ts = "other".into();
    let mut row: MessageRow = (*there.rows[0]).clone();
    row.ts = "other".into();
    row.files = Default::default();
    there.rows = vec![Arc::new(row)];
    let swap = |rt: &mut Runtime<State>, thread| {
        rt.state.edit_view(|v| v.thread = Some(thread));
        rt.invalidate();
        step(rt, 1.0 / 60.0);
    };
    swap(&mut rt, there);
    step(&mut rt, 1.0 / 60.0);
    assert!(has_key(&rt, BAR), "the bar opened in between");
    swap(&mut rt, here);
    redraw(&mut rt);
    assert!(!has_key(&rt, BAR), "its message is in sight");
    assert_eq!(view(&rt, Pane::THREAD, &clip).phase, ClipPhase::Playing);
    assert!(!player(&players, 0).borrow().dropped);
}

/// Nothing ticks while it is paused: the message coming back has to draw its own frames.
#[test]
fn a_paused_bar_goes_when_its_message_comes_back_with_no_input() {
    let (mut rt, _players) = rig_sized((732.0, 540.0));
    let clip = away(&mut rt, VIDEO);
    rt.state.press_bar_clip();
    redraw(&mut rt);
    rt.state.notification_clicked(HELP_DESK, None);
    settle(&mut rt);
    assert!(has_key(&rt, BAR), "out of sight");
    rt.update(|_, tx| tx.scroll_into_view(clip.ts.clone()));
    // The scroll's own frame, then only the frames the app asks for.
    step(&mut rt, 1.0 / 60.0);
    for _ in 0..600 {
        if !rt.animating() && !rt.stale() {
            break;
        }
        step(&mut rt, 1.0 / 60.0);
    }
    assert!(rt.state.clip_bar().is_none() && !has_key(&rt, BAR));
}

#[test]
fn no_wake_while_nothing_plays_and_while_paused() {
    let (mut rt, _players) = rig_sized((732.0, 540.0));
    let ticking = |rt: &Runtime<State>| {
        rt.next_wake()
            .is_some_and(|d| d <= Duration::from_millis(100))
    };
    settle(&mut rt);
    assert!(!ticking(&rt) && !has_key(&rt, BAR));
    away(&mut rt, VIDEO);
    assert!(ticking(&rt));
    rt.state.press_bar_clip();
    redraw(&mut rt);
    assert!(has_key(&rt, BAR) && !ticking(&rt), "paused");
}

#[test]
fn it_is_gone_once_folded_shut_and_at_once_with_reduced_motion() {
    for reduced in [false, true] {
        let (mut rt, _players) = rig_sized((732.0, 540.0));
        rt.set_system_reduced_motion(reduced);
        away(&mut rt, VIDEO);
        rt.state.close_clip_bar();
        rt.invalidate();
        step(&mut rt, 1.0 / 60.0);
        step(&mut rt, 1.0 / 60.0);
        assert_eq!(has_key(&rt, BAR), !reduced, "shutting");
        settle(&mut rt);
        assert!(!has_key(&rt, BAR) && !has_key(&rt, "clip-bar-fold"));
    }
}
