//! Slash commands (phase 8 T6, D6, D7): parsing, the built-ins, `chat.command`, replies shown
//! as ephemeral rows, against the shared fake source with paused tokio time. No network.

mod pins_support;

use pins_support::*;
use serde_json::json;
use slack_api::{CommandKind, Event, Message, SlashCommand};
use slack_core::*;
use std::sync::atomic::Ordering;
use std::time::Duration;

fn text(t: &str) -> Inline {
    Inline::Text {
        text: t.into(),
        style: Style::default(),
    }
}

fn para(inlines: Vec<Inline>) -> Doc {
    Doc {
        blocks: vec![DocBlock::Paragraph(inlines)],
    }
}

fn typed(s: &str) -> Doc {
    para(vec![text(s)])
}

fn blocks_of(doc: &Doc) -> Vec<slack_api::RichTextBlock> {
    doc.to_blocks(&CustomEmoji::default())
}

fn cmd(name: &str, app: Option<&str>, in_thread: bool) -> SlashCommand {
    SlashCommand {
        name: format!("/{name}"),
        desc: format!("{name} description"),
        usage: "[text]".into(),
        kind: if app.is_some() {
            CommandKind::App
        } else {
            CommandKind::Core
        },
        app_name: app.map(Into::into),
        aliases: vec![],
        canonical_name: None,
        runnable_in_thread: in_thread,
    }
}

/// A fake whose command list holds `/poll` (runs in threads) and `/giphy` (does not).
fn with_apps() -> Shared {
    let s = Shared::plain();
    *s.commands.lock().unwrap() = Some(vec![
        cmd("poll", Some("Polly"), true),
        cmd("giphy", Some("Giphy"), false),
    ]);
    s
}

fn run(r: &Run, doc: Doc) {
    run_in(r, doc, None);
}

fn run_in(r: &Run, doc: Doc, thread: Option<&str>) {
    r.send(Command::RunSlash {
        conversation: "C1".into(),
        thread: thread.map(Into::into),
        doc,
    });
}

fn calls(r: &Run) -> Vec<String> {
    r.s.calls.lock().unwrap().clone()
}

fn is_uuid_v4(id: &str) -> bool {
    let b = id.as_bytes();
    id.len() == 36
        && [8, 13, 18, 23].iter().all(|&i| b[i] == b'-')
        && b[14] == b'4'
        && b"89ab".contains(&b[19])
}

#[test]
fn parse_only_at_start() {
    let p = parse_slash(&typed("/me  waves hello")).unwrap();
    assert_eq!(p.command, "me");
    assert_eq!(p.disp, "/me");
    assert_eq!(p.args_doc, typed("waves hello"));
    // The word as typed in disp, lowercase in command; no arguments.
    let p = parse_slash(&typed("/Remind")).unwrap();
    assert_eq!((p.command.as_str(), p.disp.as_str()), ("remind", "/Remind"));
    assert!(p.args_doc.is_empty());
    // Pills after the word are arguments.
    let doc = para(vec![text("/invite "), Inline::User("U3".into())]);
    assert_eq!(
        parse_slash(&doc).unwrap().args_doc,
        para(vec![Inline::User("U3".into())])
    );
    for not in ["hello /me", " /me", "/usr/bin/env", "/", "//me", "me"] {
        assert!(parse_slash(&typed(not)).is_none(), "{not}");
    }
    // A pill first, or a command in a later paragraph, is plain text.
    assert!(parse_slash(&para(vec![Inline::User("U3".into()), text("/me")])).is_none());
    let later = Doc {
        blocks: vec![
            DocBlock::Paragraph(vec![text("hi")]),
            DocBlock::Paragraph(vec![text("/me waves")]),
        ],
    };
    assert!(parse_slash(&later).is_none());
    assert!(is_slash_command(&typed("/me hi")));
    assert!(!is_slash_command(&typed("hi")));
}

#[tokio::test(start_paused = true)]
async fn me_uses_me_message() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    run(&r, typed("/me waves"));
    r.settle().await;
    assert_eq!(calls(&r), ["me C1 waves"]);
    assert!(r.s.posts.lock().unwrap().is_empty());
    assert!(r.s.block_posts.lock().unwrap().is_empty());
    // Without text it shows the usage instead of calling.
    run(&r, typed("/me"));
    let v = r.until(|v| !v.ephemerals.is_empty()).await;
    assert!(said(&v.ephemerals[0]).contains("/me"), "{:?}", v.ephemerals);
    assert_eq!(calls(&r).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn shrug_appends_and_posts() {
    let s = Shared::plain();
    s.post_ok.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    run(&r, typed("/shrug no idea"));
    r.until(|v| v.messages.len() == 5).await;
    run(&r, typed("/shrug"));
    r.until(|v| v.messages.len() == 6).await;
    let posts = r.s.block_posts.lock().unwrap().clone();
    assert_eq!(posts.len(), 2);
    assert_eq!(
        posts[0].blocks,
        blocks_of(&typed("no idea \u{af}\\_(\u{30c4})_/\u{af}"))
    );
    assert_eq!(
        posts[1].blocks,
        blocks_of(&typed("\u{af}\\_(\u{30c4})_/\u{af}"))
    );
    assert!(r.s.command_calls.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn status_forms() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    // No text: the app opens the Set status modal, once per command.
    let before = r.core.view().open_status_seq;
    run(&r, typed("/status"));
    r.until(|v| v.open_status_seq == before + 1).await;
    run(&r, typed("/status :palm_tree: Vacationing"));
    r.settle().await;
    run(&r, typed("/status in a meeting"));
    r.settle().await;
    // An emoji pill counts as the emoji.
    run(
        &r,
        para(vec![
            text("/status "),
            Inline::Emoji {
                name: "bus".into(),
                skin_tone: None,
            },
            text(" Commuting"),
        ]),
    );
    r.settle().await;
    run(&r, typed("/status clear"));
    r.settle().await;
    let calls = r.s.status_calls.lock().unwrap().clone();
    let words = |t: &str, e: &str| (t.to_string(), e.to_string(), 0);
    assert_eq!(
        calls,
        [
            words("Vacationing", ":palm_tree:"),
            words("in a meeting", ":speech_balloon:"),
            words("Commuting", ":bus:"),
            words("", ""),
        ]
    );
    assert_eq!(r.core.view().open_status_seq, before + 1);
}

#[tokio::test(start_paused = true)]
async fn status_builtin_wins_over_list() {
    let s = with_apps();
    s.commands
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .push(cmd("status", Some("Statusbot"), true));
    let r = start(s).await;
    r.open("C1").await;
    run(&r, typed("/status :bus: Commuting"));
    r.settle().await;
    assert_eq!(r.s.status_calls.lock().unwrap().len(), 1);
    assert!(r.s.command_calls.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn away_toggles_from_current_presence() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    run(&r, typed("/away"));
    let v = r.until(|v| v.self_presence == Some(Presence::Away)).await;
    assert_eq!(v.self_presence, Some(Presence::Away));
    r.settle().await;
    // Away now: the next one goes back to automatic.
    run(&r, typed("/away"));
    r.until(|v| v.self_presence == Some(Presence::Active)).await;
    r.settle().await;
    assert_eq!(calls(&r), ["presence away", "presence auto"]);
    // Slack's own report of being away counts as well.
    r.event(Event::ManualPresenceChange {
        presence: Presence::Away,
    });
    r.until(|v| v.self_presence == Some(Presence::Away)).await;
    run(&r, typed("/away"));
    r.settle().await;
    assert_eq!(calls(&r).last().unwrap(), "presence auto");
}

#[test]
fn dnd_args_forms() {
    use DndArg::*;
    for (arg, want) in [
        ("30", Minutes(30)),
        ("30 minutes", Minutes(30)),
        ("30minutes", Minutes(30)),
        ("for 15 mins", Minutes(15)),
        ("1 hour", Minutes(60)),
        ("2 hours", Minutes(120)),
        ("  For 2 HRS ", Minutes(120)),
        ("off", Off),
        ("Off ", Off),
    ] {
        assert_eq!(dnd_minutes(arg), Some(want), "{arg}");
    }
    for arg in [
        "",
        "0",
        "until 5pm",
        "until tomorrow morning",
        "1.5 hours",
        "soon",
        "30 days",
        "-5",
    ] {
        assert_eq!(dnd_minutes(arg), None, "{arg}");
    }
}

#[tokio::test(start_paused = true)]
async fn dnd_forms_call_dnd() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    run(&r, typed("/dnd for 15 mins"));
    r.settle().await;
    run(&r, typed("/dnd 1 hour"));
    r.settle().await;
    run(&r, typed("/dnd off"));
    r.settle().await;
    assert_eq!(calls(&r), ["dnd 15", "dnd 60", "dnd off"]);
    assert!(r.s.command_calls.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn dnd_unknown_form_goes_remote() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    run(&r, typed("/dnd until 5pm"));
    r.settle().await;
    run(&r, typed("/dnd"));
    r.settle().await;
    assert!(calls(&r).is_empty());
    let sent = r.s.command_calls.lock().unwrap().clone();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].command, "/dnd");
    assert_eq!(sent[0].args, Some(blocks_of(&typed("until 5pm"))));
    assert_eq!(sent[1].args, None);
}

#[tokio::test(start_paused = true)]
async fn command_arguments_keep_addresses_as_text() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    run(&r, typed("/dnd until https://e.com/a"));
    r.settle().await;
    let sent = r.s.command_calls.lock().unwrap().clone();
    let want = typed("until https://e.com/a").to_blocks_verbatim(&CustomEmoji::default());
    assert_eq!(sent[0].args, Some(want));
    let json = serde_json::to_string(&sent[0].args).unwrap();
    assert!(!json.contains("\"link\""), "{json}");
}

#[tokio::test(start_paused = true)]
async fn mute_toggles_channel() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    let muted = |v: &ViewState| {
        v.sections
            .iter()
            .flat_map(|s| &s.rows)
            .find(|row| row.id == "C1")
            .is_some_and(|row| row.muted)
    };
    run(&r, typed("/mute"));
    r.until(muted).await;
    r.settle().await;
    run(&r, typed("/mute"));
    r.until(|v| !muted(v)).await;
    r.settle().await;
    assert_eq!(
        calls(&r),
        [
            "pref muted C1 true sync=false",
            "pref muted C1 false sync=false"
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn invite_uses_pill_ids() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    run(
        &r,
        para(vec![
            text("/invite "),
            Inline::User("U3".into()),
            text(" "),
            Inline::User("U4".into()),
        ]),
    );
    r.settle().await;
    assert_eq!(calls(&r), ["invite C1 U3,U4"]);
    // A typed name is not a person: an error row, no call.
    run(&r, typed("/invite @bob"));
    let v = r.until(|v| !v.ephemerals.is_empty()).await;
    assert!(said(&v.ephemerals[0]).contains("/invite"));
    assert_eq!(calls(&r).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn topic_sets_topic() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    run(&r, typed("/topic Ship it & celebrate"));
    r.settle().await;
    assert_eq!(calls(&r), ["topic C1 Ship it & celebrate"]);
}

#[tokio::test(start_paused = true)]
async fn remind_goes_remote() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    run(&r, typed("/remind me to stretch in 5 minutes"));
    r.settle().await;
    assert!(calls(&r).is_empty());
    let sent = r.s.command_calls.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].channel, "C1");
    assert_eq!(sent[0].command, "/remind");
    assert_eq!(sent[0].disp, "/remind");
    assert_eq!(
        sent[0].args,
        Some(blocks_of(&typed("me to stretch in 5 minutes")))
    );
}

#[tokio::test(start_paused = true)]
async fn remote_sends_client_token() {
    let r = start(with_apps()).await;
    r.open("C1").await;
    // Waits for the list: a listed command goes out under its listed name.
    r.until(|v| v.autocomplete.commands.iter().any(|c| c.name == "poll"))
        .await;
    run(&r, typed("/POLL lunch?"));
    r.settle().await;
    run_in(&r, typed("/poll again"), Some(T1));
    r.settle().await;
    let sent = r.s.command_calls.lock().unwrap().clone();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].command, "/poll");
    assert_eq!(sent[0].disp, "/POLL");
    assert_eq!(sent[0].thread_ts, None);
    assert_eq!(sent[1].thread_ts.as_deref(), Some(T1));
    assert!(
        is_uuid_v4(&sent[0].client_token),
        "{}",
        sent[0].client_token
    );
    assert!(is_uuid_v4(&sent[1].client_token));
    assert_ne!(sent[0].client_token, sent[1].client_token);
}

#[tokio::test(start_paused = true)]
async fn ephemeral_row_has_time_label() {
    let s = with_apps();
    *s.command_response.lock().unwrap() = Some("Poll created".into());
    let r = start(s).await;
    r.open("C1").await;
    run(&r, typed("/poll lunch?"));
    let v = r.until(|v| !v.ephemerals.is_empty()).await;
    let row = &v.ephemerals[0];
    let b = row.message.time_label.as_bytes();
    assert!(row.message.ts.contains('.'), "{}", row.message.ts);
    assert!(
        b.len() == 5 && b[2] == b':' && b.iter().filter(|c| c.is_ascii_digit()).count() == 4,
        "{}",
        row.message.time_label
    );
}

#[tokio::test(start_paused = true)]
async fn remote_reply_shows_ephemeral() {
    let s = with_apps();
    *s.command_response.lock().unwrap() = Some("Poll created".into());
    let r = start(s).await;
    r.open("C1").await;
    run(&r, typed("/poll lunch?"));
    let v = r.until(|v| !v.ephemerals.is_empty()).await;
    let row = &v.ephemerals[0];
    assert_eq!(said(row), "Poll created");
    assert_eq!(row.conversation, "C1");
    assert_eq!(row.thread, None);
    assert_eq!(row.message.author, "Slackbot");
    // In a thread the row belongs to the thread.
    run_in(&r, typed("/poll again"), Some(T1));
    let v = r
        .until(|v| v.ephemerals.iter().any(|e| e.thread.is_some()))
        .await;
    assert_eq!(v.ephemerals.len(), 1);
    assert_eq!(v.ephemerals[0].thread.as_deref(), Some(T1));
    // Nothing is a message: the list is as it was.
    assert_eq!(v.messages.len(), 4);
}

#[tokio::test(start_paused = true)]
async fn error_codes_map_to_copy() {
    let r = start(with_apps()).await;
    r.open("C1").await;
    let cases = [
        ("restricted_action", "Workspace Owner"),
        ("unknown_command", "not a valid command"),
        ("restricted_in_threads", "threads"),
        ("dispatch_failed", "did not respond"),
        (
            "some_other_code",
            "failed with the error \"some_other_code\"",
        ),
    ];
    for (code, want) in cases {
        *r.s.command_error.lock().unwrap() = Some(code);
        run(&r, typed("/poll x"));
        let v = r
            .until(|v| v.ephemerals.first().is_some_and(|e| said(e).contains(want)))
            .await;
        assert_eq!(v.ephemerals.len(), 1, "{code}");
        assert!(said(&v.ephemerals[0]).contains("/poll"), "{code}");
    }
    // `silence_error` shows nothing, and the earlier feedback is gone.
    *r.s.command_error.lock().unwrap() = Some("silence_error");
    run(&r, typed("/poll x"));
    r.until(|v| v.ephemerals.is_empty()).await;
    r.settle().await;
    assert!(r.core.view().ephemerals.is_empty());
}

#[tokio::test(start_paused = true)]
async fn unknown_within_30s_fails_locally() {
    let s = Shared::plain();
    *s.command_error.lock().unwrap() = Some("unknown_command");
    let r = start(s).await;
    r.open("C1").await;
    run(&r, typed("/nope a"));
    r.until(|v| !v.ephemerals.is_empty()).await;
    assert_eq!(r.s.command_calls.lock().unwrap().len(), 1);
    // Again, in the same channel: the same answer without a call.
    run(&r, typed("/nope b"));
    r.settle().await;
    assert_eq!(r.s.command_calls.lock().unwrap().len(), 1);
    let v = r.core.view();
    assert_eq!(v.ephemerals.len(), 1);
    assert!(said(&v.ephemerals[0]).contains("not a valid command"));
    // Another name is asked.
    run(&r, typed("/other"));
    r.settle().await;
    assert_eq!(r.s.command_calls.lock().unwrap().len(), 2);
    // After 30 s it is asked again.
    tokio::time::sleep(Duration::from_secs(31)).await;
    run(&r, typed("/nope c"));
    r.settle().await;
    assert_eq!(r.s.command_calls.lock().unwrap().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn not_runnable_in_thread_fails_locally() {
    let r = start(with_apps()).await;
    r.open("C1").await;
    r.until(|v| v.autocomplete.commands.iter().any(|c| c.name == "giphy"))
        .await;
    run_in(&r, typed("/giphy cats"), Some(T1));
    let v = r.until(|v| !v.ephemerals.is_empty()).await;
    assert!(
        said(&v.ephemerals[0]).contains("threads"),
        "{:?}",
        v.ephemerals
    );
    assert_eq!(v.ephemerals[0].thread.as_deref(), Some(T1));
    assert!(r.s.command_calls.lock().unwrap().is_empty());
    // In the channel it runs.
    run(&r, typed("/giphy cats"));
    r.settle().await;
    assert_eq!(r.s.command_calls.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn next_command_replaces_feedback() {
    let s = with_apps();
    *s.command_response.lock().unwrap() = Some("one".into());
    let r = start(s).await;
    r.open("C1").await;
    // An app's own ephemeral stays: it is not command feedback.
    r.event(Event::Message {
        channel: "C1".into(),
        message: Message {
            ts: "1700000700.000000".into(),
            bot_id: Some("B1".into()),
            username: Some("Pollbot".into()),
            text: "kept".into(),
            is_ephemeral: true,
            ..Default::default()
        },
    });
    r.until(|v| v.ephemerals.len() == 1).await;
    run(&r, typed("/poll a"));
    let v = r.until(|v| v.ephemerals.len() == 2).await;
    let first = v.ephemerals[1].id;
    *r.s.command_response.lock().unwrap() = Some("two".into());
    run(&r, typed("/poll b"));
    let v = r
        .until(|v| v.ephemerals.iter().any(|e| said(e) == "two"))
        .await;
    let texts: Vec<_> = v.ephemerals.iter().map(said).collect();
    assert_eq!(texts, ["kept", "two"]);
    assert_ne!(v.ephemerals[1].id, first);
}

#[tokio::test(start_paused = true)]
async fn dismiss_removes_row() {
    let s = with_apps();
    *s.command_response.lock().unwrap() = Some("hello".into());
    let r = start(s).await;
    r.open("C1").await;
    run(&r, typed("/poll a"));
    let v = r.until(|v| !v.ephemerals.is_empty()).await;
    r.send(Command::DismissEphemeral(v.ephemerals[0].id));
    r.until(|v| v.ephemerals.is_empty()).await;
    // An id nobody has changes nothing.
    r.send(Command::DismissEphemeral(9999));
    r.settle().await;
}

#[tokio::test(start_paused = true)]
async fn gateway_ephemeral_message_shows_row() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.event(Event::Message {
        channel: "C1".into(),
        message: Message {
            ts: "1700000700.000000".into(),
            bot_id: Some("B1".into()),
            username: Some("Pollbot".into()),
            text: "Only you can see this".into(),
            is_ephemeral: true,
            ..Default::default()
        },
    });
    let v = r.until(|v| !v.ephemerals.is_empty()).await;
    let row = &v.ephemerals[0];
    assert_eq!(said(row), "Only you can see this");
    assert_eq!(row.message.author, "Pollbot");
    assert_eq!(row.conversation, "C1");
    // Not a message: not in the list, not in the cache.
    assert_eq!(v.messages.len(), 4);
    assert!(v.messages.iter().all(|m| m.ts != "1700000700.000000"));
    // One for a conversation that is not open waits there.
    r.event(Event::Message {
        channel: "D1".into(),
        message: Message {
            ts: "1700000701.000000".into(),
            bot_id: Some("B1".into()),
            username: Some("Pollbot".into()),
            text: "elsewhere".into(),
            is_ephemeral: true,
            ..Default::default()
        },
    });
    r.settle().await;
    assert_eq!(r.core.view().ephemerals.len(), 1);
}

/// Giphy's preview: named by its bot only, its picture and buttons in an attachment.
fn giphy_preview(title: &str) -> Message {
    let button = |id: &str| {
        json!({"type": "button", "action_id": id, "value": title,
            "text": {"type": "plain_text", "text": id}})
    };
    serde_json::from_value(json!({
        "type": "message", "subtype": "bot_message", "text": "", "bot_id": "B1",
        "ts": "1700000700.000000", "is_ephemeral": true,
        "attachments": [{"id": 1, "fallback": "giphy: url", "blocks": [
            {"type": "image", "image_url": "https://media.example/a.gif", "alt_text": title,
                "title": {"type": "plain_text", "text": title}},
            {"type": "actions", "block_id": "preview",
                "elements": [button("post"), button("shuffle")]},
        ]}],
    }))
    .unwrap()
}

#[tokio::test(start_paused = true)]
async fn app_ephemeral_shows_its_content_and_buttons() {
    let title = |r: &EphemeralRow| match &r.message.attachments[0].blocks[..] {
        [BlockRow::Image { title, .. }] => title.clone().unwrap(),
        other => panic!("{other:?}"),
    };
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.event(Event::Message {
        channel: "C1".into(),
        message: giphy_preview("one"),
    });
    // Its name and icon come from `bots.info`.
    let v = r
        .until(|v| v.ephemerals.iter().any(|e| e.message.author == "giphy"))
        .await;
    let row = &v.ephemerals[0];
    assert!(row.message.app && row.message.avatar.is_some());
    assert!(
        row.message
            .a11y_label
            .starts_with("Only visible to you. giphy, ")
    );
    assert_eq!(title(row), "one");
    assert_eq!(row.buttons.len(), 2);

    // A press sends the button as received, with its block's id.
    r.send(Command::PressEphemeral {
        id: row.id,
        rev: row.rev,
        button: 1,
    });
    r.settle().await;
    let press = r.s.presses.lock().unwrap().pop().unwrap();
    assert_eq!(
        (press.channel.as_str(), press.ts.as_str()),
        ("C1", "1700000700.000000")
    );
    assert_eq!((press.attachment_id, press.bot_id.as_str()), (1, "B1"));
    assert_eq!(press.app_id.as_deref(), Some("A1"));
    let action: serde_json::Value = serde_json::from_str(&press.action.0).unwrap();
    assert_eq!(
        action,
        json!({"type": "button", "action_id": "shuffle", "block_id": "preview", "value": "one",
            "text": {"type": "plain_text", "text": "shuffle"}})
    );
    // Slack took it: the buttons wait for the app, then free themselves.
    assert!(r.core.view().ephemerals[0].busy);
    r.until(|v| !v.ephemerals[0].busy).await;

    // While Slack has a press, the app's edit does not free the buttons.
    let gate = r.s.press_gate.lock().await;
    let again = || Command::PressEphemeral {
        id: row.id,
        rev: row.rev,
        button: 0,
    };
    r.send(again());
    r.until(|v| v.ephemerals[0].busy).await;

    // The app changes the row in place, then removes it.
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: giphy_preview("two"),
    });
    let v = r.until(|v| title(&v.ephemerals[0]) == "two").await;
    assert_eq!((v.ephemerals.len(), v.ephemerals[0].id), (1, row.id));
    assert!(v.ephemerals[0].busy);
    // An edit makes a press of the old picture stale.
    assert!(v.ephemerals[0].rev > row.rev);
    r.send(again());
    r.settle().await;
    drop(gate);
    r.until(|v| !v.ephemerals[0].busy).await;
    assert_eq!(r.s.presses.lock().unwrap().len(), 1);
    r.event(Event::MessageDeleted {
        channel: "C1".into(),
        ts: "1700000700.000000".into(),
    });
    r.until(|v| v.ephemerals.is_empty()).await;
    // A change to a row that is gone does not bring it back.
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: giphy_preview("three"),
    });
    r.settle().await;
    assert!(r.core.view().ephemerals.is_empty());
}

/// Presses button `button` of the first row as it is now.
fn press_now(r: &Run, button: usize) {
    let row = r.core.view().ephemerals[0].clone();
    r.send(Command::PressEphemeral {
        id: row.id,
        rev: row.rev,
        button,
    });
}

async fn with_preview() -> Run {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.event(Event::Message {
        channel: "C1".into(),
        message: giphy_preview("one"),
    });
    r.until(|v| !v.ephemerals.is_empty()).await;
    r
}

#[tokio::test(start_paused = true)]
async fn press_of_an_old_picture_is_ignored() {
    let r = with_preview().await;
    let old = r.core.view().ephemerals[0].clone();
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: giphy_preview("two"),
    });
    let v = r.until(|v| v.ephemerals[0].rev > old.rev).await;
    // The same id and button index, but it names the picture the click saw.
    r.send(Command::PressEphemeral {
        id: old.id,
        rev: old.rev,
        button: 0,
    });
    r.settle().await;
    assert!(r.s.presses.lock().unwrap().is_empty());
    assert!(!v.ephemerals[0].busy);
    press_now(&r, 0);
    r.settle().await;
    let sent = r.s.presses.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].action.0.contains("two"));
}

#[tokio::test(start_paused = true)]
async fn buttons_wait_for_the_app_after_slack_took_a_press() {
    let r = with_preview().await;
    press_now(&r, 0);
    r.settle().await;
    assert!(r.core.view().ephemerals[0].busy);
    // A second click on the same picture sends nothing.
    press_now(&r, 0);
    r.settle().await;
    assert_eq!(r.s.presses.lock().unwrap().len(), 1);
    // The app's answer frees them at once.
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: giphy_preview("two"),
    });
    r.until(|v| !v.ephemerals[0].busy).await;
    // No answer: they free themselves after a few seconds.
    press_now(&r, 0);
    r.settle().await;
    assert!(r.core.view().ephemerals[0].busy);
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(r.core.view().ephemerals[0].busy);
    r.until(|v| !v.ephemerals[0].busy).await;
    assert_eq!(r.s.presses.lock().unwrap().len(), 2);
    press_now(&r, 0);
    r.settle().await;
    assert_eq!(r.s.presses.lock().unwrap().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn press_goes_without_app_id_when_bots_info_hangs() {
    let s = Shared::plain();
    s.bot_hangs.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    r.event(Event::Message {
        channel: "C1".into(),
        message: giphy_preview("one"),
    });
    r.until(|v| !v.ephemerals.is_empty()).await;
    press_now(&r, 0);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(r.s.presses.lock().unwrap().is_empty());
    tokio::time::sleep(Duration::from_secs(2)).await;
    let sent = r.s.presses.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].app_id, None);
}

#[tokio::test(start_paused = true)]
async fn failed_press_toasts_and_frees_the_buttons() {
    let r = with_preview().await;
    *r.s.press_error.lock().unwrap() = Some("internal_error");
    press_now(&r, 0);
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(v.toast.as_ref().unwrap().text, "The app didn't respond");
    assert!(!v.ephemerals[0].busy);
    // Free to try again.
    press_now(&r, 0);
    r.settle().await;
    assert_eq!(r.s.presses.lock().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn press_with_a_dead_session_signs_out() {
    let r = with_preview().await;
    *r.s.press_error.lock().unwrap() = Some("invalid_auth");
    press_now(&r, 0);
    let v = r
        .until(|v| v.status == Status::SignedOut { by_user: false })
        .await;
    assert!(v.toast.is_none());
    assert!(!v.ephemerals[0].busy);
}

#[tokio::test(start_paused = true)]
async fn message_without_a_bot_keeps_no_buttons() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    let mut m = giphy_preview("one");
    m.bot_id = None;
    m.username = Some("Giphy".into());
    r.event(Event::Message {
        channel: "C1".into(),
        message: m,
    });
    let v = r.until(|v| !v.ephemerals.is_empty()).await;
    assert!(v.ephemerals[0].buttons.is_empty());
}

#[tokio::test(start_paused = true)]
async fn controls_we_cannot_draw_are_shown_disabled() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    let text = |t: &str| json!({"type": "plain_text", "text": t});
    let m: Message = serde_json::from_value(json!({
        "type": "message", "subtype": "bot_message", "text": "Approve?", "bot_id": "B1",
        "ts": "1700000700.000000", "is_ephemeral": true,
        "attachments": [{"id": 1, "blocks": [
            {"type": "actions", "block_id": "ask", "elements": [
                {"type": "button", "action_id": "yes", "text": text("Approve")},
                {"type": "button", "action_id": "no", "text": text("Reject"),
                    "confirm": {"title": text("Sure?")}},
                {"type": "static_select", "action_id": "pick", "placeholder": text("Pick")},
            ]},
        ]}],
    }))
    .unwrap();
    r.event(Event::Message {
        channel: "C1".into(),
        message: m,
    });
    let v = r.until(|v| !v.ephemerals.is_empty()).await;
    let row = &v.ephemerals[0];
    let shown: Vec<_> = row
        .buttons
        .iter()
        .map(|b| (b.label.as_str(), b.enabled))
        .collect();
    assert_eq!(
        shown,
        [("Approve", true), ("Reject", false), ("Pick", false)]
    );
    // A disabled one cannot be pressed, even when asked.
    press_now(&r, 1);
    r.settle().await;
    assert!(r.s.presses.lock().unwrap().is_empty());
    press_now(&r, 0);
    r.settle().await;
    assert_eq!(r.s.presses.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn command_list_merges_builtins_and_apps() {
    let s = with_apps();
    // A listed `/me` or `/status` never replaces the built-in.
    s.commands
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .push(cmd("status", Some("Statusbot"), true));
    let r = start(s).await;
    r.open("C1").await;
    let v = r
        .until(|v| v.autocomplete.commands.iter().any(|c| c.name == "poll"))
        .await;
    let all = &v.autocomplete.commands;
    for name in [
        "me", "shrug", "status", "away", "dnd", "remind", "mute", "leave", "invite", "topic",
    ] {
        assert!(
            all.iter().any(|c| c.name == name && c.app.is_none()),
            "{name}"
        );
    }
    let poll = all.iter().find(|c| c.name == "poll").unwrap();
    assert_eq!(poll.app.as_deref(), Some("Polly"));
    assert_eq!(poll.description, "poll description");
    assert!(all.iter().any(|c| c.name == "giphy"));
    assert_eq!(all.iter().filter(|c| c.name == "status").count(), 1);
}

/// What a row says.
fn said(r: &EphemeralRow) -> String {
    r.message
        .spans
        .iter()
        .map(|s| match s {
            Span::Text { text, .. } => text.as_str(),
            _ => "",
        })
        .collect()
}
