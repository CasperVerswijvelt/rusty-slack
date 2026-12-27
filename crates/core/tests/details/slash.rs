//! The slash commands that write or send: what is asked first, what is refused (and comes
//! back), and that nothing goes to the wrong place.

use super::*;
use slack_store::Store;

fn para(inlines: Vec<Inline>) -> Doc {
    Doc {
        blocks: vec![DocBlock::Paragraph(inlines)],
    }
}

fn text(t: &str) -> Inline {
    Inline::Text {
        text: t.into(),
        style: Style::default(),
    }
}

fn typed(t: &str) -> Doc {
    para(vec![text(t)])
}

fn mention(id: &str) -> Inline {
    Inline::User(id.into(), Default::default())
}

/// A core showing `channel`, its people known.
async fn on(s: Shared, channel: &str) -> Run {
    let r = start(s).await;
    r.members(channel).await;
    r.send(Command::CloseDetails);
    r.until(|v| v.details.is_none()).await;
    r
}

fn run(r: &Run, channel: &str, doc: Doc) {
    r.send(Command::RunSlash {
        conversation: channel.into(),
        thread: None,
        doc,
    });
}

/// What the command asks the app.
async fn asks(r: &Run) -> SlashOpened {
    let v = r
        .until(|v| v.slash_open.as_ref().is_some_and(|o| o.open.asks()))
        .await;
    v.slash_open.clone().unwrap()
}

fn answer(r: &Run, seq: u64, yes: bool) {
    r.send(Command::SlashAnswer(seq, yes));
}

/// Runs `doc` in `channel` and waits for it to come back; what was said.
async fn refused(r: &Run, channel: &str, doc: Doc) -> String {
    let seen = r.core.view().composer_restores.len();
    run(r, channel, doc.clone());
    let v = r.until(|v| v.composer_restores.len() > seen).await;
    let back = v.composer_restores.last().unwrap();
    assert_eq!((back.key.as_str(), &back.doc), (channel, &Some(doc)));
    r.settle().await;
    let v = r.core.view();
    let row = v
        .ephemerals
        .last()
        .map(|e| e.message.a11y_label(Default::default()));
    let toast = v.toast.as_ref().map(|t| t.text.clone());
    row.or(toast).unwrap_or_default()
}

fn posted(r: &Run) -> Vec<(String, String)> {
    r.s.posted.lock().unwrap().clone()
}

fn nothing_done(r: &Run) {
    assert!(r.s.writes().is_empty(), "{:?}", r.s.writes());
    assert!(posted(r).is_empty());
}

#[tokio::test(start_paused = true)]
async fn archive_asks_and_only_a_yes_archives() {
    let r = on(Shared::plain(), "C2").await;
    run(&r, "C2", typed("/archive"));
    let ask = asks(&r).await;
    assert_eq!(
        ask.open,
        SlashOpen::ConfirmArchive {
            name: "project".into()
        }
    );
    r.settle().await;
    nothing_done(&r);
    answer(&r, ask.seq, false);
    let v = r.until(|v| !v.composer_restores.is_empty()).await;
    assert_eq!(v.composer_restores[0].doc, Some(typed("/archive")));
    nothing_done(&r);
    // A second yes to an answered question does nothing.
    answer(&r, ask.seq, true);
    r.settle().await;
    nothing_done(&r);
    run(&r, "C2", typed("/archive"));
    let v = r
        .until(|v| v.slash_open.as_ref().is_some_and(|o| o.seq > ask.seq))
        .await;
    answer(&r, v.slash_open.as_ref().unwrap().seq, true);
    r.settle().await;
    assert_eq!(r.s.writes(), ["archive C2"]);
}

#[tokio::test(start_paused = true)]
async fn archive_is_refused_where_the_menu_refuses() {
    let r = on(Shared::plain(), "C1").await;
    assert!(
        refused(&r, "C1", typed("/archive"))
            .await
            .contains("#general")
    );
    r.open("D1", DetailsTab::About).await;
    r.send(Command::CloseDetails);
    let why = refused(&r, "D1", typed("/archive")).await;
    assert!(why.contains("channel only"), "{why}");
    nothing_done(&r);

    let r = on(Shared::plain(), "C2").await;
    r.event(Event::ChannelArchived {
        channel: "C2".into(),
        archived: true,
    });
    r.settle().await;
    let why = refused(&r, "C2", typed("/archive")).await;
    assert!(why.contains("already archived"), "{why}");

    let s = Shared::plain();
    *s.allowed.lock().unwrap() = Some(vec![]);
    let r = on(s, "C3").await;
    let why = refused(&r, "C3", typed("/archive")).await;
    assert!(why.contains("permission"), "{why}");
    nothing_done(&r);
}

/// The facts were never read: they are, before anything is asked.
#[tokio::test(start_paused = true)]
async fn rights_not_known_are_read_first_and_a_switch_cancels() {
    let s = Shared::plain();
    s.hold_info.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    run(&r, "C2", typed("/archive"));
    r.settle().await;
    assert!(r.core.view().slash_open.is_none());
    r.send(Command::OpenChannel("C3".into()));
    r.until(|v| v.selected.as_deref() == Some("C3")).await;
    r.s.hold_info.store(false, Ordering::SeqCst);
    r.s.release_info.notify_waiters();
    let v = r.until(|v| !v.composer_restores.is_empty()).await;
    assert_eq!(v.composer_restores[0].key, "C2");
    assert!(v.slash_open.is_none());
    nothing_done(&r);
}

#[tokio::test(start_paused = true)]
async fn remove_names_one_member_or_nobody() {
    let r = on(Shared::plain(), "C2").await;
    for doc in [
        para(vec![text("/remove "), mention("U2")]),
        typed("/kick @Bob Baker"),
        typed("/remove bob"),
    ] {
        let before = r.core.view().slash_open.as_ref().map_or(0, |o| o.seq);
        run(&r, "C2", doc.clone());
        let v = r
            .until(|v| v.slash_open.as_ref().is_some_and(|o| o.seq > before))
            .await;
        let ask = v.slash_open.clone().unwrap();
        assert_eq!(
            ask.open,
            SlashOpen::ConfirmRemove {
                user: "U2".into(),
                person: "Bob".into(),
                name: "project".into(),
            },
            "{doc:?}"
        );
        answer(&r, ask.seq, false);
    }
    r.settle().await;
    nothing_done(&r);
    for (line, why) in [
        ("/remove zed", "No one"),
        ("/remove bob now", "No one is called bob now"),
        ("/remove me", "/leave"),
    ] {
        let got = refused(&r, "C2", typed(line)).await;
        assert!(got.contains(why), "{line}: {got}");
    }
    let two = para(vec![text("/remove "), mention("U2"), mention("U3")]);
    refused(&r, "C2", two).await;
    let outsider = para(vec![text("/remove "), mention("U6")]);
    assert!(
        refused(&r, "C2", outsider)
            .await
            .contains("not in #project")
    );
    nothing_done(&r);
    run(&r, "C2", typed("/remove bob"));
    let v = r
        .until(|v| v.slash_open.as_ref().is_some_and(|o| o.seq == 4))
        .await;
    answer(&r, v.slash_open.as_ref().unwrap().seq, true);
    r.settle().await;
    assert_eq!(r.s.writes(), ["kick C2 U2"]);
}

/// The member list is never read, so one that fails to load is in nobody's way.
#[tokio::test(start_paused = true)]
async fn remove_needs_no_member_list() {
    let s = Shared::plain();
    *s.members_error.lock().unwrap() = Some("fatal_error");
    *s.edge_found.lock().unwrap() = Some(vec![user("U2")]);
    let r = start(s).await;
    r.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    *r.s.write_error.lock().unwrap() = Some("not_in_channel");
    run(&r, "C2", typed("/remove bob"));
    let ask = asks(&r).await;
    assert_eq!(
        ask.open,
        SlashOpen::ConfirmRemove {
            user: "U2".into(),
            person: "Bob".into(),
            name: "project".into(),
        }
    );
    // Slack says who is not there, and the line comes back.
    answer(&r, ask.seq, true);
    let v = r.until(|v| !v.composer_restores.is_empty()).await;
    assert_eq!(v.composer_restores[0].doc, Some(typed("/remove bob")));
    let v = r.until(|v| v.toast.is_some()).await;
    let toast = &v.toast.as_ref().unwrap().text;
    assert!(toast.contains("not in this channel"), "{toast}");
    assert_eq!(r.s.member_calls.load(Ordering::SeqCst), 0);
}

/// Before the first sync the server cannot be asked for others of that name.
#[tokio::test(start_paused = true)]
async fn a_name_that_could_not_be_checked_is_refused_and_a_pill_works() {
    let tmp = tempfile::tempdir().unwrap();
    let store = || Store::open(&tmp.path().join("cache.db")).unwrap();
    let r = start_with(Shared::plain(), store()).await;
    r.members("C2").await;
    drop(r);
    let s = Shared::plain();
    s.hold_boot.store(true, Ordering::SeqCst);
    let r = begin(s, store());
    r.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    for line in ["/remove bob", "/msg @Bob hi", "/dm @Bob"] {
        let why = refused(&r, "C2", typed(line)).await;
        assert!(why.contains("Couldn't check"), "{line}: {why}");
    }
    assert!(r.core.view().slash_open.is_none());
    nothing_done(&r);
    run(&r, "C2", para(vec![text("/remove "), mention("U2")]));
    let ask = asks(&r).await;
    assert!(matches!(ask.open, SlashOpen::ConfirmRemove { user, .. } if user == "U2"));
    run(&r, "C2", para(vec![text("/dm "), mention("U3")]));
    r.until(|v| v.selected.as_deref() == Some("D2")).await;
}

#[tokio::test(start_paused = true)]
async fn remove_without_the_right_is_refused_before_anyone_is_looked_up() {
    let r = start(Shared::plain()).await;
    r.send(Command::OpenChannel("C3".into()));
    r.until(|v| v.selected.as_deref() == Some("C3")).await;
    let why = refused(&r, "C3", typed("/remove zed")).await;
    assert!(why.contains("permission"), "{why}");
    assert_eq!(r.s.member_calls.load(Ordering::SeqCst), 0);
    nothing_done(&r);
}

#[tokio::test(start_paused = true)]
async fn rename_runs_by_the_details_rules_and_bare_opens_the_edit() {
    let r = on(Shared::plain(), "C2").await;
    run(&r, "C2", typed("/rename"));
    r.until(|v| {
        v.slash_open
            .as_ref()
            .is_some_and(|o| o.open == SlashOpen::EditName)
    })
    .await;
    assert!(
        refused(&r, "C2", typed("/rename a.b!"))
            .await
            .contains("special")
    );
    nothing_done(&r);
    run(&r, "C2", typed("/rename  New Name"));
    r.settle().await;
    assert_eq!(r.s.writes(), ["rename C2 new-name"]);
    *r.s.write_error.lock().unwrap() = Some("name_taken");
    let why = refused(&r, "C2", typed("/rename other")).await;
    assert!(why.contains("already taken"), "{why}");

    let s = Shared::plain();
    *s.allowed.lock().unwrap() = Some(vec![]);
    let r = on(s, "C3").await;
    assert!(
        refused(&r, "C3", typed("/rename x"))
            .await
            .contains("permission")
    );
    nothing_done(&r);
}

#[tokio::test(start_paused = true)]
async fn description_sets_or_opens_and_comes_back_when_refused() {
    let r = on(Shared::plain(), "C2").await;
    run(&r, "C2", typed("/description"));
    r.until(|v| {
        v.slash_open
            .as_ref()
            .is_some_and(|o| o.open == SlashOpen::EditDescription)
    })
    .await;
    nothing_done(&r);
    run(&r, "C2", typed("/description Where we plan"));
    r.settle().await;
    assert_eq!(r.s.writes(), ["purpose C2 Where we plan"]);
    let v = r.open("C2", DetailsTab::About).await;
    assert!(v.details.is_some());
    r.send(Command::CloseDetails);
    *r.s.write_error.lock().unwrap() = Some("restricted_action");
    let why = refused(&r, "C2", typed("/description no")).await;
    assert!(why.contains("permission"), "{why}");
}

#[tokio::test(start_paused = true)]
async fn msg_goes_to_the_one_target_and_keeps_its_own_draft() {
    let r = on(Shared::plain(), "C2").await;
    r.send(Command::SaveDraft {
        key: "C3".into(),
        text: "half written".into(),
    });
    r.send(Command::SaveDraft {
        key: "D1".into(),
        text: "for Ann later".into(),
    });
    r.settle().await;
    run(&r, "C2", typed("/msg #random hello there"));
    r.until(|v| v.selected.as_deref() == Some("C3")).await;
    r.settle().await;
    let sent = posted(&r);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "C3");
    assert!(sent[0].1.contains("hello there"), "{sent:?}");
    // The normal send path: the failed row stays, to send again.
    let v = r
        .until(|v| v.messages.iter().any(|m| m.send_state == SendState::Failed))
        .await;
    assert!(
        v.drafts
            .get("C3")
            .is_some_and(|d| d.contains("half written"))
    );

    run(
        &r,
        "C3",
        para(vec![text("/msg "), mention("U1"), text(" hi")]),
    );
    r.until(|v| v.selected.as_deref() == Some("D1")).await;
    r.settle().await;
    assert_eq!(posted(&r)[1].0, "D1");
    assert!(
        r.core
            .view()
            .drafts
            .get("D1")
            .is_some_and(|d| d.contains("for Ann later"))
    );
    // A new DM by name; no text only opens.
    run(&r, "D1", typed("/dm @Cy Clark"));
    r.until(|v| v.selected.as_deref() == Some("D2")).await;
    r.settle().await;
    assert_eq!(r.s.writes(), ["open U3"]);
    assert_eq!(posted(&r).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn msg_to_no_one_target_sends_nothing() {
    let s = Shared::plain();
    let twin = |id: &str| slack_api::User {
        display_name: Some("Ann".into()),
        ..user(id)
    };
    *s.edge_found.lock().unwrap() = Some(vec![user("U1"), twin("U9")]);
    let r = on(s, "C2").await;
    for (line, why) in [
        ("/msg @ann secret", "More than one"),
        ("/msg @zed secret", "No one is called"),
        ("/msg #nowhere secret", "not in #nowhere"),
        ("/msg ann secret", "Usage"),
        ("/msg", "Usage"),
    ] {
        let got = refused(&r, "C2", typed(line)).await;
        assert!(got.contains(why), "{line}: {got}");
    }
    nothing_done(&r);

    let r = on(Shared::plain(), "C2").await;
    r.event(Event::ChannelArchived {
        channel: "C3".into(),
        archived: true,
    });
    r.settle().await;
    let got = refused(&r, "C2", typed("/msg #random secret")).await;
    assert!(got.contains("random"), "{got}");
    nothing_done(&r);
}

/// The DM opens late and you went elsewhere: nothing is sent.
#[tokio::test(start_paused = true)]
async fn a_switch_while_the_dm_opens_cancels() {
    let s = Shared::plain();
    s.hold_open.store(true, Ordering::SeqCst);
    let r = on(s, "C2").await;
    run(&r, "C2", typed("/msg @Bob hi"));
    r.settle().await;
    r.send(Command::OpenChannel("C3".into()));
    r.until(|v| v.selected.as_deref() == Some("C3")).await;
    r.s.release_open.notify_waiters();
    let v = r.until(|v| !v.composer_restores.is_empty()).await;
    assert_eq!(v.composer_restores[0].key, "C2");
    assert_eq!(v.selected.as_deref(), Some("C3"));
    assert!(posted(&r).is_empty());
}

#[tokio::test(start_paused = true)]
async fn msg_with_a_mention_of_everyone_asks_for_the_target() {
    let s = Shared::plain();
    s.info_mut("C3", |i| i.num_members = Some(40));
    let r = on(s, "C2").await;
    let doc = para(vec![
        text("/msg #random "),
        Inline::Broadcast(Broadcast::Channel, Default::default()),
        text(" now"),
    ]);
    run(&r, "C2", doc.clone());
    let ask = asks(&r).await;
    assert!(matches!(
        &ask.open,
        SlashOpen::ConfirmSend { title, body }
            if title == "Send to 40 people?" && body.contains("#random")
    ));
    r.settle().await;
    assert_eq!(r.core.view().selected.as_deref(), Some("C2"));
    nothing_done(&r);
    answer(&r, ask.seq, false);
    let v = r.until(|v| !v.composer_restores.is_empty()).await;
    assert_eq!(v.composer_restores[0].doc, Some(doc.clone()));
    nothing_done(&r);
    run(&r, "C2", doc);
    let v = r
        .until(|v| v.slash_open.as_ref().is_some_and(|o| o.seq > ask.seq))
        .await;
    answer(&r, v.slash_open.as_ref().unwrap().seq, true);
    r.until(|v| v.selected.as_deref() == Some("C3")).await;
    r.settle().await;
    assert_eq!(posted(&r)[0].0, "C3");
}

#[tokio::test(start_paused = true)]
async fn the_new_message_pane_runs_what_needs_no_conversation() {
    let r = on(Shared::plain(), "C2").await;
    r.send(Command::RunPaneSlash(typed("/msg @nobody hi")));
    let v = r.until(|v| !v.composer_restores.is_empty()).await;
    assert_eq!(v.composer_restores[0].doc, Some(typed("/msg @nobody hi")));
    assert!(v.toast.as_ref().is_some_and(|t| t.text.contains("No one")));
    r.send(Command::RunPaneSlash(typed("/msg @Ann hi")));
    r.until(|v| {
        v.slash_open
            .as_ref()
            .is_some_and(|o| o.open == SlashOpen::LeavePane("D1".into()))
    })
    .await;
    r.settle().await;
    assert_eq!(posted(&r)[0].0, "D1");
}

/// `/topic` waits for a save of the form still on its way, so it ends last.
#[tokio::test(start_paused = true)]
async fn topic_goes_after_the_forms_older_save() {
    let r = on(Shared::plain(), "C2").await;
    r.s.hold.store(true, Ordering::SeqCst);
    r.send(Command::SetTopic {
        conversation: "C2".into(),
        topic: "A".into(),
    });
    r.settle().await;
    run(&r, "C2", typed("/topic B"));
    r.settle().await;
    assert_eq!(r.s.writes(), ["topic C2 A"], "one call at a time");
    r.s.release.notify_one();
    r.settle().await;
    r.s.release.notify_one();
    r.settle().await;
    assert_eq!(r.s.writes(), ["topic C2 A", "topic C2 B"]);
    assert_eq!(r.core.view().channel_topic, "B");
}

/// A refused `/invite` says what the Add people form says.
#[tokio::test(start_paused = true)]
async fn a_refused_invite_reads_like_the_form() {
    let r = on(Shared::plain(), "C2").await;
    *r.s.write_error.lock().unwrap() = Some("already_in_channel");
    let doc = para(vec![text("/invite "), mention("U5")]);
    let why = refused(&r, "C2", doc).await;
    assert!(why.ends_with("They are already in this channel"), "{why}");
}
