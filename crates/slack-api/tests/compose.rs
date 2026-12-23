//! Phase 8 composer calls: rich_text blocks sent and parsed, slash commands and user groups.
//! Recorded shapes with fake ids, calls against a local `wiremock` server. No network. The
//! edge API is in `edge.rs`.

mod common;

use common::{client, field, fixture, form, json_field, ok_body, ok_json, requests};
use serde_json::{Value, json};
use slack_api::{
    Block, BroadcastRange, CommandKind, Error, HistoryPage, ListStyle, Message, RichTextBlock,
    RichTextElement, RichTextInline, TextStyle, UserBoot,
};
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn mount(server: &MockServer, api_method: &str, response: ResponseTemplate) {
    Mock::given(path(format!("/api/{api_method}")))
        .respond_with(response)
        .mount(server)
        .await;
}

fn messages() -> Vec<Message> {
    let page: HistoryPage = serde_json::from_str(&fixture("compose_messages.json")).unwrap();
    page.messages
}

fn text(t: &str) -> RichTextInline {
    RichTextInline::Text {
        text: t.into(),
        style: TextStyle::default(),
    }
}

fn hello_block() -> RichTextBlock {
    RichTextBlock {
        block_id: Some("b1".into()),
        elements: vec![RichTextElement::Section {
            elements: vec![
                text("hello "),
                RichTextInline::User {
                    user_id: "U0BOB".into(),
                    style: Default::default(),
                },
            ],
        }],
    }
}

fn hello_json() -> Value {
    json!([{
        "type": "rich_text",
        "block_id": "b1",
        "elements": [{
            "type": "rich_text_section",
            "elements": [
                {"type": "text", "text": "hello "},
                {"type": "user", "user_id": "U0BOB"}
            ]
        }]
    }])
}

// Rich text types.

#[test]
fn rich_text_serialises_styles_only_when_set() {
    let bold = TextStyle {
        bold: true,
        underline: true,
        ..TextStyle::default()
    };
    let block = RichTextBlock {
        block_id: None,
        elements: vec![
            RichTextElement::Section {
                elements: vec![
                    text("plain"),
                    RichTextInline::Text {
                        text: "loud".into(),
                        style: bold,
                    },
                    RichTextInline::Link {
                        url: "https://example.com/".into(),
                        text: None,
                        truncated: false,
                        style: TextStyle::default(),
                    },
                    RichTextInline::Broadcast {
                        range: BroadcastRange::Channel,
                        style: Default::default(),
                    },
                ],
            },
            RichTextElement::List {
                style: ListStyle::Bullet,
                indent: 0,
                offset: 0,
                border: 0,
                elements: vec![RichTextElement::Section {
                    elements: vec![text("one")],
                }],
            },
            RichTextElement::Preformatted {
                elements: vec![text("x = 1")],
                border: 0,
                language: None,
            },
        ],
    };
    assert_eq!(
        serde_json::to_value(&block).unwrap(),
        json!({
            "type": "rich_text",
            "elements": [
                {"type": "rich_text_section", "elements": [
                    {"type": "text", "text": "plain"},
                    {"type": "text", "text": "loud", "style": {"bold": true, "underline": true}},
                    {"type": "link", "url": "https://example.com/"},
                    {"type": "broadcast", "range": "channel"}
                ]},
                {"type": "rich_text_list", "style": "bullet", "indent": 0, "border": 0, "elements": [
                    {"type": "rich_text_section", "elements": [{"type": "text", "text": "one"}]}
                ]},
                {"type": "rich_text_preformatted", "elements": [{"type": "text", "text": "x = 1"}], "border": 0}
            ]
        })
    );
}

#[test]
fn rich_text_unknown_element_round_trips() {
    let raw: Value = serde_json::from_str(&fixture("compose_messages.json")).unwrap();
    let block_json = &raw["messages"][0]["blocks"][0];
    let header_json = &block_json["elements"][4];
    let date_json = &block_json["elements"][0]["elements"][9];

    let block: RichTextBlock = serde_json::from_value(block_json.clone()).unwrap();
    assert_eq!(
        block.elements[4],
        RichTextElement::Other(header_json.clone())
    );
    let RichTextElement::Section { elements } = &block.elements[0] else {
        panic!("section")
    };
    assert_eq!(elements[9], RichTextInline::Other(date_json.clone()));

    // Serialised back unchanged, in place.
    let back = serde_json::to_value(&block).unwrap();
    assert_eq!(&back["elements"][4], header_json);
    assert_eq!(&back["elements"][0]["elements"][9], date_json);

    // A known type with a shape this client cannot read is kept too.
    let odd = json!({"type": "rich_text_list", "style": "checklist", "elements": []});
    let parsed: RichTextElement = serde_json::from_value(odd.clone()).unwrap();
    assert_eq!(parsed, RichTextElement::Other(odd.clone()));
    assert_eq!(serde_json::to_value(&parsed).unwrap(), odd);
}

#[test]
fn emoji_element_has_unicode_or_skin_tone() {
    let to_json = |e: RichTextInline| serde_json::to_value(e).unwrap();
    // A standard emoji: the (toned) unicode, never a skin_tone next to it.
    assert_eq!(
        to_json(RichTextInline::emoji(
            "wave",
            Some("1F44B-1F3FC"),
            Some(3),
            Default::default()
        )),
        json!({"type": "emoji", "name": "wave", "unicode": "1f44b-1f3fc"})
    );
    // Without unicode the tone is sent, 2 to 6 only.
    assert_eq!(
        to_json(RichTextInline::emoji(
            "partyparrot",
            None,
            Some(4),
            Default::default()
        )),
        json!({"type": "emoji", "name": "partyparrot", "skin_tone": 4})
    );
    for out_of_range in [1, 7] {
        assert_eq!(
            to_json(RichTextInline::emoji(
                "partyparrot",
                None,
                Some(out_of_range),
                Default::default()
            )),
            json!({"type": "emoji", "name": "partyparrot"})
        );
    }
    // A custom emoji: the name only.
    assert_eq!(
        to_json(RichTextInline::emoji(
            "shipit",
            None,
            None,
            Default::default()
        )),
        json!({"type": "emoji", "name": "shipit"})
    );

    // Received emoji keep what Slack sent.
    let m = &messages()[0];
    let RichTextElement::Section { elements } = &m.rich_text[0].elements[0] else {
        panic!("section")
    };
    assert_eq!(
        elements[6],
        RichTextInline::Emoji {
            name: "wave".into(),
            unicode: Some("1f44b-1f3fc".into()),
            skin_tone: None,
            style: Default::default()
        }
    );
    assert_eq!(
        elements[7],
        RichTextInline::Emoji {
            name: "partyparrot".into(),
            unicode: None,
            skin_tone: Some(3),
            style: Default::default()
        }
    );
}

#[test]
fn message_keeps_rich_text_blocks() {
    let m = &messages()[0];
    // Other blocks still go to `blocks`; rich_text has its own field.
    assert_eq!(m.blocks, Some(vec![Block::Divider]));
    assert_eq!(m.rich_text.len(), 1);
    let block = &m.rich_text[0];
    assert_eq!(block.block_id.as_deref(), Some("rt1"));
    let RichTextElement::Section { elements } = &block.elements[0] else {
        panic!("section")
    };
    assert_eq!(elements[0], text("Hi "));
    assert_eq!(
        elements[1],
        RichTextInline::User {
            user_id: "U0BOB".into(),
            style: Default::default()
        }
    );
    assert_eq!(
        elements[2],
        RichTextInline::Text {
            text: " bold".into(),
            style: TextStyle {
                bold: true,
                ..TextStyle::default()
            },
        }
    );
    assert_eq!(
        elements[3],
        RichTextInline::Usergroup {
            usergroup_id: "S0DEVS".into(),
            style: Default::default()
        }
    );
    assert_eq!(
        elements[4],
        RichTextInline::Channel {
            channel_id: "C0RANDOM".into(),
            style: Default::default()
        }
    );
    assert_eq!(
        elements[5],
        RichTextInline::Broadcast {
            range: BroadcastRange::Here,
            style: Default::default()
        }
    );
    assert_eq!(
        elements[8],
        RichTextInline::Link {
            url: "https://example.com/".into(),
            text: Some("Example".into()),
            truncated: true,
            style: TextStyle {
                italic: true,
                ..TextStyle::default()
            },
        }
    );
    assert_eq!(
        block.elements[1],
        RichTextElement::List {
            style: ListStyle::Ordered,
            indent: 1,
            offset: 2,
            border: 1,
            elements: vec![RichTextElement::Section {
                elements: vec![text("item")]
            }],
        }
    );
    assert_eq!(
        block.elements[2],
        RichTextElement::Quote {
            elements: vec![RichTextInline::Text {
                text: "quoted".into(),
                style: TextStyle {
                    underline: true,
                    ..TextStyle::default()
                },
            }],
        }
    );
    assert_eq!(
        block.elements[3],
        RichTextElement::Preformatted {
            elements: vec![text("code()")],
            border: 0,
            language: None,
        }
    );
    // A message without blocks has no rich text.
    assert!(messages()[1].rich_text.is_empty());
}

#[test]
fn message_keeps_client_msg_id_and_ephemeral() {
    let m = messages();
    assert_eq!(
        m[0].client_msg_id.as_deref(),
        Some("0f0e0d0c-0000-4000-8000-000000000001")
    );
    assert!(!m[0].is_ephemeral);
    assert!(m[1].is_ephemeral);
    assert_eq!(m[1].client_msg_id, None);
    assert_eq!(m[2].subtype.as_deref(), Some("me_message"));
    assert_eq!(m[3].subtype.as_deref(), Some("channel_topic"));
}

#[test]
fn userboot_reads_enterprise_id() {
    let grid: UserBoot = serde_json::from_str(&fixture("user_boot_enterprise.json")).unwrap();
    assert_eq!(grid.enterprise_id.as_deref(), Some("E0EXAMPLE"));
    assert_eq!(grid.edge_scope_id(), "E0EXAMPLE");

    let plain: UserBoot = serde_json::from_str(&fixture("user_boot.json")).unwrap();
    assert_eq!(plain.enterprise_id, None);
    assert_eq!(plain.edge_scope_id(), "T0EXAMPLE");

    // The enterprise user object of `self` also names it.
    let mut raw: Value = serde_json::from_str(&fixture("user_boot.json")).unwrap();
    raw["self"]["enterprise_user"] = json!({"enterprise_id": "E0SELF", "id": "W0ALICE"});
    let from_self: UserBoot = serde_json::from_value(raw).unwrap();
    assert_eq!(from_self.edge_scope_id(), "E0SELF");
}

// Sending.

#[tokio::test]
async fn post_blocks_sends_blocks_and_client_msg_id_without_text() {
    let server = MockServer::start().await;
    mount(&server, "chat.postMessage", ok_json("post_message.json")).await;
    let c = client(&server);
    let posted = c
        .post_blocks(
            "C0GENERAL",
            &[hello_block()],
            "0f0e0d0c-0000-4000-8000-000000000002",
            Some("1700000300.000300"),
            true,
        )
        .await
        .unwrap();
    assert_eq!(posted.channel, "C0GENERAL");
    assert_eq!(posted.ts, "1700000500.000500");
    assert_eq!(posted.message.ts, "1700000500.000500");

    c.post_blocks("C0GENERAL", &[hello_block()], "id-2", None, true)
        .await
        .unwrap();

    let sent = requests(&server, "chat.postMessage").await;
    let first = &sent[0];
    assert_eq!(field(first, "channel").as_deref(), Some("C0GENERAL"));
    assert_eq!(json_field(first, "blocks"), hello_json());
    assert_eq!(
        field(first, "client_msg_id").as_deref(),
        Some("0f0e0d0c-0000-4000-8000-000000000002")
    );
    assert_eq!(
        field(first, "thread_ts").as_deref(),
        Some("1700000300.000300")
    );
    assert_eq!(field(first, "reply_broadcast").as_deref(), Some("true"));
    assert_eq!(field(first, "text"), None);
    assert_eq!(field(first, "link_names"), None);

    // No thread: neither thread_ts nor reply_broadcast.
    let second = &sent[1];
    assert_eq!(field(second, "thread_ts"), None);
    assert_eq!(field(second, "reply_broadcast"), None);
    assert_eq!(field(second, "text"), None);
}

#[tokio::test]
async fn update_blocks_sends_blocks() {
    let server = MockServer::start().await;
    mount(&server, "chat.update", ok_body(r#"{"ok":true}"#)).await;
    client(&server)
        .update_blocks("C0GENERAL", "1700000100.000100", &[hello_block()])
        .await
        .unwrap();
    let sent = &requests(&server, "chat.update").await[0];
    assert_eq!(field(sent, "channel").as_deref(), Some("C0GENERAL"));
    assert_eq!(field(sent, "ts").as_deref(), Some("1700000100.000100"));
    assert_eq!(json_field(sent, "blocks"), hello_json());
    assert_eq!(field(sent, "text"), None);
}

#[tokio::test]
async fn schedule_blocks_sends_blocks_and_post_at() {
    let server = MockServer::start().await;
    mount(
        &server,
        "chat.scheduleMessage",
        ok_body(
            r#"{"ok":true,"channel":"C0GENERAL","scheduled_message_id":"Q0ONE","post_at":1800000000,
                "message":{"text":"hello <@U0BOB>","type":"delayed_message"}}"#,
        ),
    )
    .await;
    let scheduled = client(&server)
        .schedule_blocks(
            "C0GENERAL",
            1_800_000_000,
            &[hello_block()],
            Some("1700000300.000300"),
        )
        .await
        .unwrap();
    assert_eq!(scheduled.id, "Q0ONE");
    assert_eq!(scheduled.channel, "C0GENERAL");
    assert_eq!(scheduled.post_at, 1_800_000_000);
    assert_eq!(scheduled.text, "hello <@U0BOB>");

    let sent = &requests(&server, "chat.scheduleMessage").await[0];
    assert_eq!(field(sent, "post_at").as_deref(), Some("1800000000"));
    assert_eq!(json_field(sent, "blocks"), hello_json());
    assert_eq!(
        field(sent, "thread_ts").as_deref(),
        Some("1700000300.000300")
    );
    assert_eq!(field(sent, "text"), None);
}

#[tokio::test]
async fn me_message_posts_text() {
    let server = MockServer::start().await;
    mount(
        &server,
        "chat.meMessage",
        ok_body(r#"{"ok":true,"channel":"C0GENERAL","ts":"1700000600.000600"}"#),
    )
    .await;
    let ts = client(&server)
        .me_message("C0GENERAL", "waves")
        .await
        .unwrap();
    assert_eq!(ts, "1700000600.000600");
    let sent = &requests(&server, "chat.meMessage").await[0];
    assert_eq!(
        form(sent),
        vec![
            ("channel".to_owned(), "C0GENERAL".to_owned()),
            ("text".to_owned(), "waves".to_owned()),
        ]
    );
}

// Slash commands.

#[tokio::test]
async fn chat_command_sends_disp_client_token_and_blocks_args() {
    let server = MockServer::start().await;
    mount(
        &server,
        "chat.command",
        ok_body(r#"{"ok":true,"response":"Deploying *api*"}"#),
    )
    .await;
    let c = client(&server);
    let reply = c
        .chat_command(
            "C0GENERAL",
            "/deploy",
            "/Deploy",
            Some(&[hello_block()]),
            Some("1700000300.000300"),
            "0f0e0d0c-0000-4000-8000-000000000003",
        )
        .await
        .unwrap();
    assert_eq!(reply.response.as_deref(), Some("Deploying *api*"));

    let sent = &requests(&server, "chat.command").await[0];
    assert_eq!(field(sent, "channel").as_deref(), Some("C0GENERAL"));
    assert_eq!(field(sent, "command").as_deref(), Some("/deploy"));
    assert_eq!(field(sent, "disp").as_deref(), Some("/Deploy"));
    assert_eq!(
        field(sent, "client_token").as_deref(),
        Some("0f0e0d0c-0000-4000-8000-000000000003")
    );
    assert_eq!(
        field(sent, "thread_ts").as_deref(),
        Some("1700000300.000300")
    );
    assert_eq!(json_field(sent, "blocks"), hello_json());
    assert_eq!(field(sent, "text"), None);

    // An error keeps its code.
    let server = MockServer::start().await;
    mount(
        &server,
        "chat.command",
        common::slack_error("dispatch_failed"),
    )
    .await;
    let err = client(&server)
        .chat_command("C0GENERAL", "/deploy", "/deploy", None, None, "t")
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Slack { ref code } if code == "dispatch_failed"));
}

#[tokio::test]
async fn press_button_sends_the_action_and_its_message() {
    let server = MockServer::start().await;
    mount(&server, "blocks.actions", ok_body(r#"{"ok":true}"#)).await;
    client(&server)
        .press_button(&slack_api::ButtonPress {
            channel: "C0GENERAL".into(),
            ts: "1700000300.000300".into(),
            attachment_id: 1,
            bot_id: "B0GIPHY".into(),
            app_id: Some("A0GIPHY".into()),
            team_id: "T0".into(),
            action: slack_api::ElementValue(r#"{"action_id":"post"}"#.into()),
            client_token: "web-1".into(),
        })
        .await
        .unwrap();
    let sent = form(&requests(&server, "blocks.actions").await[0]);
    let get = |k: &str| sent.iter().find(|(n, _)| n == k).unwrap().1.clone();
    for (k, v) in [
        ("service_id", "B0GIPHY"),
        ("app_id", "A0GIPHY"),
        ("service_team_id", "T0"),
        ("actions", r#"[{"action_id":"post"}]"#),
        ("client_token", "web-1"),
        ("state", r#"{"values":{}}"#),
    ] {
        assert_eq!(get(k), v, "{k}");
    }
    let container: serde_json::Value = serde_json::from_str(&get("container")).unwrap();
    assert_eq!(
        container,
        serde_json::json!({"type": "message_attachment", "message_ts": "1700000300.000300",
            "attachment_id": 1, "channel_id": "C0GENERAL", "is_ephemeral": true})
    );
}

#[tokio::test]
async fn bot_info_reads_name_app_and_icon() {
    let server = MockServer::start().await;
    let body = r#"{"ok":true,"bot":{"id":"B0GIPHY","name":"giphy","app_id":"A0GIPHY",
        "icons":{"image_36":"https://a/36.png","image_72":"https://a/72.png"}}}"#;
    mount(&server, "bots.info", ok_body(body)).await;
    let bot = client(&server).bot_info("B0GIPHY").await.unwrap();
    assert_eq!(
        bot,
        slack_api::Bot {
            name: Some("giphy".into()),
            app_id: Some("A0GIPHY".into()),
            image: Some("https://a/72.png".into()),
        }
    );
}

/// A press of these must ask first, or open a page: they are kept, but cannot be pressed.
#[test]
fn buttons_with_confirm_or_url_are_not_pressable() {
    let m: slack_api::Message = serde_json::from_value(serde_json::json!({
        "ts": "1.0", "blocks": [{"type": "actions", "block_id": "b", "elements": [
            {"type": "button", "action_id": "a", "text": {"type": "plain_text", "text": "A"}},
            {"type": "button", "action_id": "b", "text": {"type": "plain_text", "text": "B"},
                "confirm": {}},
            {"type": "button", "action_id": "c", "text": {"type": "plain_text", "text": "C"},
                "url": "https://example.com"},
            {"type": "static_select", "action_id": "d"},
        ]}],
    }))
    .unwrap();
    let Some([slack_api::Block::Actions { elements: list, .. }]) = m.blocks.as_deref() else {
        panic!("{:?}", m.blocks)
    };
    assert_eq!(
        list.iter()
            .map(|e| match e {
                slack_api::Element::Button { text, raw, .. } => (text.text.as_str(), raw.is_some()),
                _ => ("menu", false),
            })
            .collect::<Vec<_>>(),
        [("A", true), ("B", false), ("C", false), ("menu", false)]
    );
}

/// A button's value can be its app's secret: `Debug` never prints it.
#[test]
fn button_debug_hides_its_value() {
    let m: slack_api::Message = serde_json::from_value(serde_json::json!({
        "ts": "1.0", "blocks": [{"type": "actions", "block_id": "b", "elements": [
            {"type": "button", "action_id": "a", "value": "s3cret-value",
                "text": {"type": "plain_text", "text": "A"}},
        ]}],
    }))
    .unwrap();
    let Some([slack_api::Block::Actions { elements: list, .. }]) = m.blocks.as_deref() else {
        panic!("{:?}", m.blocks)
    };
    let slack_api::Element::Button { raw: Some(raw), .. } = &list[0] else {
        panic!("{list:?}")
    };
    let press = slack_api::ButtonPress {
        channel: "C".into(),
        ts: "1.0".into(),
        attachment_id: 1,
        bot_id: "B".into(),
        app_id: None,
        team_id: "T".into(),
        action: raw.clone(),
        client_token: "t".into(),
    };
    assert!(press.action.0.contains("s3cret-value"));
    for shown in [format!("{list:?}"), format!("{press:?}")] {
        assert!(!shown.contains("s3cret-value"), "{shown}");
    }
}

#[tokio::test]
async fn chat_command_blank_args_sends_no_blocks() {
    let server = MockServer::start().await;
    mount(&server, "chat.command", ok_body(r#"{"ok":true}"#)).await;
    let c = client(&server);
    let blank = RichTextBlock {
        block_id: None,
        elements: vec![RichTextElement::Section {
            elements: vec![text("  \n ")],
        }],
    };
    let none = c
        .chat_command("C0GENERAL", "/away", "/away", None, None, "t1")
        .await
        .unwrap();
    assert_eq!(none.response, None);
    c.chat_command("C0GENERAL", "/away", "/away", Some(&[]), None, "t2")
        .await
        .unwrap();
    c.chat_command("C0GENERAL", "/away", "/away", Some(&[blank]), None, "t3")
        .await
        .unwrap();
    let sent = requests(&server, "chat.command").await;
    assert_eq!(sent.len(), 3);
    for r in &sent {
        assert_eq!(field(r, "blocks"), None);
        assert_eq!(field(r, "text"), None);
        assert_eq!(field(r, "thread_ts"), None);
    }
}

#[tokio::test]
async fn app_commands_parses_list() {
    let server = MockServer::start().await;
    mount(&server, "client.appCommands", ok_json("app_commands.json")).await;
    let list = client(&server).app_commands().await.unwrap();
    let names: Vec<&str> = list.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["/deploy", "/legacy", "/remind"]);
    let deploy = &list[0];
    assert_eq!(deploy.desc, "Deploy a service");
    assert_eq!(deploy.usage, "[service]");
    assert_eq!(deploy.kind, CommandKind::App);
    assert_eq!(deploy.app_name.as_deref(), Some("Deployer"));
    assert_eq!(deploy.aliases, ["/ship"]);
    assert_eq!(deploy.canonical_name.as_deref(), Some("/deploy"));
    assert!(!deploy.runnable_in_thread);
    assert_eq!(list[1].kind, CommandKind::Service);
    assert!(list[1].runnable_in_thread, "no flag runs in threads");
    assert_eq!(list[2].kind, CommandKind::Core);
    assert!(list[2].runnable_in_thread);
    assert_eq!(list[2].app_name, None);
    assert!(requests(&server, "commands.list").await.is_empty());
}

/// Real `client.appCommands` items carry no `is_runnable_from_thread`: absent means it runs in
/// threads. An explicit false still refuses (`app_commands_parses_list`).
#[tokio::test]
async fn app_command_without_thread_flag_runs_in_thread() {
    let server = MockServer::start().await;
    let body = r#"{"ok":true,"cache_ts":"1700000000.000000","app_actions":[],"commands":[
        {"name":"/poll","name_normalized":"poll","canonical_name":"/poll","desc":"Make a poll",
         "usage":"[question]","type":"app","app":"A0TEST01","app_name":"Test Polls",
         "icons":{"image_32":"https://example.invalid/32.png"},"is_workspace_agnostic":true,
         "teams":["T0TEST01"]},
        {"name":"/vote","alias_of":"/poll","alias_of_normalized":"poll","type":"app",
         "app":"A0TEST01","app_name":"Test Polls","teams":["T0TEST01"]},
        {"name":"/legacy","desc":"Old hook","usage":"","type":"service",
         "service_name":"Test Hook","teams":["T0TEST01"]}
    ]}"#;
    mount(&server, "client.appCommands", ok_body(body)).await;
    let list = client(&server).app_commands().await.unwrap();
    let names: Vec<&str> = list.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["/legacy", "/poll", "/vote"]);
    assert!(list.iter().all(|c| c.runnable_in_thread));
}

#[tokio::test]
async fn app_commands_falls_back_to_commands_list() {
    let server = MockServer::start().await;
    mount(
        &server,
        "client.appCommands",
        common::slack_error("unknown_method"),
    )
    .await;
    mount(&server, "commands.list", ok_json("commands_list.json")).await;
    let list = client(&server).app_commands().await.unwrap();
    let names: Vec<&str> = list.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["/away", "/shrug"]);
    assert_eq!(list[1].desc, "Append shrug");
    assert_eq!(list[1].kind, CommandKind::Core);

    // Another error is the answer, without a fallback.
    let server = MockServer::start().await;
    mount(
        &server,
        "client.appCommands",
        common::slack_error("internal_error"),
    )
    .await;
    mount(&server, "commands.list", ok_json("commands_list.json")).await;
    let err = client(&server).app_commands().await.unwrap_err();
    assert!(matches!(err, Error::Slack { ref code } if code == "internal_error"));
    assert!(requests(&server, "commands.list").await.is_empty());
}

// User groups.

#[tokio::test]
async fn usergroups_list_parses_handles_and_users() {
    let server = MockServer::start().await;
    mount(&server, "usergroups.list", ok_json("usergroups_list.json")).await;
    let c = client(&server);
    let groups = c.usergroups_list(true).await.unwrap();
    assert_eq!(groups.len(), 2);
    let devs = &groups[0];
    assert_eq!(devs.id, "S0DEVS");
    assert_eq!(devs.handle, "devs");
    assert_eq!(devs.name, "Developers");
    assert_eq!(devs.description, "All developers");
    assert_eq!(devs.user_count, 2);
    assert_eq!(devs.users, ["U0ALICE", "U0BOB"]);
    let admins = &groups[1];
    assert_eq!(admins.user_count, 1);
    assert_eq!(admins.description, "");
    assert!(admins.users.is_empty());

    c.usergroups_list(false).await.unwrap();
    let sent = requests(&server, "usergroups.list").await;
    assert_eq!(field(&sent[0], "include_count").as_deref(), Some("true"));
    assert_eq!(
        field(&sent[0], "include_disabled").as_deref(),
        Some("false")
    );
    assert_eq!(field(&sent[0], "include_users").as_deref(), Some("true"));
    assert_eq!(field(&sent[1], "include_users").as_deref(), Some("false"));
}
