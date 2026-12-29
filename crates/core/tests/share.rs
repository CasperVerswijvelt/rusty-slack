//! Forward, copy link and quick reactions (phase 7, T11). A fake source, paused tokio time,
//! no network.

mod pins_support;

use pins_support::*;
use serde_json::{Map, Value, json};
use slack_api::Event;
use slack_core::*;
use std::sync::Arc;
use std::sync::atomic::Ordering;

fn prefs(pairs: &[(&str, Value)]) -> Option<Map<String, Value>> {
    Some(
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect(),
    )
}

fn names(v: &ViewState) -> Vec<&str> {
    v.quick_reactions.iter().map(|e| e.name.as_str()).collect()
}

async fn forward(r: &Run, note: &str) {
    r.send(Command::Share(ShareCommand::Message {
        channel: "C1".into(),
        ts: T1.into(),
        to: "D1".into(),
        note: note.into(),
    }));
    r.until(|v| v.toast.is_some()).await;
}

#[test]
fn permalink_for_message_and_reply() {
    assert_eq!(
        permalink("https://acme.slack.com/", "C1", "1358546515.000008", None),
        "https://acme.slack.com/archives/C1/p1358546515000008"
    );
    assert_eq!(
        permalink(
            "https://acme.slack.com/",
            "C1",
            "1358546600.000009",
            Some("1358546515.000008")
        ),
        "https://acme.slack.com/archives/C1/p1358546600000009?thread_ts=1358546515.000008&cid=C1"
    );
    // A root is not a reply to itself.
    assert_eq!(
        permalink("https://a.slack.com", "C1", "1.000001", Some("1.000001")),
        "https://a.slack.com/archives/C1/p1000001"
    );
}

#[test]
fn permalink_handles_scheme_and_slash() {
    let want = "https://acme.slack.com/archives/C1/p1700000100000000";
    for url in [
        "https://acme.slack.com/",
        "https://acme.slack.com",
        "acme.slack.com",
        "acme.slack.com/",
    ] {
        assert_eq!(permalink(url, "C1", T1, None), want, "{url}");
    }
}

#[tokio::test(start_paused = true)]
async fn forward_sends_share_message() {
    let s = Shared::plain();
    let r = start(s).await;
    r.open("C1").await;
    forward(&r, "fyi").await;
    assert_eq!(
        *r.s.shares.lock().unwrap(),
        [("C1".into(), T1.into(), "D1".into(), "fyi".into())]
    );
    assert!(r.s.posts.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn forward_note_is_encoded() {
    for fallback in [false, true] {
        let s = Shared::plain();
        if fallback {
            *s.share_error.lock().unwrap() = Some("unknown_method");
            s.post_ok.store(true, Ordering::SeqCst);
        }
        let r = start(s).await;
        r.open("C1").await;
        forward(&r, "a <b> & c").await;
        let sent = if fallback {
            r.s.posts.lock().unwrap()[0].1.clone()
        } else {
            r.s.shares.lock().unwrap()[0].3.clone()
        };
        assert!(sent.starts_with("a &lt;b&gt; &amp; c"), "{sent}");
    }
}

#[tokio::test(start_paused = true)]
async fn forward_falls_back_to_permalink_post() {
    for code in ["unknown_method", "not_allowed_token_type"] {
        let s = Shared::plain();
        *s.share_error.lock().unwrap() = Some(code);
        s.post_ok.store(true, Ordering::SeqCst);
        let r = start(s).await;
        r.open("C1").await;
        forward(&r, "fyi").await;
        let link = "https://acme.slack.com/archives/C1/p1700000100000000";
        assert_eq!(
            *r.s.posts.lock().unwrap(),
            [("D1".to_string(), format!("fyi\n{link}"))],
            "{code}"
        );
        assert_eq!(
            r.core.view().toast.as_ref().unwrap().text,
            "Message forwarded"
        );
    }
    // No note: the link alone. Any other error is a failure, with no post.
    let s = Shared::plain();
    *s.share_error.lock().unwrap() = Some("unknown_method");
    s.post_ok.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    forward(&r, "").await;
    assert_eq!(
        r.s.posts.lock().unwrap()[0].1,
        "https://acme.slack.com/archives/C1/p1700000100000000"
    );
    let s = Shared::plain();
    *s.share_error.lock().unwrap() = Some("channel_not_found");
    let r = start(s).await;
    r.open("C1").await;
    forward(&r, "x").await;
    let t = r.core.view().toast.clone().unwrap();
    assert_eq!(
        t.text,
        "Couldn't forward the message. This conversation is no longer available. Your note is in Drafts."
    );
    assert_eq!(t.undo, None);
    assert!(r.s.posts.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn forward_toast_view_jumps_to_destination() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    forward(&r, "").await;
    let t = r.core.view().toast.clone().unwrap();
    assert_eq!(
        (t.text.as_str(), t.label.as_str()),
        ("Message forwarded", "View")
    );
    r.send(t.undo.expect("the View action"));
    r.until(|v| v.selected.as_deref() == Some("D1")).await;
}

#[tokio::test(start_paused = true)]
async fn forward_targets_match_switcher_order() {
    let r = start(Shared::plain()).await;
    assert!(r.core.view().forward_targets.is_empty());
    r.open("C1").await;
    r.open("D1").await;
    for q in ["", "g", "an", "zzz"] {
        r.send(Command::Share(ShareCommand::Query { text: q.into() }));
        r.settle().await;
        let v = r.core.view();
        let want: Vec<String> = jump_results(q, &v.jump_items(), &v.recents, JUMP_LIMIT)
            .into_iter()
            .map(|j| j.item.id)
            .collect();
        let got: Vec<String> = v.forward_targets.iter().map(|t| t.id.clone()).collect();
        assert_eq!(got, want, "query {q:?}");
    }
    r.send(Command::Share(ShareCommand::Query { text: "gen".into() }));
    let v = r.until(|v| v.forward_targets.len() == 1).await;
    assert_eq!(v.forward_targets[0].label, "general");
    assert_eq!(v.forward_targets[0].kind, JumpKind::Channel);
}

#[tokio::test(start_paused = true)]
async fn forward_query_resets_on_open() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.open("D1").await;
    r.send(Command::Share(ShareCommand::Query { text: "zzz".into() }));
    r.settle().await;
    assert!(r.core.view().forward_targets.is_empty());
    r.send(Command::Share(ShareCommand::Open));
    let v = r.until(|v| !v.forward_targets.is_empty()).await;
    let want: Vec<String> = jump_results("", &v.jump_items(), &v.recents, JUMP_LIMIT)
        .into_iter()
        .map(|j| j.item.id)
        .collect();
    let got: Vec<String> = v.forward_targets.iter().map(|t| t.id.clone()).collect();
    assert_eq!(got, want);
}

#[tokio::test(start_paused = true)]
async fn quick_reactions_from_frecency_top_three() {
    let s = Shared::plain();
    let frecency = json!([
        {"id": "Eeyes", "count": 4},
        {"id": "Ewhite_check_mark", "count": 9},
        {"id": "Ebug", "count": 1},
        {"id": "Efire", "count": 7},
    ])
    .to_string();
    *s.prefs.lock().unwrap() = prefs(&[
        ("frecency", Value::String(frecency)),
        ("emoji_use", Value::String(json!({"heart": 99}).to_string())),
    ]);
    let r = start(s).await;
    let v = r
        .until(|v| names(v) == ["white_check_mark", "fire", "eyes"])
        .await;
    assert_eq!(v.quick_reactions[0].unicode.as_deref(), Some("\u{2705}"));
    // Read once per sync, not per publish.
    assert_eq!(r.s.prefs_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn quick_reactions_from_emoji_use_when_no_frecency() {
    let s = Shared::plain();
    let use_ = json!({"tada": 2, "rocket": 30, "eyes": 5, "heart": 1}).to_string();
    *s.prefs.lock().unwrap() = prefs(&[("emoji_use", Value::String(use_))]);
    let r = start(s).await;
    r.until(|v| names(v) == ["rocket", "eyes", "tada"]).await;
    // A short list is padded with the defaults not in it.
    let s = Shared::plain();
    let use_ = json!({"heart": 3}).to_string();
    *s.prefs.lock().unwrap() = prefs(&[("emoji_use", Value::String(use_))]);
    let r = start(s).await;
    r.until(|v| names(v) == ["heart", "slightly_smiling_face", "+1"])
        .await;
}

/// Shares `url` with D1.
async fn share(r: &Run, url: &str, note: &str) {
    r.send(Command::Share(ShareCommand::Link {
        to: "D1".into(),
        url: url.into(),
        note: note.into(),
    }));
    r.until(|v| v.toast.is_some()).await;
}

#[tokio::test(start_paused = true)]
async fn a_shared_link_is_a_plain_post_with_the_note_first() {
    let url = "https://acme.slack.com/files/U1/F1?a=1&b=2";
    let link = "https://acme.slack.com/files/U1/F1?a=1&amp;b=2";
    for (note, sent) in [
        ("a <b>", format!("a &lt;b&gt;\n{link}")),
        (" ", link.to_string()),
    ] {
        let s = Shared::plain();
        s.post_ok.store(true, Ordering::SeqCst);
        let r = start(s).await;
        share(&r, url, note).await;
        assert_eq!(*r.s.posts.lock().unwrap(), [("D1".to_string(), sent)]);
        assert!(r.s.shares.lock().unwrap().is_empty());
        let v = r.core.view();
        let toast = v.toast.as_ref().unwrap();
        assert_eq!(toast.text, "Shared");
        assert_eq!(toast.undo, Some(Command::OpenChannel("D1".into())));
    }
}

#[tokio::test(start_paused = true)]
async fn a_link_that_could_not_be_shared_says_so() {
    let r = start(Shared::plain()).await;
    share(&r, "https://a.io", "").await;
    let v = r.core.view();
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't share it. Slack had a problem. Please try again."
    );
    assert!(r.s.shares.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn quick_reactions_default_without_pref() {
    let defaults = ["slightly_smiling_face", "heart", "+1"];
    // Unsupported (the fake's default), an empty answer and nonsense all give the defaults.
    for p in [
        None,
        prefs(&[]),
        prefs(&[("frecency", Value::String("not json".into()))]),
    ] {
        let s = Shared::plain();
        *s.prefs.lock().unwrap() = p;
        let r = start(s).await;
        r.settle().await;
        assert_eq!(names(&r.core.view()), defaults);
    }
}

#[tokio::test(start_paused = true)]
async fn undo_toasts_keep_undo_label() {
    let s = Shared::plain();
    s.unread.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.send(Command::MarkAllRead);
    let v: Arc<ViewState> = r.until(|v| v.toast.is_some()).await;
    let t = v.toast.as_ref().unwrap();
    assert_eq!(t.label, "Undo");
    assert_eq!(t.undo, Some(Command::UndoMarkAllRead));
}

#[tokio::test(start_paused = true)]
async fn show_toast_publishes_plain_toast() {
    let r = start(Shared::plain()).await;
    r.send(Command::ShowToast {
        text: "Link copied".into(),
    });
    let v: Arc<ViewState> = r.until(|v| v.toast.is_some()).await;
    let t = v.toast.as_ref().unwrap();
    assert_eq!((t.text.as_str(), t.undo.clone()), ("Link copied", None));
}

/// The note's way back into the boxes, as (composer, text).
fn kept(r: &Run) -> Vec<(String, String)> {
    let v = r.core.view();
    let restores = v.composer_restores.iter();
    restores.map(|c| (c.key.clone(), c.text.clone())).collect()
}

fn toast(r: &Run) -> String {
    r.core.view().toast.as_ref().unwrap().text.clone()
}

#[tokio::test(start_paused = true)]
async fn a_forward_to_an_archived_channel_keeps_the_note() {
    let r = start(Shared::plain()).await;
    r.open("D1").await;
    r.event(slack_api::Event::ChannelArchived {
        channel: "C1".into(),
        archived: true,
    });
    r.settle().await;
    for cmd in [
        Command::Share(ShareCommand::Message {
            channel: "D1".into(),
            ts: T1.into(),
            to: "C1".into(),
            note: "fyi".into(),
        }),
        Command::Share(ShareCommand::Link {
            to: "C1".into(),
            url: "https://a.io".into(),
            note: "look".into(),
        }),
    ] {
        r.send(cmd);
    }
    r.until(|v| v.composer_restores.len() == 2).await;
    assert_eq!(
        kept(&r),
        [("C1".into(), "fyi".into()), ("C1".into(), "look".into())]
    );
    r.settle().await;
    assert_eq!(
        toast(&r),
        "This conversation is not available. Your note is in Drafts."
    );
    assert!(r.s.shares.lock().unwrap().is_empty());
    assert!(r.s.posts.lock().unwrap().is_empty());
}

/// Also when the post of the link instead is refused, or the session never answers it. The
/// note is kept as typed, not as sent.
#[tokio::test(start_paused = true)]
async fn a_refused_forward_keeps_the_note_alone() {
    // Without forwarding the link is posted, and that fails on Slack's side.
    for (code, words) in [
        (
            "channel_not_found",
            "Couldn't forward the message. This conversation is no longer available.",
        ),
        (
            "unknown_method",
            "Couldn't forward the message. Slack had a problem. Please try again.",
        ),
    ] {
        let s = Shared::plain();
        *s.share_error.lock().unwrap() = Some(code);
        let r = start(s).await;
        r.open("C1").await;
        forward(&r, "a <b> & c").await;
        assert_eq!(kept(&r), [("D1".into(), "a <b> & c".into())], "{code}");
        assert_eq!(toast(&r), format!("{words} Your note is in Drafts."));
    }
}

#[tokio::test(start_paused = true)]
async fn a_refused_share_keeps_the_note() {
    let r = start(Shared::plain()).await;
    share(&r, "https://a.io", "look").await;
    assert_eq!(kept(&r), [("D1".into(), "look".into())]);
    assert_eq!(
        toast(&r),
        "Couldn't share it. Slack had a problem. Please try again. Your note is in Drafts."
    );
}

#[tokio::test(start_paused = true)]
async fn a_kept_note_leaves_the_draft_already_there() {
    let s = Shared::plain();
    *s.share_error.lock().unwrap() = Some("channel_not_found");
    let r = start(s).await;
    r.open("C1").await;
    r.send(Command::SaveDraft {
        key: "D1".into(),
        text: "already here".into(),
    });
    forward(&r, "fyi").await;
    let v = r.core.view();
    assert_eq!(v.drafts["D1"], "already here");
    // What the box then holds.
    assert_eq!(
        merge_restore(&v.drafts["D1"], &v.composer_restores[0].text),
        "already here\n\nfyi"
    );
}

#[tokio::test(start_paused = true)]
async fn an_empty_note_or_a_success_keeps_nothing() {
    let refused = Shared::plain();
    *refused.share_error.lock().unwrap() = Some("channel_not_found");
    for (s, note, words) in [
        (
            refused,
            "  ",
            "Couldn't forward the message. This conversation is no longer available.",
        ),
        (Shared::plain(), "fyi", "Message forwarded"),
    ] {
        let r = start(s).await;
        r.open("C1").await;
        forward(&r, note).await;
        assert_eq!(toast(&r), words);
        assert!(kept(&r).is_empty(), "{words}");
        assert!(r.core.view().drafts.is_empty(), "{words}");
    }
}

/// The names counted in the cache at `path`, with their counts.
fn counted(path: &std::path::Path) -> Vec<(String, u32)> {
    let used = slack_store::Store::open(path).unwrap().emoji_use();
    used.unwrap()
        .into_iter()
        .map(|u| (u.name, u.count))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn emoji_count_once_per_message_and_added_reaction_only() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let store = slack_store::Store::open(&path).unwrap();
    let r = start_with(Shared::plain(), store).await;
    r.open("C1").await;
    // A failed message counts at the press, its retry does not.
    r.s.post_ok.store(false, Ordering::SeqCst);
    r.send(Command::Send {
        channel: "C1".into(),
        thread_ts: None,
        text: ":dog: \u{1f436} :dog:".into(),
        broadcast: false,
    });
    let v = r.until(|v| !v.send_errors.is_empty()).await;
    let local_id = *v.send_errors.keys().next().unwrap();
    r.s.post_ok.store(true, Ordering::SeqCst);
    r.send(Command::RetrySend { local_id });
    r.until(|v| v.send_errors.is_empty()).await;
    assert_eq!(counted(&path), [("dog".to_string(), 1)]);
    let react = |name: &str| Command::ToggleReaction {
        channel: "C1".into(),
        ts: T1.into(),
        name: name.into(),
    };
    r.send(react("eyes"));
    r.until(|v| v.frequent_emoji.iter().take(2).any(|e| e.name == "eyes"))
        .await;
    // Taken back, and one Slack refuses: neither counts.
    r.send(react("eyes"));
    r.settle().await;
    *r.s.write_code.lock().unwrap() = Some("too_many_reactions");
    r.send(react("fire"));
    r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        counted(&path),
        [("dog".to_string(), 1), ("eyes".to_string(), 1)]
    );
}

#[tokio::test(start_paused = true)]
async fn only_your_own_new_message_is_heard() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    assert!(!r.core.take_went_out());
    let send = |thread_ts: Option<String>| Command::Send {
        channel: "C1".into(),
        thread_ts,
        text: "hi".into(),
        broadcast: false,
    };
    r.s.post_ok.store(false, Ordering::SeqCst);
    r.send(send(None));
    let v = r.until(|v| !v.send_errors.is_empty()).await;
    assert!(r.core.take_went_out(), "it left at the press");
    assert!(!r.core.take_went_out(), "once");
    r.s.post_ok.store(true, Ordering::SeqCst);
    let local_id = *v.send_errors.keys().next().unwrap();
    r.send(Command::RetrySend { local_id });
    r.until(|v| v.send_errors.is_empty()).await;
    assert!(!r.core.take_went_out(), "a retry");
    r.send(send(Some(T1.into())));
    r.settle().await;
    assert!(r.core.take_went_out(), "a thread reply");
    r.send(Command::Send {
        channel: "CGONE".into(),
        thread_ts: None,
        text: "hi".into(),
        broadcast: false,
    });
    r.until(|v| v.toast.is_some()).await;
    assert!(!r.core.take_went_out(), "refused before it left");
    r.event(Event::Message {
        channel: "C1".into(),
        message: msg("1800000000.000100", ME, &[]),
    });
    r.until(|v| v.messages.iter().any(|m| m.ts == "1800000000.000100"))
        .await;
    assert!(!r.core.take_went_out(), "sent elsewhere");
}

#[tokio::test(start_paused = true)]
async fn a_counted_reaction_keeps_the_buttons_in_place_until_a_resync() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.settle().await;
    let before = ["slightly_smiling_face", "heart", "+1"];
    assert_eq!(names(&r.core.view()), before);
    r.send(Command::ToggleReaction {
        channel: "C1".into(),
        ts: T1.into(),
        name: "eyes".into(),
    });
    // The picker takes the count at once.
    let v = r.until(|v| v.frequent_emoji[0].name == "eyes").await;
    assert_eq!(names(&v), before);
    r.send(Command::Refresh);
    r.until(|v| names(v) == ["eyes", "slightly_smiling_face", "heart"])
        .await;
}
