//! A change made here against reads Slack answered before it took the change, and against
//! refusals and events meanwhile: mutes, levels, keywords, schedule, sort and the pause.
//! Section writes have theirs in `section_writes/queue.rs`, joins and leaves in
//! `realtime/left.rs`.

use crate::notify_support::*;
use serde_json::{Map, Value, json};
use slack_api::{DndInfo, Event};
use slack_core::*;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn mute(channel: &str, muted: bool) -> Command {
    Command::SetMuted {
        channel: channel.into(),
        muted,
    }
}

fn level(channel: &str, level: Level) -> Command {
    Command::SetChannelLevel {
        channel: channel.into(),
        level,
    }
}

fn keywords(text: &str) -> Command {
    Command::SetKeywords { text: text.into() }
}

fn nights() -> DndSchedule {
    DndSchedule {
        enabled: true,
        start: (21, 0),
        ..Default::default()
    }
}

fn muted(r: &Run, channel: &str) -> bool {
    let v = r.core.view();
    let mut rows = v.sections.iter().flat_map(|s| &s.rows);
    rows.any(|r| r.id == channel && r.muted)
}

fn global(r: &Run) -> Level {
    r.core.view().notify_pane.global
}

fn paused(r: &Run) -> bool {
    r.core.view().dnd_badge
}

fn boots(s: &Shared) -> usize {
    s.boots.load(SeqCst)
}

fn asked_prefs(s: &Shared) -> usize {
    s.prefs_calls.lock().unwrap().len()
}

fn hold_writes(r: &Run, on: bool) {
    r.s.hold.store(on, SeqCst);
}

/// Slack answers the oldest write it holds.
async fn answer_write(r: &Run) {
    r.s.release.notify_one();
    r.settle().await;
}

/// Whether `pred` comes true.
async fn comes(r: &Run, pred: impl Fn(&Run) -> bool) -> bool {
    let wait = async {
        while !pred(r) {
            r.n.notified().await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), wait)
        .await
        .is_ok()
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Read {
    Boot,
    Prefs,
}

/// When a read that Slack answers without the change starts and ends.
#[derive(Debug, Clone, Copy, PartialEq)]
enum When {
    /// Asked for before the change, applied after Slack took it.
    BeforeTheChange,
    /// Asked for while the change is on its way, applied after Slack took it.
    DuringTheWrite,
    /// Asked for and applied while the change is on its way.
    WithinTheWrite,
}

/// Runs `cmd` against such a read; what went wrong, if anything. `channels` and `more` are the
/// prefs before the change. The read also carries a mute of C2 made on another client, which
/// must be taken: seeing it says the read was applied. No later read hides a mistake: the one
/// after the write fails.
async fn crossed(
    (cmd, shown): (Command, fn(&Run) -> bool),
    (channels, more): (Value, &[(&str, Value)]),
    read: Read,
    when: When,
) -> Option<String> {
    let old = |c2: bool| {
        let mut channels = channels.clone();
        if c2 {
            channels["C2"]["muted"] = true.into();
        }
        let mut all = prefs(&[all(json!({ "channels": channels }))]);
        all.extend(prefs(more));
        all
    };
    let s = Shared::default();
    *s.boot.lock().unwrap() = old(false);
    let r = start(s).await;
    assert!(!shown(&r), "{cmd:?} changes something");
    let ask = async || {
        *r.s.boot.lock().unwrap() = old(true);
        *r.s.prefs.lock().unwrap() = (read == Read::Prefs).then(|| old(true));
        r.s.hold_boot.store(true, SeqCst);
        r.s.hold_prefs.store(true, SeqCst);
        let before = (boots(&r.s), asked_prefs(&r.s));
        r.send(Command::Refresh);
        r.when(|s| boots(s) > before.0 && asked_prefs(s) > before.1)
            .await;
        *r.s.prefs.lock().unwrap() = None;
        r.s.hold_prefs.store(false, SeqCst);
    };
    // The other read stays unanswered.
    let answer = || match read {
        Read::Boot => r.s.release_boot.notify_waiters(),
        Read::Prefs => r.s.release_prefs.notify_waiters(),
    };
    if when == When::BeforeTheChange {
        ask().await;
    }
    hold_writes(&r, true);
    r.send(cmd.clone());
    r.when(|s| !s.writes().is_empty()).await;
    if when != When::BeforeTheChange {
        ask().await;
    }
    let mut wrong = Vec::new();
    if when == When::WithinTheWrite {
        answer();
        if !comes(&r, |r| muted(r, "C2")).await {
            wrong.push("the read was dropped");
        }
        if !shown(&r) {
            wrong.push("undone while on its way");
        }
    }
    hold_writes(&r, false);
    answer_write(&r).await;
    if when != When::WithinTheWrite {
        answer();
        if !comes(&r, |r| muted(r, "C2")).await {
            wrong.push("the read was dropped");
        }
    }
    r.settle().await;
    if !shown(&r) {
        wrong.push("undone");
    }
    (!wrong.is_empty()).then(|| format!("{read:?} {when:?}: {}", wrong.join(", ")))
}

async fn all_crossed(
    change: (Command, fn(&Run) -> bool),
    before: (Value, &[(&str, Value)]),
    reads: &[Read],
) {
    let mut wrong = Vec::new();
    for read in reads {
        for when in [
            When::BeforeTheChange,
            When::DuringTheWrite,
            When::WithinTheWrite,
        ] {
            wrong.extend(crossed(change.clone(), before.clone(), *read, when).await);
        }
    }
    assert!(wrong.is_empty(), "{:?}: {wrong:#?}", change.0);
}

const BOTH: [Read; 2] = [Read::Boot, Read::Prefs];

#[tokio::test(start_paused = true)]
async fn an_older_read_keeps_a_mute() {
    let change: (_, fn(&Run) -> bool) = (mute("C1", true), |r| muted(r, "C1"));
    all_crossed(change, (json!({}), &[]), &BOTH).await;
}

/// Also of a channel only the legacy list has.
#[tokio::test(start_paused = true)]
async fn an_older_read_keeps_an_unmute() {
    let change: (_, fn(&Run) -> bool) = (mute("C1", false), |r| !muted(r, "C1"));
    let channels = json!({ "C1": { "muted": true } });
    all_crossed(change.clone(), (channels, &[]), &BOTH).await;
    let legacy = [("muted_channels", json!("C1"))];
    all_crossed(change, (json!({}), &legacy), &BOTH).await;
}

#[tokio::test(start_paused = true)]
async fn an_older_read_keeps_a_channel_level() {
    let shown: fn(&Run) -> bool = |r| r.core.bell("C1").unwrap().level == Level::Everything;
    let change = (level("C1", Level::Everything), shown);
    all_crossed(change, (json!({}), &[]), &BOTH).await;
}

#[tokio::test(start_paused = true)]
async fn an_older_read_keeps_a_temporary_mute() {
    let shown: fn(&Run) -> bool = |r| {
        let bell = r.core.bell("C1").unwrap();
        bell.temp_muted_until_label.is_some()
    };
    let cmd = Command::TempMute {
        channel: "C1".into(),
        mute: TempMuteFor::OneHour,
    };
    all_crossed((cmd, shown), (json!({}), &[]), &BOTH).await;
}

#[tokio::test(start_paused = true)]
async fn an_older_read_keeps_the_global_level() {
    let shown: fn(&Run) -> bool = |r| global(r) == Level::Everything;
    let change = (Command::SetGlobalLevel(Level::Everything), shown);
    all_crossed(change, (json!({}), &[]), &BOTH).await;
}

#[tokio::test(start_paused = true)]
async fn an_older_read_keeps_the_keywords() {
    let shown: fn(&Run) -> bool = |r| r.core.view().notify_pane.keywords_text == "ship it";
    let old = [("highlight_words", json!("release"))];
    all_crossed((keywords("ship it"), shown), (json!({}), &old), &BOTH).await;
}

#[tokio::test(start_paused = true)]
async fn an_older_read_keeps_mute_sounds() {
    let shown: fn(&Run) -> bool = |r| r.core.view().notify_pane.mute_sounds;
    let old = [("mute_sounds", json!(false))];
    let change = (Command::SetMuteSounds(true), shown);
    all_crossed(change, (json!({}), &old), &BOTH).await;
}

#[tokio::test(start_paused = true)]
async fn an_older_read_keeps_the_schedule() {
    let shown: fn(&Run) -> bool = |r| r.core.view().notify_pane.schedule == nights();
    let old = DndSchedule::default().to_prefs();
    let old: Vec<_> = old.iter().map(|(n, v)| (n.as_str(), v.clone())).collect();
    let change = (Command::SetSchedule(nights()), shown);
    all_crossed(change, (json!({}), &old), &BOTH).await;
}

/// Only boot carries it.
#[tokio::test(start_paused = true)]
async fn an_older_read_keeps_the_sort() {
    let shown: fn(&Run) -> bool = |r| r.core.view().sort == Sort::Recent;
    let old = [("channel_sort", json!("default"))];
    let change = (Command::SetSort(Sort::Recent), shown);
    all_crossed(change, (json!({}), &old), &[Read::Boot]).await;
}

fn snoozed(hours: i64) -> DndInfo {
    DndInfo {
        snooze_enabled: hours > 0,
        snooze_end: (hours > 0).then(|| now() + hours * 3600),
        ..Default::default()
    }
}

fn pause(hours: i64) -> Command {
    Command::Snooze {
        pause: PauseFor::At(now() + hours * 3600),
    }
}

/// `dnd.info`, asked for by a reconnect, and `dnd_updated` do not undo a pause or a resume.
#[tokio::test(start_paused = true)]
async fn an_older_dnd_info_or_event_keeps_the_pause_and_the_resume() {
    let mut wrong = Vec::new();
    for (cmd, on) in [(pause(4), true), (Command::EndSnooze, false)] {
        for when in [
            When::BeforeTheChange,
            When::DuringTheWrite,
            When::WithinTheWrite,
        ] {
            let s = Shared::default();
            *s.dnd.lock().unwrap() = Some(snoozed(i64::from(!on)));
            let r = start(s).await;
            r.until(|v| v.dnd_badge != on).await;
            let ask = async || {
                r.s.hold_dnd.store(true, SeqCst);
                let before = r.s.dnd_calls.load(SeqCst);
                r.reconnect();
                r.when(|s| s.dnd_calls.load(SeqCst) > before).await;
                r.s.hold_dnd.store(false, SeqCst);
            };
            if when == When::BeforeTheChange {
                ask().await;
            }
            hold_writes(&r, true);
            r.send(cmd.clone());
            r.when(|s| !s.writes().is_empty()).await;
            if when != When::BeforeTheChange {
                ask().await;
            }
            if when == When::WithinTheWrite {
                r.s.release_dnd.notify_waiters();
                r.settle().await;
                if paused(&r) != on {
                    wrong.push(format!("{cmd:?} {when:?}: undone while on its way"));
                }
                // Another client's earlier change, heard late.
                r.event(Event::DndUpdated(snoozed(i64::from(!on))));
                r.settle().await;
                if paused(&r) != on {
                    wrong.push(format!("{cmd:?}: undone by an event"));
                }
            }
            hold_writes(&r, false);
            answer_write(&r).await;
            r.s.release_dnd.notify_waiters();
            r.settle().await;
            if paused(&r) != on {
                wrong.push(format!("{cmd:?} {when:?}: undone"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Two quick changes of one thing: (first, second, the first's write, whether the second shows,
/// whether what Slack had shows).
type Twice = (
    Command,
    Command,
    &'static str,
    fn(&Run) -> bool,
    fn(&Run) -> bool,
);

fn twice() -> Vec<Twice> {
    vec![
        (
            Command::SetGlobalLevel(Level::Everything),
            Command::SetGlobalLevel(Level::Nothing),
            "notify global_desktop global everything",
            |r| global(r) == Level::Nothing,
            |r| global(r) == Level::Mentions,
        ),
        (
            keywords("one"),
            keywords("two"),
            "notify global_keywords global one",
            |r| r.core.view().notify_pane.keywords_text == "two",
            |r| r.core.view().notify_pane.keywords_text.is_empty(),
        ),
        (
            Command::SetSort(Sort::Recent),
            Command::SetSort(Sort::Alphabetical),
            "pref channel_sort recent",
            |r| r.core.view().sort == Sort::Alphabetical,
            |r| r.core.view().sort == Sort::Alphabetical,
        ),
        (
            mute("C1", true),
            mute("C1", false),
            "notify muted C1 true",
            |r| !muted(r, "C1"),
            |r| !muted(r, "C1"),
        ),
        (
            pause(2),
            Command::EndSnooze,
            "snooze 120",
            |r| !paused(r),
            |r| !paused(r),
        ),
        (
            Command::SetSchedule(nights()),
            Command::SetSchedule(DndSchedule {
                end: (6, 0),
                ..nights()
            }),
            "prefs ",
            |r| r.core.view().notify_pane.schedule.end == (6, 0),
            |r| !r.core.view().notify_pane.schedule.enabled,
        ),
    ]
}

/// The second is sent once the first is answered, and a refusal of the first leaves it.
#[tokio::test(start_paused = true)]
async fn a_refused_first_write_leaves_the_second() {
    let mut wrong = Vec::new();
    for (first, second, call, shown, _) in twice() {
        let r = start(Shared::default()).await;
        hold_writes(&r, true);
        *r.s.refuse.lock().unwrap() = Some(call);
        r.send(first);
        r.send(second.clone());
        r.when(|s| !s.writes().is_empty()).await;
        r.settle().await;
        if r.s.writes().len() != 1 {
            wrong.push(format!("{second:?}: sent before the first was answered"));
        }
        answer_write(&r).await;
        *r.s.refuse.lock().unwrap() = None;
        if !shown(&r) {
            wrong.push(format!("{second:?}: undone by the refusal"));
        }
        hold_writes(&r, false);
        answer_write(&r).await;
        if r.s.writes().len() != 2 || !shown(&r) {
            wrong.push(format!("{second:?}: {:?}", r.s.writes()));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Neither value was ever Slack's.
#[tokio::test(start_paused = true)]
async fn two_refused_writes_go_back_to_what_slack_has() {
    let mut wrong = Vec::new();
    for (first, second, _, _, before) in twice() {
        let r = start(Shared::default()).await;
        hold_writes(&r, true);
        *r.s.write_error.lock().unwrap() = Some("internal_error");
        r.send(first);
        r.send(second.clone());
        for _ in 0..2 {
            answer_write(&r).await;
        }
        if !before(&r) {
            wrong.push(format!("{second:?}"));
        }
    }
    // The second alone would show it: a pause moved.
    let r = start(Shared::default()).await;
    hold_writes(&r, true);
    *r.s.write_error.lock().unwrap() = Some("internal_error");
    r.send(pause(2));
    r.send(pause(4));
    for _ in 0..2 {
        answer_write(&r).await;
    }
    if paused(&r) {
        wrong.push("a pause moved".into());
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn text(v: Value) -> Value {
    all(v).1
}

/// The event's value waits behind the change on its way and shows when that is refused.
#[tokio::test(start_paused = true)]
async fn a_refusal_shows_what_an_event_said_meanwhile() {
    let r = start(Shared::default()).await;
    hold_writes(&r, true);
    *r.s.write_error.lock().unwrap() = Some("internal_error");
    r.send(Command::SetGlobalLevel(Level::Everything));
    r.until(|v| v.notify_pane.global == Level::Everything).await;
    r.pref(
        "all_notifications_prefs",
        text(json!({
            "global": { "global_desktop": "nothing" },
            "channels": { "C2": { "muted": true } },
        })),
    );
    assert!(comes(&r, |r| muted(r, "C2")).await, "the rest is taken");
    assert_eq!(global(&r), Level::Everything, "still on its way");
    answer_write(&r).await;
    assert_eq!(global(&r), Level::Nothing);
}

/// A change made on another client after ours is taken, and an older boot undoes neither it nor
/// what it leaves of ours.
#[tokio::test(start_paused = true)]
async fn a_later_change_elsewhere_is_taken() {
    let r = start(Shared::default()).await;
    r.s.hold_boot.store(true, SeqCst);
    let before = boots(&r.s);
    r.send(Command::Refresh);
    r.when(|s| boots(s) > before).await;
    r.send(Command::SetGlobalLevel(Level::Everything));
    r.send(mute("C1", true));
    r.send(Command::SetSort(Sort::Recent));
    r.send(Command::SetSchedule(nights()));
    r.when(|s| s.writes().len() == 4).await;
    r.settle().await;
    r.pref(
        "all_notifications_prefs",
        text(json!({ "global": { "global_desktop": "nothing" } })),
    );
    r.pref("channel_sort", json!("default"));
    r.pref("dnd_end_hour", json!("6:00"));
    let taken = |r: &Run| {
        let v = r.core.view();
        let schedule = DndSchedule {
            end: (6, 0),
            ..nights()
        };
        v.notify_pane.global == Level::Nothing
            && !muted(r, "C1")
            && v.sort == Sort::Alphabetical
            && v.notify_pane.schedule == schedule
    };
    assert!(comes(&r, taken).await);
    r.s.release_boot.notify_waiters();
    r.settle().await;
    assert!(taken(&r), "after the boot");
}

/// The prefs read asked for last wins, whichever is answered last.
#[tokio::test(start_paused = true)]
async fn an_older_prefs_read_does_not_undo_a_newer_one() {
    let r = start(Shared::default()).await;
    let answer = |level: &str| -> Option<Map<String, Value>> {
        let global = json!({ "global": { "global_desktop": level } });
        Some(prefs(&[all(global)]))
    };
    *r.s.prefs.lock().unwrap() = answer("mentions_dms");
    r.s.hold_prefs.store(true, SeqCst);
    let before = asked_prefs(&r.s);
    r.send(Command::Refresh);
    r.when(|s| asked_prefs(s) > before).await;
    r.s.hold_prefs.store(false, SeqCst);
    *r.s.prefs.lock().unwrap() = answer("nothing");
    // The read after a write.
    r.send(Command::SetMuteSounds(true));
    assert!(comes(&r, |r| global(r) == Level::Nothing).await);
    r.s.release_prefs.notify_waiters();
    r.settle().await;
    assert_eq!(global(&r), Level::Nothing);
}

/// The legacy list is written whole: the last write leaves out both.
#[tokio::test(start_paused = true)]
async fn two_quick_unmutes_leave_the_legacy_list_without_both() {
    let r = start(Shared::with_boot(&[("muted_channels", json!("C1,C2,G1"))])).await;
    hold_writes(&r, true);
    r.send(mute("C1", false));
    r.send(mute("C2", false));
    for _ in 0..4 {
        answer_write(&r).await;
    }
    let lists: Vec<_> = r.s.writes().into_iter().skip(1).step_by(2).collect();
    assert_eq!(
        lists,
        ["pref muted_channels C2,G1", "pref muted_channels G1"]
    );
    assert!(!muted(&r, "C1") && !muted(&r, "C2") && muted(&r, "G1"));
}
