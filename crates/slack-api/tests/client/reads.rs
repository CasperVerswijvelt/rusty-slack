use slack_api::ConversationKind;
use wiremock::matchers::{body_string_contains, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::support::*;

#[tokio::test]
async fn history_parses_messages_and_next_cursor() {
    let server = MockServer::start().await;
    Mock::given(path("/api/conversations.history"))
        .and(body_string_contains("channel=C0GENERAL"))
        .and(body_string_contains("limit=100"))
        .and(body_string_contains("cursor=abc"))
        .respond_with(ok_json("history.json"))
        .expect(1)
        .mount(&server)
        .await;

    let page = client(&server)
        .conversation_history("C0GENERAL", 100, Some("abc"))
        .await
        .unwrap();
    assert!(page.has_more);
    assert_eq!(
        page.next_cursor.as_deref(),
        Some("bmV4dF90czoxNzAwMDAwMDAw")
    );
    assert_eq!(page.messages.len(), 4);

    let edited = &page.messages[0];
    assert_eq!(edited.ts, "1700000400.000400");
    assert_eq!(edited.user.as_deref(), Some("U0BOB"));
    assert_eq!(edited.text, "Lunch at *noon*?");
    assert!(edited.edited);
    assert_eq!(edited.reply_count, 0);
    assert_eq!(edited.subtype, None);

    let thread = &page.messages[1];
    assert!(!thread.edited);
    assert_eq!(thread.reply_count, 3);
    assert_eq!(thread.thread_ts.as_deref(), Some("1700000300.000300"));

    assert_eq!(page.messages[2].subtype.as_deref(), Some("channel_join"));

    let bot = &page.messages[3];
    assert_eq!(bot.user, None);
    assert_eq!(bot.bot_id.as_deref(), Some("B0DEPLOY"));
    assert_eq!(bot.username.as_deref(), Some("deploybot"));
}

#[tokio::test]
async fn history_without_more_has_no_cursor() {
    let server = MockServer::start().await;
    Mock::given(path("/api/conversations.history"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"messages":[],"has_more":false,"response_metadata":{"next_cursor":""}}"#,
            "application/json",
        ))
        .mount(&server)
        .await;

    let page = client(&server)
        .conversation_history("C0GENERAL", 100, None)
        .await
        .unwrap();
    assert!(!page.has_more);
    assert_eq!(page.next_cursor, None);
    let requests = server.received_requests().await.unwrap();
    let body = String::from_utf8_lossy(&requests[0].body);
    assert!(!body.contains("cursor"), "{body}");
}

#[tokio::test]
async fn user_boot_parses_channels_ims_and_mpims() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ok_json("user_boot.json"))
        .expect(1)
        .mount(&server)
        .await;

    let boot = client(&server).user_boot().await.unwrap();
    assert_eq!(boot.self_user.id, "U0ALICE");
    assert_eq!(boot.self_user.display_name.as_deref(), Some("alice"));
    assert_eq!(boot.team.id, "T0EXAMPLE");
    assert_eq!(boot.team.name, "Example Team");
    assert_eq!(boot.is_open, vec!["D0BOB", "G0TRIO"]);

    let ids: Vec<_> = boot.channels.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["C0GENERAL", "C0RANDOM", "G0SECRET"]);
    let general = &boot.channels[0];
    assert_eq!(general.name, "general");
    assert_eq!(general.kind, ConversationKind::Channel);
    assert!(general.is_member);
    assert!(!general.is_private);
    assert_eq!(general.latest.as_deref(), Some("1700000400.000400"));
    assert!(!boot.channels[1].is_member);
    assert!(boot.channels[2].is_private);

    assert_eq!(boot.ims.len(), 2);
    let bob = &boot.ims[0];
    assert_eq!(bob.id, "D0BOB");
    assert_eq!(bob.kind, ConversationKind::Im);
    assert_eq!(bob.user.as_deref(), Some("U0BOB"));
    assert!(bob.is_member);
    assert_eq!(boot.ims[1].latest, None);

    assert_eq!(boot.mpims.len(), 1);
    let trio = &boot.mpims[0];
    assert_eq!(trio.id, "G0TRIO");
    assert_eq!(trio.kind, ConversationKind::Mpim);
    assert_eq!(trio.members, ["U0ALICE", "U0BOB", "U0CAROL"]);
    assert_eq!(trio.latest, None);
}

#[tokio::test]
async fn counts_parses_unreads_and_mentions() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.counts"))
        .respond_with(ok_json("counts.json"))
        .expect(1)
        .mount(&server)
        .await;

    let counts = client(&server).counts().await.unwrap();
    assert_eq!(counts.channels.len(), 2);
    let general = &counts.channels[0];
    assert_eq!(general.id, "C0GENERAL");
    assert!(general.has_unreads);
    assert_eq!(general.mention_count, 2);
    assert_eq!(general.latest.as_deref(), Some("1700000400.000400"));
    assert_eq!(general.last_read.as_deref(), Some("1700000300.000300"));
    assert!(!counts.channels[1].has_unreads);

    assert_eq!(counts.mpims[0].id, "G0TRIO");
    assert!(counts.mpims[0].has_unreads);
    assert_eq!(counts.ims[0].id, "D0BOB");
    assert_eq!(counts.ims[0].mention_count, 1);
}

/// The layout of a real `client.userBoot` (wee-slack's typings, slack-mcp-server's model):
/// channels carry no `is_member` (the list holds only the user's conversations), group DMs
/// sit in `channels` with `is_mpim`, and each DM carries its own `is_open`.
#[tokio::test]
async fn user_boot_parses_real_shape() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ok_json("user_boot_real.json"))
        .mount(&server)
        .await;

    let boot = client(&server).user_boot().await.unwrap();
    assert_eq!(boot.self_user.id, "U0ME");
    let ids: Vec<_> = boot.channels.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["C0ALPHA", "G0PRIVATE", "C0OLD"]);
    assert!(
        boot.channels.iter().all(|c| c.is_member),
        "absent is_member means member"
    );
    assert!(boot.channels[1].is_private);
    assert!(boot.channels[2].is_archived);
    // `is_general` marks the workspace's general channel, whatever its name.
    let general: Vec<_> = boot.channels.iter().map(|c| c.is_general).collect();
    assert_eq!(general, [Some(true), Some(false), Some(false)]);
    assert_eq!(boot.ims[0].is_general, None);

    let open: Vec<_> = boot.ims.iter().map(|c| c.is_open).collect();
    assert_eq!(open, [Some(true), Some(false), Some(true)]);
    assert_eq!(boot.ims[1].user.as_deref(), Some("U0PEER2"));
    assert_eq!(boot.is_open, ["D0PEER1", "D0SLACKBOT", "G0GROUPDM"]);

    assert_eq!(boot.mpims.len(), 1);
    assert_eq!(boot.mpims[0].kind, ConversationKind::Mpim);
    assert_eq!(boot.mpims[0].members, ["U0ME", "U0PEER1", "U0PEER2"]);
    assert_eq!(boot.channel_sort.as_deref(), Some("recent"));
    assert_eq!(boot.sidebar_behavior.as_deref(), Some("hide_read_channels"));
}

#[tokio::test]
async fn counts_parses_real_shape() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.counts"))
        .respond_with(ok_json("counts_real.json"))
        .mount(&server)
        .await;

    let counts = client(&server).counts().await.unwrap();
    let ids: Vec<_> = counts.all().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        ["C0ALPHA", "G0PRIVATE", "G0GROUPDM", "D0PEER1", "D0PEER2"]
    );
    let peer2 = &counts.ims[1];
    assert!(peer2.has_unreads);
    assert_eq!(peer2.mention_count, 2);
    assert_eq!(peer2.latest.as_deref(), Some("1700000600.000600"));
}

/// A field sent as `null` reads as its default instead of failing the whole reply.
#[tokio::test]
async fn null_fields_read_as_defaults() {
    let server = MockServer::start().await;
    let body = r#"{"ok":true,"self":{"id":"U0ME","name":"me"},"team":{"id":"T0","name":"T"},
        "channels":[{"id":"C0X","name":null,"is_private":null,"members":null,"is_member":null}],
        "ims":[{"id":"D0X","user":null,"is_open":null}],"is_open":null}"#;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(body, "application/json"))
        .mount(&server)
        .await;
    Mock::given(path("/api/client.counts"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"channels":null,"ims":[{"id":"D0X","has_unreads":null,"mention_count":null}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;

    let c = client(&server);
    let boot = c.user_boot().await.unwrap();
    assert_eq!(boot.channels[0].name, "");
    assert!(boot.channels[0].is_member);
    assert_eq!(boot.ims[0].is_open, None);
    assert!(boot.is_open.is_empty());
    let counts = c.counts().await.unwrap();
    assert!(counts.channels.is_empty());
    assert!(!counts.ims[0].has_unreads);
}

/// `threads` is web-only: an odd shape must not fail the counts.
#[tokio::test]
async fn counts_with_odd_threads_shape_still_parses() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.counts"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"channels":[{"id":"C0X","has_unreads":true,"mention_count":1}],
                "threads":{"has_unreads":"yes","mention_count":[1]}}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    let counts = client(&server).counts().await.unwrap();
    assert_eq!(counts.channels[0].id, "C0X");
    assert!(!counts.threads.has_unreads);
    assert_eq!(counts.threads.mention_count, 0);
}

#[tokio::test]
async fn user_info_parses_names() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.info"))
        .and(body_string_contains("user=U0BOB"))
        .respond_with(ok_json("user_info.json"))
        .mount(&server)
        .await;

    let user = client(&server).user_info("U0BOB").await.unwrap();
    assert_eq!(user.id, "U0BOB");
    assert_eq!(user.name, "bob");
    assert_eq!(user.real_name.as_deref(), Some("Bob Example"));
    assert_eq!(user.display_name.as_deref(), Some("bobby"));
    assert!(!user.is_bot);
    assert!(!user.deleted);
}

/// An empty page takes the place of the cached messages, so an unreadable one must not pass
/// for one.
#[tokio::test]
async fn an_unreadable_page_is_an_error_and_an_empty_one_is_not() {
    for (messages, reads) in [
        (r#""messages":[],"#, true),
        (r#""messages":{},"#, true),
        ("", false),
        (r#""messages":null,"#, false),
        (r#""messages":"","#, false),
        (r#""messages":[null,{"text":"no ts"}],"#, false),
    ] {
        let server = MockServer::start().await;
        let body = format!(r#"{{"ok":true,{messages}"has_more":false}}"#);
        Mock::given(wiremock::matchers::any())
            .respond_with(ResponseTemplate::new(200).set_body_raw(body, "application/json"))
            .mount(&server)
            .await;
        let c = client(&server);
        let history = c.conversation_history("C0GENERAL", 100, None).await;
        assert_eq!(history.is_ok(), reads, "history {messages}");
        let replies = c.replies("C0GENERAL", "1700000000.000100", 100, None).await;
        assert_eq!(replies.is_ok(), reads, "replies {messages}");
    }
}
