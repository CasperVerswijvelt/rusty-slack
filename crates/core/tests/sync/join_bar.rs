//! The join bar: a channel you are looking at without being in it, and joining it from there.

use crate::sync_support::*;
use slack_core::*;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use tokio::sync::Semaphore;

const TS: &str = "1700000000.000100";

/// `C9`, `#elsewhere`, outside the sidebar, with one message; `edit` changes what Slack says.
fn elsewhere(edit: impl FnOnce(&mut slack_api::ConversationInfo)) -> Fake {
    let mut f = fake(AuthResult::Ok);
    let mut info = slack_api::ConversationInfo {
        id: "C9".into(),
        name: "elsewhere".into(),
        ..blank_info()
    };
    edit(&mut info);
    f.infos.insert("C9".into(), info);
    f.full.insert("C9".into(), vec![api_msg(TS, "U1", "far")]);
    f
}

fn visit(f: Fake) -> (Core, Receiver<()>) {
    let (core, rx) = ready(f);
    core.send(Command::OpenLinked {
        channel: "C9".into(),
        ts: None,
        thread_ts: None,
    });
    wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C9") && !v.messages.is_empty()
    });
    settle_quiet(&core, &rx);
    (core, rx)
}

fn join(core: &Core) {
    core.send(Command::JoinShown {
        channel: "C9".into(),
    });
}

fn bar(v: &ViewState) -> Option<&JoinBar> {
    v.composer_bar.as_ref()?.join()
}

fn listed(v: &ViewState) -> bool {
    v.sections
        .iter()
        .flat_map(|s| &s.rows)
        .any(|r| r.id == "C9")
}

#[test]
fn a_visited_channel_you_are_not_in_offers_to_join() {
    let (core, rx) = visit(elsewhere(|_| {}));
    let bar = bar(&core.view()).cloned().expect("a join bar");
    assert_eq!(
        (
            bar.channel.as_str(),
            bar.name.as_str(),
            bar.private,
            bar.joining
        ),
        ("C9", "elsewhere", false, false)
    );
    assert_eq!(bar.button_label, "Join #elsewhere");
    // A thread of it has the same bar.
    core.send(Command::OpenThread {
        channel: "C9".into(),
        ts: TS.into(),
    });
    let v = wait_for(&core, &rx, |v| v.thread.is_some());
    assert_eq!(
        v.thread.as_ref().unwrap().composer_bar,
        Some(ComposerBar::Join(bar))
    );
}

/// The phase a snippet sent to the visited `C9` ends in.
fn send_snippet(core: &Core, rx: &Receiver<()>) -> SnippetPhase {
    core.send(Command::Snippet(SnippetCommand::Send {
        key: "C9".into(),
        draft: SnippetDraft {
            title: String::new(),
            kind: &SNIPPET_TYPES[0],
            text: "x".into(),
        },
        from: 1,
    }));
    let ended = |v: &ViewState| {
        v.snippets
            .get("C9")
            .is_some_and(|s| matches!(s.phase, SnippetPhase::Failed(_)))
    };
    wait_for(core, rx, ended).snippets["C9"].phase.clone()
}

fn unavailable() -> SnippetPhase {
    SnippetPhase::Failed("This conversation is not available.".into())
}

/// No message box, no snippet.
#[test]
fn no_snippet_goes_to_a_channel_you_are_not_in() {
    let f = elsewhere(|_| {});
    let asked = f.snippet_asked.clone();
    let (core, rx) = visit(f);
    assert_eq!(send_snippet(&core, &rx), unavailable());
    assert!(asked.lock().unwrap().is_empty());
}

/// The dialog can be open while the channel gets archived.
#[test]
fn no_snippet_goes_to_an_archived_channel() {
    let f = elsewhere(|i| {
        i.is_member = Some(true);
        i.is_archived = true;
    });
    let asked = f.snippet_asked.clone();
    let (core, rx) = visit(f);
    assert!(core.view().is_archived("C9"));
    assert_eq!(send_snippet(&core, &rx), unavailable());
    assert!(asked.lock().unwrap().is_empty());
}

/// A preview is a read: nothing anybody else sees, no sidebar row, and the bar from the first
/// view that shows the channel.
#[test]
fn opening_a_preview_joins_and_marks_nothing() {
    let f = elsewhere(|_| {});
    let joins = f.join_calls.clone();
    let writes = f.writes.clone();
    let (core, rx) = ready(f);
    core.send(Command::OpenLinked {
        channel: "C9".into(),
        ts: None,
        thread_ts: None,
    });
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C9"));
    assert!(bar(&v).is_some(), "no message box first");
    wait_for(&core, &rx, |v| !v.messages.is_empty());
    // Esc asks to mark it read.
    core.send(Command::MarkRead {
        channel: "C9".into(),
    });
    settle_quiet(&core, &rx);
    assert!(joins.lock().unwrap().is_empty());
    assert!(writes.lock().unwrap().is_empty());
    assert!(!listed(&core.view()));
}

#[test]
fn a_private_channel_says_so() {
    let (core, _rx) = visit(elsewhere(|i| i.is_private = true));
    assert!(bar(&core.view()).is_some_and(|b| b.private));
}

#[test]
fn no_bar_for_a_member_or_a_dm() {
    for edit in [
        (|i: &mut slack_api::ConversationInfo| i.is_member = Some(true)) as fn(&mut _),
        |i| i.is_im = true,
    ] {
        let (core, _rx) = visit(elsewhere(edit));
        assert_eq!(core.view().composer_bar, None);
    }
    // A channel of the sidebar, whatever its facts say.
    let (core, rx) = visit(elsewhere(|_| {}));
    core.send(Command::OpenChannel("C2".into()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    assert_eq!(v.composer_bar, None);
}

#[test]
fn membership_is_unknown_until_slack_answers() {
    let mut f = elsewhere(|_| {});
    f.infos.clear();
    let (core, rx) = ready(f);
    core.send(Command::JumpToMessage {
        channel: "C9".into(),
        ts: TS.into(),
        thread_ts: None,
    });
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C9"));
    settle_quiet(&core, &rx);
    assert_eq!(core.view().composer_bar, None);
}

#[test]
fn a_jump_into_a_channel_you_are_not_in_offers_to_join() {
    let (core, rx) = ready(elsewhere(|_| {}));
    core.send(Command::JumpToMessage {
        channel: "C9".into(),
        ts: TS.into(),
        thread_ts: None,
    });
    let v = wait_for(&core, &rx, |v| bar(v).is_some());
    // Named as Slack names it, not by its id.
    assert_eq!(bar(&v).unwrap().name, "elsewhere");
    assert!(v.channel_title.contains("elsewhere"), "{}", v.channel_title);
}

fn jump_far(core: &Core) {
    core.send(Command::JumpToMessage {
        channel: "C9".into(),
        ts: TS.into(),
        thread_ts: None,
    });
}

/// Until Slack names it there is neither a box nor a claim: then the box or the Join bar, and
/// the box too when Slack cannot say.
#[test]
fn a_jump_to_an_unnamed_channel_waits_for_slack() {
    for (member, known) in [(false, true), (true, true), (false, false)] {
        let mut f = elsewhere(|i| i.is_member = Some(member));
        if !known {
            f.infos.clear();
        }
        let gate = Arc::new(Semaphore::new(0));
        f.info_gate = Some(gate.clone());
        let (core, rx, views) = recorded(f);
        views.lock().unwrap().clear();
        jump_far(&core);
        wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C9"));
        assert_eq!(send_snippet(&core, &rx), unavailable());
        // No view before the answer offers a box or a bar.
        for v in views.lock().unwrap().iter() {
            if v.selected.as_deref() == Some("C9") {
                assert_eq!(v.composer_bar, Some(ComposerBar::Pending));
            }
        }
        gate.add_permits(10);
        let v = wait_for(&core, &rx, |v| v.composer_bar != Some(ComposerBar::Pending));
        assert_eq!(bar(&v).is_some(), !member && known);
        // A second try after a failure waits again.
        if !known {
            core.send(Command::OpenChannel("C2".into()));
            wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
            // A view can be read before it is recorded: idle, the first visit's are all in.
            settle_quiet(&core, &rx);
            let seen = views.lock().unwrap().len();
            jump_far(&core);
            settle_quiet(&core, &rx);
            let again = views.lock().unwrap()[seen..]
                .iter()
                .find(|v| v.selected.as_deref() == Some("C9"))
                .map(|v| v.composer_bar.clone());
            assert_eq!(again, Some(Some(ComposerBar::Pending)));
        }
    }
}

/// A jump to a conversation the sidebar lacks cannot know what it is until Slack says.
#[test]
fn a_jump_to_a_dm_or_group_dm_keeps_the_box() {
    for edit in [
        (|i: &mut slack_api::ConversationInfo| {
            i.is_im = true;
            i.user = Some("U1".into());
            i.name = String::new();
            i.is_member = None;
        }) as fn(&mut _),
        |i| {
            i.is_mpim = true;
            i.name = "mpdm-ann--bob-1".into();
        },
    ] {
        let (core, rx) = ready(elsewhere(edit));
        jump_far(&core);
        wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C9"));
        settle_quiet(&core, &rx);
        let v = core.view();
        assert_eq!(v.composer_bar, None);
        assert!(!v.channel_title.contains("C9"), "{}", v.channel_title);
    }
}

#[test]
fn a_second_jump_names_the_channel_again_and_so_does_a_failed_join() {
    let mut f = elsewhere(|_| {});
    f.join_fails = true;
    let (core, rx) = ready(f);
    jump_far(&core);
    wait_for(&core, &rx, |v| bar(v).is_some());
    core.send(Command::OpenChannel("C2".into()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    settle_quiet(&core, &rx);
    jump_far(&core);
    let named = |v: &ViewState| bar(v).is_some_and(|b| b.name == "elsewhere");
    wait_for(&core, &rx, named);
    join(&core);
    let v = wait_for(&core, &rx, |v| v.toast.is_some());
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't join #elsewhere. This channel is archived."
    );
}

#[test]
fn joining_keeps_the_messages_and_the_draft() {
    let mut f = elsewhere(|_| {});
    let gate = Arc::new(Semaphore::new(0));
    f.join_gate = Some(gate.clone());
    let calls = f.join_calls.clone();
    let history = f.history_asked.clone();
    let (core, rx) = visit(f);
    core.send(Command::SaveDraft {
        key: composer_key("C9", None),
        text: "half a thought".into(),
    });
    let before = core.view();
    let asked = history.lock().unwrap().len();
    join(&core);
    wait_for(&core, &rx, |v| bar(v).is_some_and(|b| b.joining));
    // A second click while the first runs asks nothing.
    join(&core);
    settle_quiet(&core, &rx);
    gate.add_permits(2);
    let v = wait_for(&core, &rx, |v| v.composer_bar.is_none() && listed(v));
    settle_quiet(&core, &rx);
    assert_eq!(*calls.lock().unwrap(), ["C9"]);
    assert_eq!(history.lock().unwrap().len(), asked, "no refetch");
    assert_eq!(v.selected.as_deref(), Some("C9"));
    assert_eq!(v.messages, before.messages);
    assert_eq!(
        v.drafts.get(&composer_key("C9", None)).map(String::as_str),
        Some("half a thought")
    );
}

#[test]
fn a_refused_join_says_so_and_keeps_the_bar() {
    let mut f = elsewhere(|_| {});
    f.join_fails = true;
    let calls = f.join_calls.clone();
    let (core, rx) = visit(f);
    join(&core);
    let v = wait_for(&core, &rx, |v| v.toast.is_some());
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't join #elsewhere. This channel is archived."
    );
    assert!(bar(&v).is_some_and(|b| !b.joining));
    assert!(!listed(&v));
    // It can be tried again.
    join(&core);
    wait_for(&core, &rx, |_| calls.lock().unwrap().len() == 2);
}

#[test]
fn a_second_jump_shows_no_bar_named_by_the_id() {
    let mut f = elsewhere(|_| {});
    let gate = Arc::new(Semaphore::new(1));
    f.info_gate = Some(gate.clone());
    let (core, rx) = ready(f);
    jump_far(&core);
    wait_for(&core, &rx, |v| bar(v).is_some());
    core.send(Command::OpenChannel("C2".into()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    jump_far(&core);
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C9"));
    assert_eq!(v.composer_bar, Some(ComposerBar::Pending));
    // One for #general's facts, queued first.
    gate.add_permits(2);
    let v = wait_for(&core, &rx, |v| bar(v).is_some());
    assert_eq!(bar(&v).unwrap().name, "elsewhere");
}

fn preview(core: &Core, channel: &str) {
    core.send(Command::OpenLinked {
        channel: channel.into(),
        ts: None,
        thread_ts: None,
    });
}

fn browse(core: &Core, rx: &Receiver<()>) {
    core.send(Command::BrowseChannels {
        query: String::new(),
    });
    wait_for(core, rx, |v| v.browser.is_some());
}

type Recorded = Arc<Mutex<Vec<Arc<ViewState>>>>;

/// Every view as it is published, so one that only shows for a moment is seen too.
fn recorded(f: Fake) -> (Arc<Core>, Receiver<()>, Recorded) {
    let (tx, rx) = channel();
    let views = Arc::new(Mutex::new(Vec::new()));
    let handle: Arc<OnceLock<Weak<Core>>> = Arc::default();
    let (seen, core, tx) = (views.clone(), handle.clone(), Mutex::new(tx));
    let changed = move || {
        if let Some(core) = core.get().and_then(Weak::upgrade) {
            seen.lock().unwrap().push(core.view());
        }
        let _ = tx.lock().unwrap().send(());
    };
    let core = Arc::new(Core::start_with(
        cached_store(),
        f,
        chrono_tz::Europe::Brussels,
        MediaOptions::default(),
        changed,
    ));
    let _ = handle.set(Arc::downgrade(&core));
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    (core, rx, views)
}

/// The browser stays, and keeps the keys, until what it opens shows.
#[test]
fn the_browser_closes_with_the_preview_and_no_sooner() {
    let (core, rx, views) = recorded(elsewhere(|_| {}));
    browse(&core, &rx);
    views.lock().unwrap().clear();
    preview(&core, "C9");
    wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C9") && v.browser.is_none()
    });
    for v in views.lock().unwrap().iter() {
        assert_eq!(v.browser.is_none(), v.selected.as_deref() == Some("C9"));
    }
}

#[test]
fn closing_the_browser_drops_the_lookup() {
    let mut f = elsewhere(|_| {});
    let gate = Arc::new(Semaphore::new(0));
    f.info_gate = Some(gate.clone());
    let (core, rx) = ready(f);
    browse(&core, &rx);
    preview(&core, "C9");
    core.send(Command::CloseBrowser);
    wait_for(&core, &rx, |v| v.browser.is_none());
    gate.add_permits(10);
    settle_quiet(&core, &rx);
    assert_ne!(core.view().selected.as_deref(), Some("C9"));
}

#[test]
fn asking_twice_looks_up_once() {
    let mut f = elsewhere(|_| {});
    let gate = Arc::new(Semaphore::new(0));
    f.info_gate = Some(gate.clone());
    let (core, rx) = ready(f);
    preview(&core, "C9");
    preview(&core, "C9");
    settle_quiet(&core, &rx);
    // One answer: a second lookup would leave the first one dropped and this one waiting.
    gate.add_permits(1);
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C9"));
}

/// The search closes as the second preview opens: no view in between shows a message box for
/// the first one.
#[test]
fn a_second_preview_after_a_search_never_shows_a_box() {
    let mut f = elsewhere(|_| {});
    let mut other = blank_info();
    (other.id, other.name) = ("C8".into(), "nearby".into());
    f.infos.insert("C8".into(), other);
    let (core, rx, views) = recorded(f);
    preview(&core, "C9");
    wait_for(&core, &rx, |v| v.composer_bar.is_some());
    core.send(Command::Search {
        query: "far".into(),
        tab: SearchTab::Messages,
        page: 1,
    });
    wait_for(&core, &rx, |v| v.search.is_some());
    views.lock().unwrap().clear();
    preview(&core, "C8");
    wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C8") && v.search.is_none()
    });
    for v in views.lock().unwrap().iter() {
        assert!(bar(v).is_some(), "a box in {:?}", v.selected);
    }
}

/// Back and Forward reach a preview again, though you left it.
#[test]
fn back_and_forward_reopen_a_preview() {
    let (core, rx) = visit(elsewhere(|_| {}));
    core.send(Command::OpenChannel("C2".into()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    core.send(Command::Back);
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C9"));
    assert!(bar(&v).is_some());
    core.send(Command::Forward);
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
}

/// Back to a preview that cannot be had leaves you where you are, in the history too.
#[test]
fn a_failed_back_to_a_preview_keeps_the_place_shown() {
    let f = elsewhere(|_| {});
    let down = f.info_down.clone();
    let (core, rx) = visit(f);
    open_and_wait(&core, &rx, "C2");
    down.store(true, std::sync::atomic::Ordering::SeqCst);
    core.send(Command::Back);
    wait_for(&core, &rx, |v| v.toast.is_some());
    open_and_wait(&core, &rx, "C1");
    core.send(Command::Back);
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
}

#[test]
fn a_dropped_back_to_a_preview_keeps_the_place_shown() {
    let mut f = elsewhere(|_| {});
    let gate = Arc::new(Semaphore::new(1));
    f.info_gate = Some(gate.clone());
    let (core, rx) = visit(f);
    open_and_wait(&core, &rx, "C2");
    core.send(Command::Back);
    open_and_wait(&core, &rx, "C1");
    gate.add_permits(1);
    settle_quiet(&core, &rx);
    core.send(Command::Back);
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
}

fn open_and_wait(core: &Core, rx: &Receiver<()>, channel: &str) {
    core.send(Command::OpenChannel(channel.into()));
    wait_for(core, rx, |v| v.selected.as_deref() == Some(channel));
}

/// A search hit knows the channel's name: the bar is there before Slack says whether you are in
/// it, so no view offers a message box. A channel of yours never offers the bar.
#[test]
fn a_search_hit_shows_the_bar_from_the_first_view() {
    let mut f = elsewhere(|_| {});
    let gate = Arc::new(Semaphore::new(0));
    f.info_gate = Some(gate.clone());
    let mut hit = search_match("C9", TS, "U1", "far");
    hit.channel_name = Some("elsewhere".into());
    let mine = search_match("C2", TS, "U1", "far");
    f.search_pages
        .insert(("far".into(), 1), search_page(vec![hit, mine], 2, 1));
    let (core, rx, views) = recorded(f);
    search(&core, "far", 1);
    wait_for(&core, &rx, |v| {
        v.search
            .as_ref()
            .is_some_and(|s| !s.tabs.messages.rows.is_empty())
    });
    views.lock().unwrap().clear();
    jump_far(&core);
    wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C9") && !v.messages.is_empty()
    });
    settle_quiet(&core, &rx);
    gate.add_permits(10);
    wait_for(&core, &rx, |v| v.channel_title.contains("elsewhere"));
    settle_quiet(&core, &rx);
    core.send(Command::JumpToMessage {
        channel: "C2".into(),
        ts: TS.into(),
        thread_ts: None,
    });
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    for v in views.lock().unwrap().iter() {
        match v.selected.as_deref() {
            Some("C9") => assert!(bar(v).is_some(), "a box for C9"),
            _ => assert_eq!(v.composer_bar, None),
        }
    }
}
