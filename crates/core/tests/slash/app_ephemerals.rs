//! An app's ephemeral message: its content, buttons and presses.

use super::*;
use slack_api::Container;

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

/// The controls of `m`, those of its attachments last.
fn controls(m: &MessageRow) -> Vec<ControlRow> {
    m.blocks
        .iter()
        .chain(m.attachments.iter().flat_map(|a| &a.blocks))
        .filter_map(|b| match b {
            BlockRow::Actions(list) => Some(list.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

#[tokio::test(start_paused = true)]
async fn app_ephemeral_shows_its_content_and_buttons() {
    let title = |r: &EphemeralRow| match &r.message.attachments[0].blocks[..] {
        [BlockRow::Image { title, .. }, ..] => words(title.as_ref().unwrap()),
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
    let press = |button| {
        Some(ControlPress {
            id: row.id,
            rev: row.rev,
            button,
        })
    };
    let shown: Vec<_> = controls(&row.message).iter().map(|c| c.press).collect();
    assert_eq!(shown, [press(0), press(1)]);

    // A press sends the button as received, with its block's id.
    r.send(Command::PressEphemeral {
        id: row.id,
        rev: row.rev,
        button: 1,
    });
    r.settle().await;
    let press = r.s.presses.lock().unwrap().pop().unwrap();
    let place = Container::Attachment {
        channel: "C1".into(),
        ts: "1700000700.000000".into(),
        attachment_id: 1,
        ephemeral: true,
    };
    assert!(press.container == place);
    assert_eq!(press.state.0, r#"{"values":{}}"#);
    assert_eq!(press.app.bot_id, "B1");
    assert_eq!(press.app.app_id.as_deref(), Some("A1"));
    let action: serde_json::Value = serde_json::from_str(&press.action.0).unwrap();
    assert_eq!(
        action,
        json!({"type": "button", "action_id": "shuffle", "block_id": "preview", "value": "one",
            "text": {"type": "plain_text", "text": "shuffle"}})
    );
    // Slack took it: the buttons wait for the app, then free themselves.
    let waiting = r.core.view().ephemerals[0].clone();
    assert!(
        waiting.busy
            && controls(&waiting.message)
                .iter()
                .all(|c| !c.control.enabled)
    );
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
    assert_eq!(sent[0].app.app_id, None);
}

/// The app id on the message wins over what `bots.info` says (the fake says "A1").
#[tokio::test(start_paused = true)]
async fn press_sends_the_app_id_of_the_message() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    let mut message = giphy_preview("one");
    message.app_id = Some("A9".into());
    r.event(Event::Message {
        channel: "C1".into(),
        message,
    });
    r.until(|v| !v.ephemerals.is_empty()).await;
    press_now(&r, 0);
    r.settle().await;
    let sent = r.s.presses.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].app.app_id.as_deref(), Some("A9"));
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
async fn message_without_a_bot_has_only_disabled_buttons() {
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
    let shown = controls(&v.ephemerals[0].message);
    assert!(shown.len() == 2 && shown.iter().all(|c| !c.control.enabled));
    press_now(&r, 0);
    r.settle().await;
    assert!(r.s.presses.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn controls_we_cannot_press_are_shown_disabled() {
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
    let shown = controls(&row.message);
    let shown: Vec<_> = shown
        .iter()
        .map(|c| (c.control.label.as_str(), c.control.enabled))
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

/// Controls we cannot press, blocks we do not draw and other attachments come before the button:
/// a press still sends the one that was clicked.
#[tokio::test(start_paused = true)]
async fn press_sends_the_button_that_shows_it() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    let text = |t: &str| json!({"type": "plain_text", "text": t});
    let button = |t: &str| json!({"type": "button", "action_id": t, "text": text(t)});
    let actions = |id: &str, elements: serde_json::Value| json!({"type": "actions", "block_id": id, "elements": elements});
    let m: Message = serde_json::from_value(json!({
        "type": "message", "subtype": "bot_message", "text": "", "bot_id": "B1",
        "ts": "1700000700.000000", "is_ephemeral": true,
        // What a press here sends is not known: disabled.
        "blocks": [actions("own", json!([button("Own")]))],
        "attachments": [
            {"id": 4},
            {"id": 7, "blocks": [
                {"type": "input", "element": {}},
                actions("a", json!([{"type": "static_select", "options": []}, button("One")])),
            ], "actions": [{"type": "button", "text": "Legacy"}]},
            {"id": 9, "blocks": [actions("b", json!([button("Two")]))]},
        ],
    }))
    .unwrap();
    r.event(Event::Message {
        channel: "C1".into(),
        message: m,
    });
    let v = r.until(|v| !v.ephemerals.is_empty()).await;
    let live: Vec<_> = controls(&v.ephemerals[0].message)
        .into_iter()
        .filter(|c| c.control.enabled)
        .collect();
    let labels: Vec<_> = live.iter().map(|c| c.control.label.as_str()).collect();
    assert_eq!(labels, ["One", "Two"]);
    press_now(&r, live[1].press.unwrap().button);
    r.settle().await;
    let sent = r.s.presses.lock().unwrap().pop().unwrap();
    assert!(matches!(
        sent.container,
        Container::Attachment {
            attachment_id: 9,
            ..
        }
    ));
    let action: serde_json::Value = serde_json::from_str(&sent.action.0).unwrap();
    assert_eq!(
        (&action["action_id"], &action["block_id"]),
        (&json!("Two"), &json!("b"))
    );
}

/// A button in a message for everyone draws disabled: no press exists for it. The cache keeps it
/// as received.
#[tokio::test(start_paused = true)]
async fn button_of_a_normal_message_cannot_be_pressed_and_is_cached_whole() {
    let path = std::env::temp_dir().join(format!("slack-core-raw-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let r = start_with(Shared::plain(), slack_store::Store::open(&path).unwrap()).await;
    r.open("C1").await;
    let mut m = serde_json::to_value(json!({
        "type": "message", "subtype": "bot_message", "text": "Deploy?", "bot_id": "B1",
        "ts": "1700000700.000000",
    }))
    .unwrap();
    let block = json!([{"type": "actions", "block_id": "ask", "elements": [
        {"type": "button", "action_id": "yes", "text": {"type": "plain_text", "text": "Approve"},
            "only_in_raw": "raw-marker"},
    ]}]);
    m["blocks"] = block.clone();
    m["attachments"] = json!([{"id": 1, "blocks": block}]);
    let message: Message = serde_json::from_value(m).unwrap();
    r.event(Event::Message {
        channel: "C1".into(),
        message,
    });
    let v = r
        .until(|v| v.messages.last().is_some_and(|m| !m.blocks.is_empty()))
        .await;
    let shown = controls(v.messages.last().unwrap());
    assert_eq!(shown.len(), 2);
    assert!(
        shown
            .iter()
            .all(|c| c.press.is_none() && !c.control.enabled)
    );
    r.settle().await;
    assert!(r.s.presses.lock().unwrap().is_empty());
    let cached = slack_store::Store::open(&path)
        .unwrap()
        .latest_messages("C1", 1)
        .unwrap();
    let cached = serde_json::to_string(&(&cached[0].blocks, &cached[0].attachments)).unwrap();
    assert_eq!(cached.matches("raw-marker").count(), 2, "{cached}");
    let _ = std::fs::remove_file(&path);
}

#[tokio::test(start_paused = true)]
async fn plain_text_with_emoji_off_keeps_its_codes() {
    let off = |t: &str| json!({"type": "plain_text", "text": t, "emoji": false});
    let message: Message = serde_json::from_value(json!({
        "type": "message", "subtype": "bot_message", "text": "", "bot_id": "B1",
        "ts": "1700000700.000000", "is_ephemeral": true,
        "blocks": [
            {"type": "header", "text": off(":fire: header")},
            {"type": "section", "text": off(":fire: section"), "fields": [off(":fire: field")]},
            {"type": "context", "elements": [off(":fire: context")]},
            {"type": "image", "image_url": "https://media.example/a.gif", "alt_text": "a",
                "title": off(":fire: image")},
            {"type": "actions", "block_id": "b", "elements": [
                {"type": "button", "action_id": "a", "text": off(":fire: button")},
                {"type": "static_select", "action_id": "s", "placeholder": off(":fire: select"),
                    "options": []},
                {"type": "overflow", "action_id": "o",
                    "options": [{"value": "v", "text": off(":fire: option")}]},
                {"type": "datepicker", "action_id": "d", "placeholder": off(":fire: date")},
            ]},
        ],
    }))
    .unwrap();
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.event(Event::Message {
        channel: "C1".into(),
        message,
    });
    let v = r.until(|v| !v.ephemerals.is_empty()).await;
    let blocks = &v.ephemerals[0].message.blocks;
    let [
        BlockRow::Header(header),
        BlockRow::Section { spans, fields, .. },
        BlockRow::Context(context),
        BlockRow::Image { title, .. },
        BlockRow::Actions(c),
    ] = &blocks[..]
    else {
        panic!("{blocks:?}")
    };
    assert_eq!(words(header), ":fire: header");
    assert_eq!(words(spans), ":fire: section");
    assert_eq!(words(&fields[0]), ":fire: field");
    let ContextItem::Text(context) = &context[0] else {
        panic!("{context:?}")
    };
    assert_eq!(words(context), ":fire: context");
    assert_eq!(words(title.as_ref().unwrap()), ":fire: image");
    let labels = [0, 1, 3].map(|i| c[i].control.label.as_str());
    assert_eq!(labels, [":fire: button", ":fire: select", ":fire: date"]);
    assert_eq!(c[2].control.groups[0].options[0].name, ":fire: option");
}
