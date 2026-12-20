//! Rows of rich message content: unfurls, bot attachments, forwards and Block Kit (phase 7).

use slack_core::*;
use slack_store::{
    AttachmentFieldRecord, AttachmentRecord, BlockImageRecord, BlockRecord, BlockTextRecord,
    ContextElementRecord, MessageRecord,
};

struct Names;
impl NameLookup for Names {
    fn user(&self, id: &str) -> Option<String> {
        (id == "U1").then(|| "ann".into())
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
}

fn msg(text: &str) -> MessageRecord {
    MessageRecord {
        channel: "C1".into(),
        ts: "1700000000.000100".into(),
        user: Some("U1".into()),
        text: text.into(),
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        thread_ts: None,
        latest_reply: None,
        reactions: vec![],
        files: vec![],
        attachments: vec![],
        blocks: vec![],
        pinned_to: vec![],
        rich_text: Vec::new(),
    }
}

fn row(m: &MessageRecord, me: Option<&str>) -> MessageRow {
    let ctx = RowContext {
        self_id: me,
        ..RowContext::default()
    };
    message_rows(std::slice::from_ref(m), &Names, chrono_tz::UTC, ctx).remove(0)
}

fn unfurl() -> AttachmentRecord {
    AttachmentRecord {
        id: Some(1),
        title: Some("Release notes".into()),
        title_link: Some("https://example.com/notes".into()),
        text: Some("What *changed* in 2.4".into()),
        service_name: Some("Example".into()),
        service_icon: Some("https://example.com/favicon.png".into()),
        from_url: Some("https://example.com/notes".into()),
        original_url: Some("https://example.com/notes".into()),
        image_url: Some("https://example.com/hero.png".into()),
        image_width: Some(720),
        image_height: Some(360),
        ..AttachmentRecord::default()
    }
}

fn mrkdwn(t: &str) -> BlockTextRecord {
    BlockTextRecord {
        text: t.into(),
        mrkdwn: true,
    }
}

fn key(r: &AttachmentRow) -> &str {
    &r.image.as_ref().unwrap().key.0
}

#[test]
fn unfurl_attachment_becomes_row() {
    let mut m = msg("https://example.com/notes");
    m.attachments = vec![unfurl()];
    let r = row(&m, Some("U9"));
    assert_eq!(r.attachments.len(), 1);
    let a = &r.attachments[0];
    assert_eq!(a.kind, AttachmentKind::Unfurl);
    assert_eq!(a.id, 1);
    assert_eq!(
        a.title,
        Some((
            "Release notes".to_string(),
            Some("https://example.com/notes".to_string())
        ))
    );
    assert_eq!(a.service.as_ref().unwrap().name, "Example");
    assert!(a.service.as_ref().unwrap().icon.is_some());
    assert!(a.text.iter().any(|s| matches!(
        s,
        Span::Text { text, style } if text == "changed" && style.bold
    )));
    // 720 x 360 fits inside the preview square at half size, never above it.
    let img = a.image.as_ref().unwrap();
    assert_eq!((img.display_w, img.display_h), (288, 144));
    assert!(!a.can_hide, "not your message");
    // The message's own text (the URL) still shows.
    assert!(!r.spans.is_empty());
}

#[test]
fn small_images_are_not_upscaled_and_unsized_get_a_fixed_box() {
    let mut a = unfurl();
    a.image_width = Some(100);
    a.image_height = Some(50);
    let mut b = unfurl();
    b.image_width = None;
    b.image_height = None;
    let mut m = msg("x");
    m.attachments = vec![a, b];
    let r = row(&m, None);
    let size = |i: usize| {
        let p = r.attachments[i].image.as_ref().unwrap();
        (p.display_w, p.display_h)
    };
    assert_eq!(size(0), (100, 50));
    assert_eq!(size(1), (288, 160));
}

#[test]
fn bot_attachment_keeps_colour_and_fields() {
    let mut m = msg("");
    m.attachments = vec![AttachmentRecord {
        id: Some(1),
        color: Some("36a64f".into()),
        pretext: Some("Build *passed*".into()),
        title: Some("api-gateway #412".into()),
        text: Some("All 212 checks green".into()),
        footer: Some("CI".into()),
        fields: vec![
            AttachmentFieldRecord {
                title: Some("Branch".into()),
                value: Some("main".into()),
                short: true,
            },
            AttachmentFieldRecord {
                title: Some("Duration".into()),
                value: Some("4m 12s".into()),
                short: true,
            },
        ],
        ..AttachmentRecord::default()
    }];
    let r = row(&m, Some("U1"));
    let a = &r.attachments[0];
    assert_eq!(a.kind, AttachmentKind::Bot);
    assert_eq!(a.bar_color, Some(Rgb(0x36, 0xa6, 0x4f)));
    assert!(!a.pretext.is_empty());
    assert_eq!(a.fields.len(), 2);
    assert_eq!(a.fields[0].title, "Branch");
    assert!(a.fields[0].short);
    assert_eq!(a.footer.as_deref(), Some("CI"));
    assert!(!a.can_hide, "no from_url: not an unfurl");
    // Named colours.
    m.attachments[0].color = Some("danger".into());
    assert_eq!(
        row(&m, None).attachments[0].bar_color,
        Some(Rgb(0xe0, 0x1e, 0x5a))
    );
}

#[test]
fn message_row_has_date_label() {
    assert_eq!(row(&msg("hi"), None).date_label, "Nov 14th, 2023");
}

#[test]
fn forward_card_uses_message_blocks() {
    let card = |blocks: Vec<BlockRecord>| AttachmentRecord {
        id: Some(1),
        is_share: true,
        is_msg_unfurl: true,
        from_url: Some("https://t.slack.com/archives/C2/p1700000000000100".into()),
        author_name: Some("Grace Hopper".into()),
        author_icon: Some("https://avatars.slack-edge.com/g.png".into()),
        channel_id: Some("C2".into()),
        channel_name: Some("engineering".into()),
        ts: Some("1700000000.000100".into()),
        text: Some("plain fallback text".into()),
        message_blocks: blocks,
        ..AttachmentRecord::default()
    };
    let mut m = msg("");
    m.attachments = vec![card(vec![BlockRecord::Section {
        text: Some(mrkdwn("from the *blocks*")),
        fields: vec![],
        accessory_image: None,
    }])];
    let r = row(&m, Some("U1"));
    let a = &r.attachments[0];
    assert_eq!(a.kind, AttachmentKind::Forward);
    assert!(!a.can_hide, "a forward is not a link preview");
    let f = a.forward.as_ref().unwrap();
    assert_eq!(f.author, "Grace Hopper");
    assert_eq!(f.channel_label, "#engineering");
    assert_eq!(f.time_label, "Nov 14th, 2023");
    assert_eq!(f.channel_id.as_deref(), Some("C2"));
    assert!(f.link.as_deref().unwrap().contains("/archives/C2/"));
    assert!(f.spans.iter().any(|s| matches!(
        s,
        Span::Text { text, style } if text == "blocks" && style.bold
    )));
    assert!(!f.spans.iter().any(|s| matches!(
        s,
        Span::Text { text, .. } if text.contains("plain fallback")
    )));
    // No blocks: the plain text.
    m.attachments = vec![card(vec![])];
    let f = row(&m, None).attachments.remove(0).forward.unwrap();
    assert!(f.spans.iter().any(|s| matches!(
        s,
        Span::Text { text, .. } if text.contains("plain fallback")
    )));
}

#[test]
fn block_kit_section_header_context_divider_image() {
    let mut m = msg("Deploy finished");
    m.blocks = vec![
        BlockRecord::Header {
            text: "Deploy finished".into(),
        },
        BlockRecord::Section {
            text: Some(mrkdwn("*api-gateway* is live")),
            fields: vec![mrkdwn("*Env*\nprod"), mrkdwn("*Region*\neu-west")],
            accessory_image: Some(BlockImageRecord {
                url: "https://example.com/logo.png".into(),
                alt: Some("logo".into()),
            }),
        },
        BlockRecord::Context {
            elements: vec![
                ContextElementRecord::Image {
                    url: "https://example.com/bot.png".into(),
                    alt: None,
                },
                ContextElementRecord::Text(mrkdwn("by deploybot")),
            ],
        },
        BlockRecord::Divider,
        BlockRecord::Image {
            url: "https://example.com/graph.png".into(),
            alt: Some("graph".into()),
            title: Some("Latency".into()),
            width: Some(1440),
            height: Some(720),
        },
    ];
    let r = row(&m, None);
    assert_eq!(r.blocks.len(), 5);
    assert!(matches!(&r.blocks[0], BlockRow::Header(t) if t == "Deploy finished"));
    let BlockRow::Section {
        spans,
        fields,
        image,
    } = &r.blocks[1]
    else {
        panic!("section")
    };
    assert!(!spans.is_empty());
    assert_eq!(fields.len(), 2);
    assert!(image.as_ref().unwrap().0.contains("slack-imgs.com"));
    let BlockRow::Context(items) = &r.blocks[2] else {
        panic!("context")
    };
    assert!(matches!(&items[0], ContextItem::Image { .. }));
    assert!(matches!(&items[1], ContextItem::Text(_)));
    assert!(matches!(&r.blocks[3], BlockRow::Divider));
    let BlockRow::Image { preview, title, .. } = &r.blocks[4] else {
        panic!("image")
    };
    assert_eq!((preview.display_w, preview.display_h), (288, 144));
    assert_eq!(title.as_deref(), Some("Latency"));
    // Drawn blocks replace the notification text.
    assert!(r.spans.is_empty());
}

#[test]
fn actions_block_is_skipped() {
    let mut m = msg("fallback");
    m.blocks = vec![
        BlockRecord::Divider,
        BlockRecord::Other,
        BlockRecord::Section {
            text: None,
            fields: vec![],
            accessory_image: None,
        },
    ];
    let r = row(&m, None);
    assert_eq!(r.blocks, vec![BlockRow::Divider]);
}

#[test]
fn message_with_only_actions_shows_fallback_text() {
    let mut m = msg("Approve the deploy?");
    m.blocks = vec![BlockRecord::Other];
    let r = row(&m, None);
    assert!(r.blocks.is_empty());
    assert!(matches!(&r.spans[0], Span::Text { text, .. } if text == "Approve the deploy?"));
    // No text either: the attachment's fallback.
    let mut m = msg("");
    m.attachments = vec![AttachmentRecord {
        fallback: Some("Build 412 passed".into()),
        ..AttachmentRecord::default()
    }];
    let r = row(&m, None);
    assert!(r.attachments.is_empty());
    assert!(matches!(&r.spans[0], Span::Text { text, .. } if text == "Build 412 passed"));
}

#[test]
fn unfurl_image_goes_through_proxy() {
    let mut a = unfurl();
    a.thumb_url = Some("https://img.example.com/t.jpg?a=1&b=2".into());
    a.author_icon = Some("https://example.com/a.png".into());
    a.author_name = Some("Author".into());
    a.footer = Some("Footer".into());
    a.footer_icon = Some("https://example.com/f.png".into());
    let mut m = msg("x");
    m.attachments = vec![a];
    let a = &row(&m, None).attachments[0];
    assert_eq!(
        key(a),
        "https://slack-imgs.com/?c=1&o1=ro&url=https%3A%2F%2Fexample.com%2Fhero.png"
    );
    assert_eq!(
        a.thumb.as_ref().unwrap().0,
        "https://slack-imgs.com/?c=1&o1=ro&url=https%3A%2F%2Fimg.example.com%2Ft.jpg%3Fa%3D1%26b%3D2"
    );
    for k in [
        &a.service.as_ref().unwrap().icon,
        &a.author.as_ref().unwrap().icon,
        &a.footer_icon,
    ] {
        assert!(
            k.as_ref()
                .unwrap()
                .0
                .starts_with("https://slack-imgs.com/?c=1&o1=ro&url=")
        );
    }
}

#[test]
fn allowlisted_image_is_not_proxied() {
    let mut a = unfurl();
    a.image_url = Some("https://files.slack.com/files-pri/T1-F1/pic.png".into());
    a.thumb_url = Some("https://slack-imgs.com/?c=1&o1=ro&url=x".into());
    a.service_icon = Some("demo:image-wide".into());
    let mut m = msg("x");
    m.attachments = vec![a];
    let a = &row(&m, None).attachments[0];
    assert_eq!(key(a), "https://files.slack.com/files-pri/T1-F1/pic.png");
    assert_eq!(
        a.thumb.as_ref().unwrap().0,
        "https://slack-imgs.com/?c=1&o1=ro&url=x"
    );
    assert_eq!(
        a.service.as_ref().unwrap().icon.as_ref().unwrap().0,
        "demo:image-wide"
    );
}

#[test]
fn http_slack_image_url_upgrades_to_https() {
    let mut a = unfurl();
    a.image_url = Some("http://files.slack.com/files-pri/T1-F1/pic.png".into());
    a.thumb_url = Some("http://A.Slack-Edge.com/t.png".into());
    a.author_name = Some("A".into());
    a.author_icon = Some("http://example.com/a.png".into());
    a.footer = Some("F".into());
    a.footer_icon = Some("http://evilslack.com/f.png".into());
    let mut m = msg("x");
    m.attachments = vec![a];
    let a = &row(&m, None).attachments[0];
    // Slack's file host goes direct, over https.
    assert_eq!(key(a), "https://files.slack.com/files-pri/T1-F1/pic.png");
    // Other Slack hosts: https, through the proxy.
    assert_eq!(
        a.thumb.as_ref().unwrap().0,
        "https://slack-imgs.com/?c=1&o1=ro&url=https%3A%2F%2Fa.slack-edge.com%2Ft.png"
    );
    // Any other http host is proxied as it was given.
    assert_eq!(
        a.author.as_ref().unwrap().icon.as_ref().unwrap().0,
        "https://slack-imgs.com/?c=1&o1=ro&url=http%3A%2F%2Fexample.com%2Fa.png"
    );
    assert_eq!(
        a.footer_icon.as_ref().unwrap().0,
        "https://slack-imgs.com/?c=1&o1=ro&url=http%3A%2F%2Fevilslack.com%2Ff.png"
    );
}

#[test]
fn can_hide_is_set_only_on_your_own_unfurl() {
    let mut m = msg("x");
    m.attachments = vec![unfurl()];
    assert!(row(&m, Some("U1")).attachments[0].can_hide);
    assert!(!row(&m, Some("U2")).attachments[0].can_hide);
    // Hiding goes by Slack's id: without one there is nothing to hide.
    m.attachments[0].id = None;
    assert!(!row(&m, Some("U1")).attachments[0].can_hide);
}

#[test]
fn author_supplied_image_urls_never_reach_the_cookie_hosts_or_local_keys() {
    let mut a = unfurl();
    a.image_url = Some("local:1".into());
    a.thumb_url = Some("https://evil.slack.com/x.png".into());
    a.author_name = Some("A".into());
    a.author_icon = Some("https://files.slack-edge.com/a.png".into());
    a.footer = Some("F".into());
    a.footer_icon = Some("https://example.slack-files.com/f.png".into());
    let mut m = msg("x");
    m.attachments = vec![a];
    let a = &row(&m, None).attachments[0];
    assert!(a.image.is_none(), "a non-http URL gives no image");
    let proxied = |k: &Option<MediaKey>| {
        k.as_ref()
            .unwrap()
            .0
            .starts_with("https://slack-imgs.com/?c=1&o1=ro&url=")
    };
    assert!(proxied(&a.thumb));
    assert!(proxied(&a.author.as_ref().unwrap().icon));
    assert!(proxied(&a.footer_icon));
}

// Commands and realtime: a fake source and a channel-fed gateway, no network.

use slack_api::{
    Attachment, AuthTest, Conversation, ConversationCounts, ConversationKind as ConvKind, Counts,
    Event, GatewayEvent, HistoryPage, Team, ThreadCounts, User, UserBoot,
};
use slack_store::{Store, WorkspaceRecord};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

const ME: &str = "U0";
const TS: &str = "1700000000.000100";
const A_URL: &str = "https://example.com/a";
const B_URL: &str = "https://example.com/b";

#[derive(Default)]
struct Shared {
    /// The message Slack serves: its attachments.
    attachments: Mutex<Vec<Attachment>>,
    /// `(channel, ts, id)` of each `chat_delete_attachment` call.
    deletes: Mutex<Vec<(String, String, i64)>>,
    fail: AtomicBool,
}

struct Fake {
    s: Arc<Shared>,
    realtime: Mutex<Option<Realtime>>,
}

fn api_user(id: &str) -> User {
    User {
        id: id.into(),
        name: id.to_lowercase(),
        ..Default::default()
    }
}

fn api_unfurl(id: i64, url: &str) -> Attachment {
    Attachment {
        id: Some(id),
        title: Some(format!("Title {id}")),
        from_url: Some(url.into()),
        original_url: Some(url.into()),
        ..Default::default()
    }
}

fn api_msg(text: &str, attachments: Option<Vec<Attachment>>) -> slack_api::Message {
    slack_api::Message {
        ts: TS.into(),
        user: Some(ME.into()),
        text: text.into(),
        attachments,
        ..Default::default()
    }
}

fn counts(id: &str) -> ConversationCounts {
    ConversationCounts {
        id: id.into(),
        has_unreads: false,
        mention_count: 0,
        latest: Some(TS.into()),
        last_read: Some(TS.into()),
    }
}

impl SlackSource for Fake {
    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        Ok(AuthTest {
            user_id: ME.into(),
            team_id: "T1".into(),
            team: "Acme".into(),
            url: "https://acme.slack.com/".parse().unwrap(),
            user: None,
        })
    }
    async fn user_boot(&self) -> slack_api::Result<UserBoot> {
        Ok(UserBoot {
            self_user: api_user(ME),
            team: Team {
                id: "T1".into(),
                name: "Acme".into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: vec![Conversation {
                id: "C1".into(),
                name: "general".into(),
                kind: ConvKind::Channel,
                is_private: false,
                is_archived: false,
                is_member: true,
                is_open: Some(true),
                user: None,
                members: vec![],
                latest: None,
                last_read: None,
            }],
            ims: vec![],
            mpims: vec![],
            is_open: vec![],
            muted: Default::default(),
            channel_sort: None,
            enterprise_id: None,
            notify_prefs: Default::default(),
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        Ok(Counts {
            channels: vec![counts("C1")],
            mpims: vec![],
            ims: vec![],
            threads: ThreadCounts::default(),
        })
    }
    async fn conversation_history(
        &self,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        let list = self.s.attachments.lock().unwrap().clone();
        Ok(HistoryPage {
            messages: vec![api_msg("see links", Some(list))],
            has_more: false,
            next_cursor: None,
        })
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        Ok(api_user(id))
    }
    async fn history_range(
        &self,
        channel: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        self.conversation_history(channel, 0, None).await
    }
    async fn replies(
        &self,
        channel: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.conversation_history(channel, 0, None).await
    }
    async fn post_message(
        &self,
        _: &str,
        _: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<slack_api::Message> {
        Err(slack_api::Error::Unsupported)
    }
    async fn update_message(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn delete_message(&self, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn mark(&self, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn add_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn remove_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn search(&self, _: &str, _: u32) -> slack_api::Result<slack_api::SearchPage> {
        Err(slack_api::Error::Unsupported)
    }
    async fn chat_delete_attachment(
        &self,
        channel: &str,
        ts: &str,
        attachment_id: i64,
    ) -> slack_api::Result<()> {
        self.s
            .deletes
            .lock()
            .unwrap()
            .push((channel.into(), ts.into(), attachment_id));
        if self.s.fail.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        Ok(())
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.realtime.lock().unwrap().take()
    }
}

struct Run {
    core: Core,
    n: Arc<Notify>,
    gw: UnboundedSender<GatewayEvent>,
    s: Arc<Shared>,
}

impl Run {
    async fn until(&self, pred: impl Fn(&ViewState) -> bool) -> Arc<ViewState> {
        let wait = async {
            loop {
                let v = self.core.view();
                if pred(&v) {
                    return v;
                }
                self.n.notified().await;
            }
        };
        match tokio::time::timeout(Duration::from_secs(20), wait).await {
            Ok(v) => v,
            Err(_) => panic!("no matching publish; last view: {:?}", self.core.view()),
        }
    }

    async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    fn hide(&self, id: i64) {
        self.core.send(Command::HideUnfurl {
            channel: "C1".into(),
            ts: TS.into(),
            attachment_id: id,
        });
    }

    fn changed(&self, m: slack_api::Message) {
        let e = Event::MessageChanged {
            channel: "C1".into(),
            message: m,
        };
        self.gw.send(GatewayEvent::Event(e)).unwrap();
    }

    fn deletes(&self) -> Vec<(String, String, i64)> {
        self.s.deletes.lock().unwrap().clone()
    }

    /// The open conversation's message: its attachments' (id, title).
    fn shown(v: &ViewState) -> Vec<(i64, Option<String>)> {
        let a = &v.messages[0].attachments;
        a.iter()
            .map(|a| (a.id, a.title.as_ref().map(|t| t.0.clone())))
            .collect()
    }
}

/// A core on a fake serving one message of yours in C1 with `attachments`, opened.
async fn start(attachments: Vec<Attachment>) -> Run {
    start_at(attachments, None).await.0
}

/// As [`start`], on a cache file `tag` names (to read back what was stored).
async fn start_at(attachments: Vec<Attachment>, tag: Option<&str>) -> (Run, std::path::PathBuf) {
    let (tx, rx) = unbounded_channel();
    let s = Arc::new(Shared::default());
    *s.attachments.lock().unwrap() = attachments;
    let f = Fake {
        s: s.clone(),
        realtime: Mutex::new(Some(Realtime::from_channel(rx))),
    };
    let path = std::env::temp_dir().join(format!(
        "rusty-slack-content-{}-{}.sqlite",
        tag.unwrap_or("none"),
        std::process::id()
    ));
    let store = match tag {
        Some(_) => {
            let _ = std::fs::remove_file(&path);
            Store::open(&path).unwrap()
        }
        None => Store::open_in_memory().unwrap(),
    };
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(
        store,
        f,
        chrono_tz::UTC,
        MediaOptions::default(),
        move || notify.notify_one(),
    );
    let run = Run { core, n, gw: tx, s };
    run.until(|v| v.status == Status::Ready).await;
    run.gw.send(GatewayEvent::Connected).unwrap();
    run.settle().await;
    run.core.send(Command::OpenChannel("C1".into()));
    run.until(|v| v.selected.as_deref() == Some("C1") && v.messages.len() == 1)
        .await;
    (run, path)
}

#[tokio::test(start_paused = true)]
async fn hide_unfurl_removes_optimistically_and_reverts_on_error() {
    let r = start(vec![api_unfurl(1, A_URL), api_unfurl(2, B_URL)]).await;
    r.hide(1);
    // Removed at once; the one after it takes its place, as Slack renumbers.
    let v = r.until(|v| v.messages[0].attachments.len() == 1).await;
    assert_eq!(Run::shown(&v), [(1, Some("Title 2".into()))]);
    r.settle().await;
    assert_eq!(r.deletes(), [("C1".into(), TS.into(), 1)]);
    assert!(v.toast.is_none());

    // A refusal puts it back, once, with a toast.
    let r = start(vec![api_unfurl(1, A_URL), api_unfurl(2, B_URL)]).await;
    r.s.fail.store(true, Ordering::SeqCst);
    r.hide(2);
    let v = r
        .until(|v| {
            v.toast
                .as_ref()
                .is_some_and(|t| t.text == "Couldn't remove the preview.")
        })
        .await;
    assert_eq!(
        Run::shown(&v),
        [(1, Some("Title 1".into())), (2, Some("Title 2".into()))]
    );
    r.settle().await;
    assert_eq!(r.deletes().len(), 1, "no retry");
}

#[tokio::test(start_paused = true)]
async fn hide_unfurl_only_offered_on_own_unfurl() {
    // The row side is `can_hide_is_set_only_on_your_own_unfurl`; the command refuses the rest.
    let plain = Attachment {
        id: Some(2),
        title: Some("Bot card".into()),
        ..Default::default()
    };
    let r = start(vec![api_unfurl(1, A_URL), plain]).await;
    r.hide(2);
    r.hide(9);
    r.settle().await;
    assert!(r.deletes().is_empty());
    assert_eq!(r.core.view().messages[0].attachments.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn hide_unfurl_skips_when_id_points_at_another_link() {
    let r = start(vec![api_unfurl(1, A_URL), api_unfurl(2, B_URL)]).await;
    // The message is replaced before the call: id 1 now is another link.
    r.hide(1);
    r.changed(api_msg(
        "see links",
        Some(vec![
            api_unfurl(1, "https://example.com/c"),
            api_unfurl(2, B_URL),
        ]),
    ));
    r.settle().await;
    assert!(r.deletes().is_empty());
    let v = r.core.view();
    assert_eq!(
        Run::shown(&v),
        [(1, Some("Title 1".into())), (2, Some("Title 2".into()))]
    );
}

#[tokio::test(start_paused = true)]
async fn unfurl_in_message_changed_does_not_mark_edited() {
    let r = start(vec![]).await;
    assert!(r.core.view().messages[0].attachments.is_empty());
    // Slack may flag the update as an edit; only attachments changed.
    let mut m = api_msg("see links", Some(vec![api_unfurl(1, A_URL)]));
    m.edited = true;
    r.changed(m);
    let v = r.until(|v| !v.messages[0].attachments.is_empty()).await;
    assert!(!v.messages[0].edited);

    // A real edit is still one, and a later unfurl keeps it.
    let mut m = api_msg("see links, edited", Some(vec![api_unfurl(1, A_URL)]));
    m.edited = true;
    r.changed(m);
    r.until(|v| v.messages[0].edited).await;
    let mut m = api_msg(
        "see links, edited",
        Some(vec![api_unfurl(1, A_URL), api_unfurl(2, B_URL)]),
    );
    m.edited = false;
    r.changed(m);
    let v = r.until(|v| v.messages[0].attachments.len() == 2).await;
    assert!(v.messages[0].edited);
}

#[tokio::test(start_paused = true)]
async fn message_replied_keeps_unfurls() {
    let (r, path) = start_at(vec![api_unfurl(1, A_URL)], Some("replied")).await;
    let mut replied = api_msg("see links", None);
    replied.thread_ts = Some(TS.into());
    replied.reply_count = 2;
    r.changed(replied);
    let v = r.until(|v| v.messages[0].reply_count == 2).await;
    assert_eq!(v.messages[0].attachments.len(), 1);
    r.settle().await;
    let stored = Store::open(&path)
        .unwrap()
        .latest_messages("C1", 10)
        .unwrap();
    assert_eq!(stored[0].attachments.len(), 1);
    drop(r);
    let _ = std::fs::remove_file(&path);
}
