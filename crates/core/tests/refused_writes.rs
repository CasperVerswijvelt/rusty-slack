//! Writes Slack refuses: a plain sentence, no workspace error, and what was typed is kept for
//! the form. Shared fake source, paused tokio time. No network.

mod pins_support;

use pins_support::*;
use slack_core::*;
use std::sync::atomic::Ordering;

async fn opened() -> Run {
    let s = Shared::plain();
    let r = start(s).await;
    r.open("C1").await;
    r
}

fn refuse(r: &Run, code: &'static str) {
    *r.s.write_code.lock().unwrap() = Some(code);
}

fn accept(r: &Run) {
    *r.s.write_code.lock().unwrap() = None;
}

async fn said(r: &Run, text: &str) {
    let v = r
        .until(|v| v.toast.as_ref().is_some_and(|t| t.text == text))
        .await;
    assert_eq!(v.status, Status::Ready, "{text}");
}

#[tokio::test(start_paused = true)]
async fn a_refused_edit_delete_and_reaction_toast_without_a_workspace_error() {
    let r = opened().await;
    refuse(&r, "edit_window_closed");
    r.send(Command::Edit {
        channel: "C1".into(),
        ts: T4.into(),
        text: "after".into(),
    });
    said(
        &r,
        "Couldn't save the edit. It is too late to edit this message.",
    )
    .await;
    refuse(&r, "cant_delete_message");
    r.send(Command::Delete {
        channel: "C1".into(),
        ts: T4.into(),
    });
    said(
        &r,
        "Couldn't delete the message. This message can't be deleted.",
    )
    .await;
    refuse(&r, "too_many_reactions");
    r.send(Command::ToggleReaction {
        channel: "C1".into(),
        ts: T1.into(),
        name: "eyes".into(),
    });
    said(
        &r,
        "Couldn't add the reaction. This message has too many reactions.",
    )
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_failed_row_says_why() {
    let r = opened().await;
    *r.s.post_error.lock().unwrap() = Some("msg_too_long");
    r.send(Command::Send {
        channel: "C1".into(),
        thread_ts: None,
        text: "hello".into(),
        broadcast: false,
    });
    let v = r.until(|v| !v.send_errors.is_empty()).await;
    let row = v.messages.last().unwrap();
    let id = row.local_id.unwrap();
    assert_eq!(v.send_errors[&id], "The message is too long.");
    let label = v.send_label("You. hello. not sent.".into(), Some(id));
    assert_eq!(label, "You. hello. not sent. The message is too long.");

    r.s.post_ok.store(true, Ordering::SeqCst);
    r.send(Command::RetrySend { local_id: id });
    r.until(|v| v.send_errors.is_empty()).await;
}

fn status(text: &str) -> Command {
    Command::Availability(Availability::SetStatus {
        text: text.into(),
        emoji: "bus".into(),
        clear: ClearAfter::Hour1,
        pause: false,
    })
}

#[tokio::test(start_paused = true)]
async fn a_refused_status_is_kept_until_taken_or_dropped() {
    let r = opened().await;
    r.s.status_fail.store(true, Ordering::SeqCst);
    r.send(status("Commuting"));
    let v = r
        .until(|v| v.refused_form(&FormKey::Status).is_some())
        .await;
    let Some(FormText::Status {
        text, emoji, clear, ..
    }) = v.refused_form(&FormKey::Status)
    else {
        panic!("{:?}", v.refused_forms);
    };
    assert_eq!((text.as_str(), *clear), ("Commuting", ClearAfter::Hour1));
    assert_eq!(emoji.as_ref().unwrap().name, "bus");

    r.send(Command::DropRefusedForm(FormKey::Status));
    r.until(|v| v.refused_forms.is_empty()).await;

    r.send(status("Lunch"));
    r.until(|v| !v.refused_forms.is_empty()).await;
    r.s.status_fail.store(false, Ordering::SeqCst);
    r.send(status("Lunch"));
    r.settle().await;
    assert!(r.core.view().refused_forms.is_empty());
}

async fn comes_back(r: &Run, command: Command, key: FormKey) -> FormText {
    refuse(r, "restricted_action");
    r.send(command.clone());
    let v = r.until(|v| v.refused_form(&key).is_some()).await;
    let kept = v.refused_form(&key).unwrap().clone();
    accept(r);
    r.send(command);
    r.settle().await;
    assert_eq!(r.core.view().refused_form(&key), None);
    kept
}

#[tokio::test(start_paused = true)]
async fn a_refused_topic_keywords_and_people_come_back() {
    let r = opened().await;
    let topic = Command::SetTopic {
        conversation: "C1".into(),
        topic: "Release on Friday".into(),
    };
    let kept = comes_back(&r, topic, FormKey::Topic("C1".into())).await;
    assert_eq!(kept, FormText::Text("Release on Friday".into()));

    let keywords = Command::SetKeywords {
        text: "deploy, Release".into(),
    };
    let kept = comes_back(&r, keywords, FormKey::Keywords).await;
    assert_eq!(kept, FormText::Text("deploy, Release".into()));

    let invite = Command::Invite {
        conversation: "C1".into(),
        users: vec!["U1".into()],
    };
    let kept = comes_back(&r, invite, FormKey::People("C1".into())).await;
    let FormText::People(people) = kept else {
        panic!("{kept:?}");
    };
    assert_eq!(
        (people[0].id.as_str(), people[0].name.as_str()),
        ("U1", "Ann")
    );
}

#[tokio::test(start_paused = true)]
async fn a_refused_temporary_mute_says_no_success_first() {
    let r = opened().await;
    refuse(&r, "restricted_action");
    r.send(Command::TempMute {
        channel: "D1".into(),
        mute: TempMuteFor::OneHour,
    });
    r.settle().await;
    let toast = r.core.view().toast.clone().unwrap();
    assert!(toast.undo.is_none(), "{toast:?}");
}
