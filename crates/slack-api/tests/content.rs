//! Content features: attachments, Block Kit, pins, profiles and status, bookmarks, forward,
//! scheduled messages. Parsing from recorded shapes with fake ids, calls against a local
//! `wiremock` server. No network.

mod common;

use common::{client, field, fixture, json_field, ok_body, ok_json, requests, slack_error};
use serde_json::{Value, json};
use slack_api::{Block, BlockText, ContextElement, Element, File, HistoryPage, Message, User};
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn mount(server: &MockServer, api_method: &str, response: ResponseTemplate) {
    Mock::given(path(format!("/api/{api_method}")))
        .respond_with(response)
        .mount(server)
        .await;
}

fn message(ts: &str) -> Message {
    let page: HistoryPage = serde_json::from_str(&fixture("content_messages.json")).unwrap();
    page.messages
        .into_iter()
        .find(|m| m.ts == format!("{ts}.000100"))
        .unwrap_or_else(|| panic!("fixture message {ts}"))
}

// Types.

#[test]
fn message_parses_unfurl_attachment_fields() {
    let m = message("1700000010");
    let attachments = m.attachments.expect("attachments");
    assert_eq!(attachments.len(), 1);
    let a = &attachments[0];
    assert_eq!(a.id, Some(1));
    assert_eq!(a.from_url.as_deref(), Some("https://example.com/post"));
    assert_eq!(a.service_name.as_deref(), Some("Example"));
    assert_eq!(a.title.as_deref(), Some("An example post"));
    assert_eq!(a.title_link.as_deref(), Some("https://example.com/post"));
    assert_eq!(a.pretext.as_deref(), Some("Pre"));
    assert_eq!(a.footer.as_deref(), Some("example.com"));
    assert_eq!(a.ts.as_deref(), Some("1700000000"));
    assert_eq!(a.color.as_deref(), Some("36a64f"));
    assert_eq!(a.image_url.as_deref(), Some("https://example.com/og.png"));
    assert_eq!((a.image_width, a.image_height), (Some(1200), Some(630)));
    assert_eq!(
        a.thumb_url.as_deref(),
        Some("https://example.com/thumb.png")
    );
    assert!(!a.is_app_unfurl);
    assert_eq!(a.fields.len(), 2);
    assert_eq!(a.fields[0].title.as_deref(), Some("Status"));
    assert_eq!(a.fields[0].value.as_deref(), Some("Open"));
    assert!(a.fields[0].short);
    assert!(!a.fields[1].short);
    // The composer's own rich_text block goes to `rich_text`, not `blocks`.
    assert_eq!(m.rich_text.len(), 1);
    assert_eq!(m.blocks, Some(vec![]));
}

#[test]
fn message_parses_forward_card() {
    let m = message("1700000020");
    let a = &m.attachments.unwrap()[0];
    assert!(a.is_share && a.is_msg_unfurl && a.is_reply_unfurl);
    assert_eq!(a.channel_id.as_deref(), Some("C0SOURCE"));
    assert_eq!(a.channel_name.as_deref(), Some("random"));
    assert_eq!(a.author_id.as_deref(), Some("U0ALICE"));
    assert_eq!(a.author_subname.as_deref(), Some("Alice Example"));
    assert_eq!(a.footer.as_deref(), Some("Posted in #random"));
    assert_eq!(
        a.message_blocks,
        vec![Block::Section {
            text: Some(BlockText {
                text: "original *words*".into(),
                mrkdwn: true,
                emoji: true
            }),
            fields: vec![],
            accessory_image: None,
            accessory: None,
        }]
    );
    // A file without an id is left out.
    assert_eq!(a.files.len(), 1);
    assert_eq!(a.files[0].id, "F0ONE");
}

#[test]
fn bad_attachment_does_not_drop_message() {
    let m = message("1700000030");
    assert_eq!(m.text, "still here");
    let attachments = m.attachments.unwrap();
    // The string entry is skipped; wrong types read as missing.
    assert_eq!(attachments.len(), 2);
    assert_eq!(attachments[0].title, None);
    assert_eq!(attachments[0].image_width, None);
    assert_eq!(attachments[0].color, None);
    assert!(attachments[0].fields.is_empty());
    assert_eq!(attachments[0].text.as_deref(), Some("kept text"));
    assert_eq!(attachments[1].id, Some(3));
    assert_eq!(attachments[1].title.as_deref(), Some("Good one"));
}

#[test]
fn message_icons_prefer_the_ones_chosen_for_it() {
    let icons = |extra: serde_json::Value| {
        let mut v = serde_json::json!({
            "ts": "1.000001", "bot_id": "B1",
            "bot_profile": {"icons": {"image_36": "p36", "image_72": "p72"}},
        });
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let i = serde_json::from_value::<slack_api::Message>(v)
            .unwrap()
            .icons;
        (i.emoji, i.image)
    };
    let some = |s: &str| Some(s.to_string());
    assert_eq!(icons(serde_json::json!({})), (None, some("p72")));
    assert_eq!(
        icons(serde_json::json!({"icons": {"emoji": ":x:", "image_48": "own"}})),
        (some(":x:"), some("own"))
    );
}

#[test]
fn message_parses_block_kit_sections() {
    let m = message("1700000040");
    let blocks = m.blocks.unwrap();
    assert_eq!(
        blocks[0],
        Block::Header {
            text: "Deploy finished".into()
        }
    );
    let Block::Section {
        text,
        fields,
        accessory_image,
        ..
    } = &blocks[1]
    else {
        panic!("section")
    };
    assert_eq!(text.as_ref().unwrap().text, "*prod* is live");
    assert!(text.as_ref().unwrap().mrkdwn);
    assert_eq!(fields.len(), 2);
    assert!(fields[0].mrkdwn && !fields[1].mrkdwn);
    let image = accessory_image.as_ref().unwrap();
    assert_eq!(image.url, "https://example.com/a.png");
    assert_eq!(image.alt.as_deref(), Some("logo"));
    let Block::Section {
        accessory_image,
        accessory,
        ..
    } = &blocks[2]
    else {
        panic!("section")
    };
    assert!(accessory_image.is_none());
    assert!(matches!(accessory, Some(Element::Button(b)) if b.text.text == "Open"));
    let Block::Context { elements } = &blocks[3] else {
        panic!("context")
    };
    assert_eq!(elements.len(), 2);
    assert!(matches!(&elements[0], ContextElement::Image { url, .. } if url.ends_with("i.png")));
    assert!(matches!(&elements[1], ContextElement::Text(t) if t.text == "by deploy bot"));
    assert_eq!(blocks[4], Block::Divider);
    assert_eq!(
        blocks[5],
        Block::Image {
            url: "https://example.com/big.png".into(),
            alt: Some("big".into()),
            title: Some("Big picture".into()),
            width: Some(800),
            height: Some(400),
        }
    );
}

/// The labels of an actions block that holds only unsupported elements.
fn unsupported(b: &Block) -> Vec<&str> {
    let Block::Actions { elements, .. } = b else {
        panic!("actions")
    };
    elements
        .iter()
        .map(|e| match e {
            Element::Unsupported { label } => label.text.as_str(),
            e => panic!("{e:?}"),
        })
        .collect()
}

#[test]
fn message_parses_interactive_elements() {
    let m = message("1700000070");
    assert_eq!(m.app_id.as_deref(), Some("A0ALERT"));
    let blocks = m.blocks.unwrap();
    let Block::Actions { elements } = &blocks[0] else {
        panic!("actions")
    };
    let Element::Button(b) = &elements[0] else {
        panic!("button")
    };
    assert_eq!(b.info.block_id.as_deref(), Some("act"));
    assert_eq!(b.info.action_id.as_deref(), Some("ack"));
    assert_eq!(b.value.as_ref().unwrap().0, "s3cret-button");
    assert_eq!(b.style.as_deref(), Some("primary"));
    assert_eq!(b.url, None);
    let confirm = b.info.confirm.as_ref().unwrap();
    assert_eq!(confirm.title.as_deref(), Some("Sure?"));
    assert_eq!(confirm.text.as_ref().unwrap().text, "Pages *stop*.");
    assert_eq!(confirm.deny.as_deref(), Some("No"));
    // A link button works without an action id.
    assert!(matches!(&elements[1], Element::Button(b)
        if b.info.action_id.is_none() && b.url.as_deref() == Some("https://example.com/runbook")));
    let Element::Select(select) = &elements[2] else {
        panic!("select")
    };
    // An unreadable option is skipped.
    let options = select.groups.iter().flat_map(|g| &g.options);
    let texts: Vec<&str> = options.map(|o| o.text.text.as_str()).collect();
    assert_eq!(texts, ["High", "Low"]);
    assert!(matches!(&elements[3], Element::Overflow(o)
        if o.options[0].url.as_deref() == Some("https://example.com/d")));
}

#[test]
fn unknown_element_keeps_a_label() {
    let blocks = message("1700000070").blocks.unwrap();
    let Block::Actions { elements } = &blocks[1] else {
        panic!("actions")
    };
    let labels: Vec<&str> = elements
        .iter()
        .filter_map(|e| match e {
            Element::Unsupported { label } => Some(label.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["Start", "Button", "Team", "Control"]);
    assert_eq!(blocks[2], Block::Other);
}

#[test]
fn debug_never_prints_a_value() {
    let printed = format!("{:?}", message("1700000070"));
    assert!(printed.contains("Acknowledge"));
    assert!(!printed.contains("s3cret"), "{printed}");
}

#[test]
fn unknown_block_is_other() {
    let m = message("1700000040");
    let blocks = m.blocks.unwrap();
    // actions with an unreadable button, an image without a url, junk and a section with a bad text: none is dropped
    // silently from the list, none fails the message.
    assert_eq!(unsupported(&blocks[6]), ["Button"]);
    assert_eq!(blocks[7], Block::Other);
    assert_eq!(blocks[8], Block::Other);
    assert_eq!(blocks.len(), 10);
    let Block::Section { text, .. } = &blocks[9] else {
        panic!("section with an unreadable text stays a section")
    };
    assert!(text.is_none());
}

#[test]
fn message_parses_pinned_to() {
    assert_eq!(message("1700000050").pinned_to, ["C0GENERAL", "C0OTHER"]);
    let plain = message("1700000060");
    assert!(plain.pinned_to.is_empty());
    // Null or absent: nothing known, so a partial update keeps what is cached.
    assert_eq!(plain.attachments, None);
    assert_eq!(plain.blocks, None);
}

#[test]
fn user_parses_status_and_tz() {
    let v: Value = serde_json::from_str(&fixture("user_info_status.json")).unwrap();
    let user: User = serde_json::from_value(v["user"].clone()).unwrap();
    assert_eq!(user.title.as_deref(), Some("Staff Engineer"));
    assert_eq!(user.tz.as_deref(), Some("America/Los_Angeles"));
    assert_eq!(user.tz_offset, Some(-28800));
    assert_eq!(user.status_text.as_deref(), Some("In a meeting"));
    assert_eq!(user.status_emoji.as_deref(), Some(":calendar:"));
    assert_eq!(user.status_expiration, Some(1_700_003_600));
    assert_eq!(
        user.image_192.as_deref(),
        Some("https://avatars.example/cara_192.png")
    );
    // The older fixture has none of it, and an empty status text reads as cleared.
    let v: Value = serde_json::from_str(&fixture("user_info.json")).unwrap();
    let user: User = serde_json::from_value(v["user"].clone()).unwrap();
    assert_eq!(user.title, None);
    assert_eq!(user.tz.as_deref(), Some("Europe/Brussels"));
    assert_eq!(user.tz_offset, None);
    assert_eq!(user.status_text.as_deref(), Some(""));
    assert_eq!(user.status_emoji, None);
}

// Methods.

#[tokio::test]
async fn profile_set_sends_status_json() {
    let server = MockServer::start().await;
    mount(
        &server,
        "users.profile.set",
        ok_body(r#"{"ok":true,"profile":{}}"#),
    )
    .await;
    let c = client(&server);
    c.users_profile_set_status("In a meeting", ":calendar:", 1_700_003_600)
        .await
        .unwrap();
    c.users_profile_set_status("", "", 0).await.unwrap();
    let sent = requests(&server, "users.profile.set").await;
    assert_eq!(
        json_field(&sent[0], "profile"),
        json!({"status_text": "In a meeting", "status_emoji": ":calendar:",
               "status_expiration": 1_700_003_600})
    );
    assert_eq!(
        json_field(&sent[1], "profile"),
        json!({"status_text": "", "status_emoji": "", "status_expiration": 0})
    );
}

#[tokio::test]
async fn prefs_get_reads_emoji_use() {
    let server = MockServer::start().await;
    mount(
        &server,
        "users.prefs.get",
        ok_body(r#"{"ok":true,"prefs":{"emoji_use":"{\"heart\":9,\"+1\":4}","frecency":null}}"#),
    )
    .await;
    let prefs = client(&server)
        .users_prefs_get(&["emoji_use", "frecency"])
        .await
        .unwrap();
    assert_eq!(prefs["emoji_use"], json!("{\"heart\":9,\"+1\":4}"));
    let sent = requests(&server, "users.prefs.get").await;
    assert_eq!(
        field(&sent[0], "prefs").as_deref(),
        Some("emoji_use,frecency")
    );

    // Another shape reads as no prefs.
    let server = MockServer::start().await;
    mount(
        &server,
        "users.prefs.get",
        ok_body(r#"{"ok":true,"prefs":"x"}"#),
    )
    .await;
    assert!(
        client(&server)
            .users_prefs_get(&["emoji_use"])
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn pins_add_treats_already_pinned_as_ok() {
    let server = MockServer::start().await;
    mount(&server, "pins.add", slack_error("already_pinned")).await;
    mount(&server, "pins.remove", slack_error("no_pin")).await;
    let c = client(&server);
    c.pins_add("C0GENERAL", "1700000100.000100").await.unwrap();
    c.pins_remove("C0GENERAL", "1700000100.000100")
        .await
        .unwrap();
    let sent = requests(&server, "pins.add").await;
    assert_eq!(field(&sent[0], "channel").as_deref(), Some("C0GENERAL"));
    assert_eq!(
        field(&sent[0], "timestamp").as_deref(),
        Some("1700000100.000100")
    );

    let server = MockServer::start().await;
    mount(&server, "pins.add", slack_error("too_many_pins")).await;
    let err = client(&server)
        .pins_add("C0GENERAL", "1.000100")
        .await
        .unwrap_err();
    assert!(matches!(err, slack_api::Error::Slack { code } if code == "too_many_pins"));
}

#[tokio::test]
async fn pins_list_parses_message_items() {
    let server = MockServer::start().await;
    mount(&server, "pins.list", ok_json("pins_list.json")).await;
    let items = client(&server).pins_list("C0GENERAL").await.unwrap();
    // Files, file comments and a message item without its message are skipped; order kept.
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].created, Some(1_700_000_200));
    assert_eq!(items[0].created_by.as_deref(), Some("U0BOB"));
    assert_eq!(items[0].message.text, "newest pin");
    assert_eq!(items[0].message.pinned_to, ["C0GENERAL"]);
    assert_eq!(items[1].message.text, "older pin");
    let sent = requests(&server, "pins.list").await;
    assert_eq!(field(&sent[0], "channel").as_deref(), Some("C0GENERAL"));
}

#[tokio::test]
async fn bookmarks_list_sends_both_channel_names() {
    let server = MockServer::start().await;
    mount(&server, "bookmarks.list", ok_json("bookmarks_list.json")).await;
    let list = client(&server).bookmarks_list("C0GENERAL").await.unwrap();
    let sent = requests(&server, "bookmarks.list").await;
    assert_eq!(field(&sent[0], "channel").as_deref(), Some("C0GENERAL"));
    assert_eq!(field(&sent[0], "channel_id").as_deref(), Some("C0GENERAL"));
    assert_eq!(field(&sent[0], "include_folders").as_deref(), Some("true"));
    // Entries without an id are skipped; the rest is in rank order.
    let ids: Vec<_> = list.iter().map(|b| b.id.as_str()).collect();
    assert_eq!(ids, ["Bk0FIRST", "Bk0LATER", "Bk0FOLDER"]);
    assert_eq!(list[0].title, "Board");
    assert_eq!(list[0].link.as_deref(), Some("https://example.com/board"));
    assert_eq!(
        list[0].icon_url.as_deref(),
        Some("https://example.com/icon.png")
    );
    assert_eq!(list[0].emoji, None);
    assert_eq!(list[0].kind, "link");
    assert_eq!(list[1].emoji.as_deref(), Some(":book:"));
    assert_eq!(list[2].link, None);
    assert_eq!(list[2].kind, "local_folder");
}

#[tokio::test]
async fn bookmarks_add_sends_link() {
    let server = MockServer::start().await;
    mount(
        &server,
        "bookmarks.add",
        ok_body(
            r#"{"ok":true,"bookmark":{"id":"Bk0NEW","title":"Spec","link":"https://example.com/spec","type":"link","rank":"z"}}"#,
        ),
    )
    .await;
    let added = client(&server)
        .bookmarks_add(
            "C0GENERAL",
            "Spec",
            "https://example.com/spec",
            Some(":memo:"),
        )
        .await
        .unwrap();
    assert_eq!(added.unwrap().id, "Bk0NEW");
    let sent = requests(&server, "bookmarks.add").await;
    for (k, v) in [
        ("channel", "C0GENERAL"),
        ("channel_id", "C0GENERAL"),
        ("title", "Spec"),
        ("type", "link"),
        ("link", "https://example.com/spec"),
        ("emoji", ":memo:"),
    ] {
        assert_eq!(field(&sent[0], k).as_deref(), Some(v), "{k}");
    }
}

#[tokio::test]
async fn share_message_sends_share_channel() {
    let server = MockServer::start().await;
    mount(
        &server,
        "chat.shareMessage",
        ok_body(r#"{"ok":true,"channel":"C0DEST","ts":"1700000500.000100"}"#),
    )
    .await;
    let ts = client(&server)
        .chat_share_message("C0SOURCE", "1700000010.000100", "C0DEST", "fyi")
        .await
        .unwrap();
    assert_eq!(ts, "1700000500.000100");
    let sent = requests(&server, "chat.shareMessage").await;
    for (k, v) in [
        ("channel", "C0SOURCE"),
        ("timestamp", "1700000010.000100"),
        ("share_channel", "C0DEST"),
        ("text", "fyi"),
    ] {
        assert_eq!(field(&sent[0], k).as_deref(), Some(v), "{k}");
    }
}

#[tokio::test]
async fn delete_attachment_sends_id() {
    let server = MockServer::start().await;
    mount(&server, "chat.deleteAttachment", ok_body(r#"{"ok":true}"#)).await;
    client(&server)
        .chat_delete_attachment("C0GENERAL", "1700000010.000100", 2)
        .await
        .unwrap();
    let sent = requests(&server, "chat.deleteAttachment").await;
    assert_eq!(field(&sent[0], "channel").as_deref(), Some("C0GENERAL"));
    assert_eq!(field(&sent[0], "ts").as_deref(), Some("1700000010.000100"));
    assert_eq!(field(&sent[0], "attachment").as_deref(), Some("2"));
}

#[tokio::test]
async fn schedule_message_sends_post_at() {
    let server = MockServer::start().await;
    mount(
        &server,
        "chat.scheduleMessage",
        ok_body(
            r#"{"ok":true,"channel":"C0GENERAL","scheduled_message_id":"Q0SCHED1","post_at":1800000000,"message":{"text":"later"}}"#,
        ),
    )
    .await;
    let c = client(&server);
    let scheduled = c
        .chat_schedule_message(
            "C0GENERAL",
            1_800_000_000,
            "later",
            Some("1700000010.000100"),
        )
        .await
        .unwrap();
    assert_eq!(scheduled.id, "Q0SCHED1");
    assert_eq!(scheduled.channel, "C0GENERAL");
    assert_eq!(scheduled.post_at, 1_800_000_000);
    assert_eq!(scheduled.text, "later");
    c.chat_schedule_message("C0GENERAL", 1_800_000_000, "later", None)
        .await
        .unwrap();
    let sent = requests(&server, "chat.scheduleMessage").await;
    assert_eq!(field(&sent[0], "post_at").as_deref(), Some("1800000000"));
    assert_eq!(field(&sent[0], "text").as_deref(), Some("later"));
    assert_eq!(
        field(&sent[0], "thread_ts").as_deref(),
        Some("1700000010.000100")
    );
    assert_eq!(field(&sent[1], "thread_ts"), None);
}

#[tokio::test]
async fn scheduled_list_pages() {
    let server = MockServer::start().await;
    mount(
        &server,
        "chat.scheduledMessages.list",
        ok_body(
            r#"{"ok":true,"scheduled_messages":[
                {"id":"Q0A","channel_id":"C0GENERAL","post_at":1800000000,"date_created":1700000000,"text":"one"},
                {"channel_id":"C0GENERAL","post_at":1800000100,"text":"no id"},
                {"id":"Q0B","channel_id":"C0OTHER","post_at":1800000200}],
               "response_metadata":{"next_cursor":"CUR2"}}"#,
        ),
    )
    .await;
    let c = client(&server);
    let (list, next) = c.chat_scheduled_list(None).await.unwrap();
    assert_eq!(next.as_deref(), Some("CUR2"));
    assert_eq!(list.len(), 2);
    assert_eq!((list[0].id.as_str(), list[0].text.as_str()), ("Q0A", "one"));
    assert_eq!(list[1].channel, "C0OTHER");
    assert_eq!(list[1].text, "");
    c.chat_scheduled_list(Some("CUR2")).await.unwrap();
    let sent = requests(&server, "chat.scheduledMessages.list").await;
    assert_eq!(field(&sent[0], "cursor"), None);
    assert_eq!(field(&sent[1], "cursor").as_deref(), Some("CUR2"));

    let server = MockServer::start().await;
    mount(
        &server,
        "chat.scheduledMessages.list",
        ok_body(r#"{"ok":true,"scheduled_messages":[],"response_metadata":{"next_cursor":""}}"#),
    )
    .await;
    let (list, next) = client(&server).chat_scheduled_list(None).await.unwrap();
    assert!(list.is_empty() && next.is_none());
}

#[tokio::test]
async fn delete_scheduled_sends_id() {
    let server = MockServer::start().await;
    mount(
        &server,
        "chat.deleteScheduledMessage",
        ok_body(r#"{"ok":true}"#),
    )
    .await;
    client(&server)
        .chat_delete_scheduled("C0GENERAL", "Q0SCHED1")
        .await
        .unwrap();
    let sent = requests(&server, "chat.deleteScheduledMessage").await;
    assert_eq!(field(&sent[0], "channel").as_deref(), Some("C0GENERAL"));
    assert_eq!(
        field(&sent[0], "scheduled_message_id").as_deref(),
        Some("Q0SCHED1")
    );
}

// Clips.

#[test]
fn every_clip_field_is_optional() {
    let f: File = serde_json::from_value(json!({ "id": "F1" })).unwrap();
    assert_eq!(
        f,
        File {
            id: "F1".into(),
            ..File::default()
        }
    );
    let f: File = serde_json::from_value(json!({
        "id": "F1", "subtype": "slack_video", "mp4": "https://x/a.mp4",
        "mp4_low": "https://x/low.mp4", "aac": "https://x/a.aac", "duration_ms": 12000,
        "audio_wave_samples": [0, 50, 100], "thumb_video": "https://x/a.jpg",
        "thumb_video_w": 640, "thumb_video_h": 360
    }))
    .unwrap();
    assert_eq!(f.subtype.as_deref(), Some("slack_video"));
    assert_eq!(f.mp4.as_deref(), Some("https://x/a.mp4"));
    assert_eq!(f.mp4_low.as_deref(), Some("https://x/low.mp4"));
    assert_eq!(f.aac.as_deref(), Some("https://x/a.aac"));
    assert_eq!(f.duration_ms, Some(12000));
    assert_eq!(f.audio_wave_samples, Some(vec![0, 50, 100]));
    assert_eq!(f.thumb_video.as_deref(), Some("https://x/a.jpg"));
    assert_eq!((f.thumb_video_w, f.thumb_video_h), (Some(640), Some(360)));
}

#[test]
fn odd_clip_field_types_do_not_drop_the_message() {
    for odd in [
        json!(null),
        json!(7.5),
        json!(-1),
        json!({ "a": 1 }),
        json!([1, "x"]),
        json!(true),
    ] {
        let mut file = json!({ "id": "F1", "name": "a.mp4" });
        for key in [
            "subtype",
            "mp4",
            "mp4_low",
            "aac",
            "duration_ms",
            "audio_wave_samples",
            "thumb_video",
            "thumb_video_w",
            "thumb_video_h",
        ] {
            file[key] = odd.clone();
        }
        let m: Message = serde_json::from_value(json!({
            "type": "message", "ts": "1.000100", "text": "hi", "files": [file]
        }))
        .unwrap();
        let want = File {
            id: "F1".into(),
            name: Some("a.mp4".into()),
            ..File::default()
        };
        assert_eq!(m.files, Some(vec![want]), "{odd}");
    }
    let f: File = serde_json::from_value(json!({ "id": "F1", "mp4": "", "aac": 3 })).unwrap();
    assert_eq!((f.mp4, f.aac), (None, None));
}

#[test]
fn text_file_fields_parse_and_odd_ones_read_as_missing() {
    let f: File = serde_json::from_value(json!({
        "id": "F1", "mode": "snippet", "preview": "a\nb", "lines": 9, "lines_more": 7,
        "preview_is_truncated": true, "is_external": false
    }))
    .unwrap();
    assert_eq!(f.mode.as_deref(), Some("snippet"));
    assert_eq!(f.preview.as_deref(), Some("a\nb"));
    assert_eq!((f.lines, f.lines_more), (Some(9), Some(7)));
    assert!(f.preview_is_truncated && !f.is_external);

    let odd: File = serde_json::from_value(json!({
        "id": "F1", "mode": 3, "preview": {}, "lines": "9", "lines_more": -1,
        "preview_is_truncated": "yes", "is_external": null
    }))
    .unwrap();
    let want = File {
        id: "F1".into(),
        ..File::default()
    };
    assert_eq!(odd, want);
}
