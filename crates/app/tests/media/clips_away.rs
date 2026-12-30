//! A clip whose message is away: it plays on, `clip_bar` says when the bar is to be open and
//! what it shows, and what stops it. Headless, on the demo's clips with a fake player.

use crate::clip_rig::*;
use crate::support;
use rune::{PlayerState, Runtime};
use rusty_slack::ui::{self, ClipPhase, Pane, State};
use slack_core::{ClipKey, ClipLoadState, Command, MessageRow};
use std::sync::Arc;
use support::{count, settle, wait};

fn bar(rt: &Runtime<State>) -> Option<ClipPhase> {
    rt.state.clip_bar().map(|b| b.clip.phase)
}

fn redrawn(rt: &mut Runtime<State>) {
    rt.invalidate();
    settle(rt);
}

fn to_channel(rt: &mut Runtime<State>, channel: &str) {
    open(rt, channel);
    redrawn(rt);
}

fn to_workspace(rt: &mut Runtime<State>, other: bool) {
    let (teams, active) = rt.state.workspace_teams();
    let to = if other { 1 - active } else { active };
    rt.click(&format!("workspace-tile-{}", teams[to]));
    settle(rt);
}

/// Player 0 still plays: never paused, never freed.
fn plays_on(players: &Players, what: &str) {
    assert_eq!(players.borrow().len(), 1, "{what}: the same player");
    let made = player(players, 0);
    let made = made.borrow();
    assert!(!made.dropped, "{what}");
    let paused = made.calls.iter().any(|c| c == "pause");
    assert!(!paused, "{what}: {:?}", made.calls);
}

/// Newer messages than the clips', enough to fill the window.
fn fill(rt: &mut Runtime<State>) {
    publish(rt, |v| {
        let last = v.messages.last().unwrap().clone();
        v.messages.extend((0..60).map(|i| {
            let mut row: MessageRow = (*last).clone();
            row.ts = format!("2000000000.{i:06}");
            row.files.clear();
            row.run = None;
            Arc::new(row)
        }));
    });
    settle(rt);
}

fn show(rt: &mut Runtime<State>, ts: &str) {
    let ts = ts.to_string();
    rt.update(|_, tx| tx.scroll_into_view(ts));
    settle(rt);
}

/// A scroll flips it both ways, and a list that opens without the clip in sight keeps the bar
/// in every frame: the rows its last list showed say nothing.
#[test]
fn scrolling_the_message_away_opens_the_bar() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    fill(&mut rt);
    show(&mut rt, &video.ts);
    assert_eq!(bar(&rt), None, "in sight");
    let newest = rt.state.view_state().messages.last().unwrap().ts.clone();
    show(&mut rt, &newest);
    assert_eq!(bar(&rt), Some(ClipPhase::Playing));
    let shown = rt.state.clip_bar().unwrap();
    assert!(!shown.sender.is_empty() && !shown.title.is_empty());
    assert_eq!(shown.clip.duration, Some(10.0));
    show(&mut rt, &video.ts);
    assert_eq!(bar(&rt), None, "back in sight");
    plays_on(&players, "scroll");

    // Left while in sight, for a view: the list comes back at its end, without the clip.
    rt.click("rail-tile-Files");
    wait(&mut rt, "files", |s| s.view_state().view.is_some());
    redrawn(&mut rt);
    assert_eq!(bar(&rt), Some(ClipPhase::Playing));
    rt.state.notification_clicked(HELP_DESK, None);
    for i in 0..30 {
        support::step(&mut rt, 1.0 / 60.0);
        assert!(bar(&rt).is_some(), "frame {i}");
    }
}

#[test]
fn plays_on_wherever_you_go() {
    type Go = fn(&mut Runtime<State>);
    let ways: [(&str, Go, Go); 3] = [
        (
            "conversation",
            |rt| {
                let other = other_channel(rt);
                to_channel(rt, &other);
            },
            |rt| to_channel(rt, HELP_DESK),
        ),
        (
            "view",
            |rt| {
                rt.click("rail-tile-Files");
                wait(rt, "files", |s| s.view_state().view.is_some());
                redrawn(rt);
            },
            |rt| to_channel(rt, HELP_DESK),
        ),
        (
            "workspace",
            |rt| to_workspace(rt, true),
            |rt| to_workspace(rt, true),
        ),
    ];
    for (what, go, back) in ways {
        let (mut rt, players) = tall();
        play(&mut rt, VIDEO);
        redrawn(&mut rt);
        assert_eq!(bar(&rt), None, "{what}");
        go(&mut rt);
        assert_eq!(bar(&rt), Some(ClipPhase::Playing), "{what}");
        back(&mut rt);
        assert_eq!(bar(&rt), None, "{what}: back");
        plays_on(&players, what);
    }

    let (mut rt, players) = tall();
    open_thread(&mut rt);
    play_in(&mut rt, Pane::THREAD, REPLY);
    redrawn(&mut rt);
    assert_eq!(bar(&rt), None);
    rt.click("thread-close");
    wait(&mut rt, "no thread", |s| s.view_state().thread.is_none());
    redrawn(&mut rt);
    assert_eq!(bar(&rt), Some(ClipPhase::Playing), "thread closed");
    open_thread(&mut rt);
    redrawn(&mut rt);
    assert_eq!(bar(&rt), None, "thread open again");
    plays_on(&players, "thread");
}

#[test]
fn a_load_goes_on_while_away_and_a_failure_is_toasted() {
    let (mut rt, players) = rig();
    let video = key(&rt, Pane::CHANNEL, VIDEO);
    rt.state.toggle_clip(Pane::CHANNEL, &video);
    let other = other_channel(&rt);
    open(&mut rt, &other);
    wait(&mut rt, "the player", |s| {
        s.clip_bar()
            .is_some_and(|b| b.clip.phase == ClipPhase::Playing)
    });
    assert_eq!((cancels(&rt, &video), players.borrow().len()), (0, 1));

    // Its player fails: no card is in sight to say so.
    player(&players, 0).borrow_mut().state = PlayerState::Failed(String::new());
    redrawn(&mut rt);
    let toasted = |c: &Command| matches!(c, Command::ShowToast { .. });
    assert_eq!(count(&rt, toasted), 1);
    assert_eq!(bar(&rt), None);
}

#[test]
fn a_clip_paused_inline_is_freed_on_leaving_and_one_paused_in_the_bar_stays() {
    let (mut rt, players) = tall();
    let video = play(&mut rt, VIDEO);
    rt.state.toggle_clip(Pane::CHANNEL, &video);
    let other = other_channel(&rt);
    to_channel(&mut rt, &other);
    assert_stopped(&rt, &players, &video);
    assert_eq!(bar(&rt), None);
    to_channel(&mut rt, HELP_DESK);

    play(&mut rt, VIDEO);
    to_channel(&mut rt, &other);
    rt.state.press_bar_clip();
    redrawn(&mut rt);
    assert_eq!(bar(&rt), Some(ClipPhase::Paused));
    // Every way of leaving again.
    to_workspace(&mut rt, true);
    to_workspace(&mut rt, true);
    rt.click("rail-tile-Files");
    redrawn(&mut rt);
    assert_eq!(bar(&rt), Some(ClipPhase::Paused));
    assert!(!player(&players, 1).borrow().dropped);
    // Back in sight it is the message's again.
    to_channel(&mut rt, HELP_DESK);
    assert_eq!(bar(&rt), None);
    assert!(!player(&players, 1).borrow().dropped);

    // Another clip replaces the one in the bar.
    to_channel(&mut rt, &other);
    to_channel(&mut rt, HELP_DESK);
    let voice = play(&mut rt, VOICE);
    assert!(player(&players, 1).borrow().dropped);
    to_channel(&mut rt, &other);
    assert_eq!(
        rt.state.clip_bar().unwrap().kind,
        slack_core::ClipKind::Audio
    );
    assert_eq!(cancels(&rt, &voice), 0);
}

#[test]
fn what_stops_an_away_clip() {
    type Stop = fn(&mut Runtime<State>, &ClipKey, &Players);
    let ways: [(&str, Stop); 6] = [
        ("close", |rt, _, _| rt.state.close_clip_bar()),
        ("sign out", |rt, _, _| {
            // Of its own workspace.
            to_workspace(rt, false);
            rt.click("workspace-menu-signout");
            settle(rt);
            rt.click("sign-out-confirm-signout");
        }),
        ("deleted elsewhere", |rt, video, _| {
            answer(rt, video, ClipLoadState::Gone)
        }),
        ("file deleted", |rt, video, _| {
            to_channel(rt, HELP_DESK);
            let file = video.file_id.clone();
            publish(rt, |v| v.deleted_files = Arc::new([file].into()));
        }),
        ("end", |rt, _, players| {
            player(players, 0).borrow_mut().state = PlayerState::Ended;
            redrawn(rt);
        }),
        ("window closed", |rt, _, _| rt.state.window_closed()),
    ];
    for (what, stop) in ways {
        let (mut rt, players) = rig();
        let video = play(&mut rt, VIDEO);
        let other = other_channel(&rt);
        to_channel(&mut rt, &other);
        assert!(bar(&rt).is_some(), "{what}");
        stop(&mut rt, &video, &players);
        assert_eq!(bar(&rt), None, "{what}");
        assert_stopped(&rt, &players, &video);
    }
}

#[test]
fn the_bars_controls_work_from_another_workspace() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    to_workspace(&mut rt, true);
    let made = player(&players, 0);
    rt.state.seek_bar_clip(3.0);
    rt.state.step_bar_clip(true);
    rt.state.next_bar_speed();
    rt.state.toggle_bar_sound();
    let shown = rt.state.clip_bar().unwrap().clip;
    assert_eq!((shown.position, shown.speed, shown.muted), (8.0, 1.5, true));
    assert_eq!((made.borrow().rate, made.borrow().muted), (1.5, true));
    rt.state.drag_bar_clip(10.0);
    assert_eq!(made.borrow().calls.last().unwrap(), "seek 10");
    assert!(made.borrow().calls.contains(&"pause".to_string()), "held");
    rt.state.end_bar_drag();
    assert_eq!(made.borrow().calls.last().unwrap(), "play");
    rt.state.press_bar_clip();
    assert_eq!(bar(&rt), Some(ClipPhase::Paused));
    rt.state.close_clip_bar();
    assert_eq!(bar(&rt), None);
    assert_stopped(&rt, &players, &video);

    // A press while it loads stops the load.
    to_workspace(&mut rt, true);
    let voice = key(&rt, Pane::CHANNEL, VOICE);
    rt.state.toggle_clip(Pane::CHANNEL, &voice);
    // Before any frame takes core's answer.
    rt.state.press_bar_clip();
    assert_eq!((bar(&rt), cancels(&rt, &voice)), (None, 1));
}

/// As the bar's own press: its handler redraws.
fn go_to_message(rt: &mut Runtime<State>) {
    rt.state.go_to_clip_message();
    redrawn(rt);
}

#[test]
fn go_to_message_brings_each_kind_back() {
    // A channel message, from the other workspace; a thread's root, played in the thread.
    for (pane, file) in [(Pane::CHANNEL, VOICE), (Pane::THREAD, VIDEO)] {
        let (mut rt, players) = tall();
        if pane == Pane::THREAD {
            open_thread(&mut rt);
        }
        play_in(&mut rt, pane, file);
        to_workspace(&mut rt, true);
        assert!(bar(&rt).is_some(), "{file}");
        go_to_message(&mut rt);
        wait(&mut rt, &format!("the message {file}"), |s| {
            s.clip_bar().is_none()
        });
        assert!(!player(&players, 0).borrow().dropped, "{file}");
    }

    let (mut rt, players) = tall();
    open_thread(&mut rt);
    play_in(&mut rt, Pane::THREAD, REPLY);
    let other = other_channel(&rt);
    to_channel(&mut rt, &other);
    go_to_message(&mut rt);
    wait(&mut rt, "the reply", |s| s.clip_bar().is_none());
    assert!(rt.state.view_state().thread.is_some());
    plays_on(&players, "reply");
}

#[test]
fn quitting_stops_an_away_clip() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    let other = other_channel(&rt);
    to_channel(&mut rt, &other);
    rt.update(ui::on_quit);
    assert_stopped(&rt, &players, &video);
}

/// A clip of a listed thread plays in its card, and goes on in the bar when the view is left.
#[test]
fn a_cards_clip_plays_and_goes_on_in_the_bar() {
    let (mut rt, players) = rig();
    rt.set_viewport((1200.0, 4000.0), 1.0);
    let button = format!("card-clip-big-{VIDEO}");
    // A new reply puts the video's thread on the demo's list.
    open_thread(&mut rt);
    rt.click("thread-composer-input");
    support::type_text(&mut rt, "seen");
    support::press(&mut rt, rune::Key::Enter, rune::Mods::NONE);
    wait(&mut rt, "the reply", |s| {
        let t = s.view_state().thread.as_ref();
        t.is_some_and(|t| t.rows.len() == 3)
    });
    rt.click("top-threads");
    wait(&mut rt, "the card", |s| {
        let view = s.view_state().view.as_ref();
        view.and_then(|d| d.threads()).is_some()
    });
    redrawn(&mut rt);
    rt.click(&button);
    wait(&mut rt, "a player", |_| !players.borrow().is_empty());
    redrawn(&mut rt);
    assert_eq!(bar(&rt), None, "in sight");
    rt.click("rail-tile-Files");
    wait(&mut rt, "files", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.threads().is_none())
    });
    redrawn(&mut rt);
    assert!(bar(&rt).is_some());
    plays_on(&players, "leaving the Threads view");
}
