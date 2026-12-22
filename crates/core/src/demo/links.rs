//! #links (phase 7): one message of each kind of rich content, so the demo shows every one:
//! website, video and code-host unfurls, a bot attachment, a Block Kit bot message, a
//! forwarded message and your own message with a link preview you can hide. Added after
//! `demo::build`, so the pinned main demo (and #firehose's first view) stay as they are. Every
//! image is a generated `demo:` key.

use crate::demo::{Data, MAIN, conv, place};
use chrono::TimeZone;
use slack_api::{Attachment, AttachmentField, Block, BlockImage, BlockText, ContextElement};
use slack_store::{
    AttachmentFieldRecord, AttachmentRecord, BlockImageRecord, BlockRecord, BlockTextRecord,
    ContextElementRecord, ConversationKind, MessageRecord,
};

pub(crate) const LINKS: &str = "CDEMOLNK";
const BOT: &str = "UDEMO16";

fn text(t: &str) -> BlockTextRecord {
    BlockTextRecord {
        text: t.into(),
        mrkdwn: true,
    }
}

fn some(s: &str) -> Option<String> {
    Some(s.to_string())
}

fn field(title: &str, value: &str, short: bool) -> AttachmentFieldRecord {
    AttachmentFieldRecord {
        title: some(title),
        value: some(value),
        short,
    }
}

fn message(i: usize, user: &str, body: &str, end: i64) -> MessageRecord {
    MessageRecord {
        channel: LINKS.into(),
        ts: format!("{}.000100", end - (8 - i as i64) * 420),
        user: Some(user.into()),
        text: body.into(),
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        bot: None,
        thread_ts: None,
        latest_reply: None,
        reactions: Vec::new(),
        files: Vec::new(),
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
    }
}

/// The nine messages, oldest first.
pub(crate) fn links_messages(end: i64) -> Vec<MessageRecord> {
    let blog = "https://example.com/blog/release-2-4";
    let mut out = Vec::new();

    let mut m = message(0, "UDEMO1", &format!("<{blog}>"), end);
    m.attachments = vec![AttachmentRecord {
        id: Some(1),
        service_name: some("Example Blog"),
        service_icon: some("demo:avatar-3"),
        title: some("Release 2.4: faster sync, smaller cache"),
        title_link: some(blog),
        text: some(
            "The new row cache builds each message once, the image loader dedups requests, \
             and the cache folder stays under its cap.",
        ),
        from_url: some(blog),
        original_url: some(blog),
        image_url: some("demo:image-wide"),
        image_width: Some(720),
        image_height: Some(405),
        ..AttachmentRecord::default()
    }];
    out.push(m);

    let video = "https://video.example.com/watch?v=scrollbench";
    let mut m = message(1, "UDEMO2", &format!("<{video}>"), end);
    m.attachments = vec![AttachmentRecord {
        id: Some(1),
        service_name: some("Video Hub"),
        service_icon: some("demo:avatar-4"),
        author_name: some("Rusty Channel"),
        title: some("How the scroll bench works (12:04)"),
        title_link: some(video),
        text: some("A walk through the design bench and what its p95 means."),
        from_url: some(video),
        original_url: some(video),
        thumb_url: some("demo:image-landscape"),
        ..AttachmentRecord::default()
    }];
    out.push(m);

    let pull = "https://code.example.com/rusty-slack/pull/412";
    let mut m = message(2, "UDEMO3", &format!("<{pull}>"), end);
    m.attachments = vec![AttachmentRecord {
        id: Some(1),
        color: some("2da44e"),
        service_name: some("Code Host"),
        service_icon: some("demo:avatar-5"),
        author_name: some("ada"),
        author_icon: some("demo:avatar-1"),
        title: some("#412 Cache the row builds"),
        title_link: some(pull),
        text: some("Rows are built once per message and shared between views."),
        fields: vec![
            field("Status", "Open", true),
            field("Reviewers", "grace, linus", true),
            field("Labels", "performance", true),
        ],
        footer: some("rusty-slack/rusty-slack"),
        footer_icon: some("demo:avatar-5"),
        ts: some("1796000000"),
        from_url: some(pull),
        original_url: some(pull),
        ..AttachmentRecord::default()
    }];
    out.push(m);

    let mut m = message(3, BOT, "", end);
    m.attachments = vec![AttachmentRecord {
        id: Some(1),
        color: some("36a64f"),
        pretext: some("Build *passed* on `main`"),
        title: some("api-gateway #412"),
        title_link: some("https://ci.example.com/builds/412"),
        text: some("All 212 checks are green. Deploy to staging started."),
        fields: vec![
            field("Branch", "main", true),
            field("Duration", "4m 12s", true),
            field("Commit", "`a1b2c3d` Cache the row builds", false),
        ],
        footer: some("CI"),
        footer_icon: some("demo:avatar-6"),
        ts: some("1796000100"),
        ..AttachmentRecord::default()
    }];
    out.push(m);

    let mut m = message(4, BOT, "Deploy finished for api-gateway", end);
    m.bot = Some(slack_store::BotRecord {
        emoji: some(":rocket:"),
        image: None,
    });
    m.blocks = vec![
        BlockRecord::Header {
            text: ":white_check_mark: Deploy finished".into(),
        },
        BlockRecord::Section {
            text: Some(text("*api-gateway* is live in production.")),
            fields: vec![
                text("*Environment*\nproduction"),
                text("*Region*\neu-west"),
                text("*Version*\n2.4.0"),
                text("*Duration*\n3m 40s"),
            ],
            accessory_image: Some(BlockImageRecord {
                url: "demo:image-square".into(),
                alt: some("Service graph"),
            }),
        },
        BlockRecord::Context {
            elements: vec![
                ContextElementRecord::Image {
                    url: "demo:avatar-16".into(),
                    alt: some("Deploy Bot"),
                },
                ContextElementRecord::Text(text("Deployed by <@UDEMO1> at 16:12")),
            ],
        },
        BlockRecord::Divider,
        BlockRecord::Section {
            text: Some(text("Latency stayed flat during the rollout.")),
            fields: vec![],
            accessory_image: None,
        },
        // The button is not drawn (D7).
        BlockRecord::Other,
    ];
    out.push(m);

    let mut m = message(5, "UDEMO4", "", end);
    m.attachments = vec![AttachmentRecord {
        id: Some(1),
        is_share: true,
        is_msg_unfurl: true,
        author_id: some("UDEMO5"),
        author_name: some("Ken Thompson"),
        channel_id: some("CDEMOENG"),
        channel_name: some("engineering"),
        ts: some("1796000000.000100"),
        from_url: some("https://demo.slack.com/archives/CDEMOENG/p1796000000000100"),
        text: some("The cache is disposable: on a schema change we drop it and refetch."),
        footer: some("Posted in #engineering"),
        message_blocks: vec![BlockRecord::Section {
            text: Some(text(
                "The cache is *disposable*: on a schema change we drop it and refetch.",
            )),
            fields: vec![],
            accessory_image: None,
        }],
        ..AttachmentRecord::default()
    }];
    out.push(m);

    // Yours, with a preview the X can remove.
    let mut m = message(
        6,
        MAIN.self_id(),
        &format!("Reading <{blog}> before standup"),
        end,
    );
    m.attachments = vec![AttachmentRecord {
        id: Some(1),
        service_name: some("Example Blog"),
        service_icon: some("demo:avatar-3"),
        title: some("Release 2.4: faster sync, smaller cache"),
        title_link: some(blog),
        text: some("The new row cache builds each message once."),
        from_url: some(blog),
        original_url: some(blog),
        image_url: some("demo:image-landscape"),
        image_width: Some(720),
        image_height: Some(540),
        ..AttachmentRecord::default()
    }];
    out.push(m);

    // Nothing in it can break at a space: long URLs, one long word, code, a long title.
    let mut m = message(7, "UDEMO1", LONG_RUNS, end);
    m.attachments = vec![AttachmentRecord {
        id: Some(1),
        color: some("2da44e"),
        title: some(LONG_TITLE),
        title_link: some("https://ci.example.com/builds/413"),
        text: some("An attachment whose title has no space."),
        ..AttachmentRecord::default()
    }];
    out.push(m);

    // A GIF from a picker: only a title and an animated image, no card.
    let mut m = message(8, "UDEMO2", "", end);
    m.attachments = vec![AttachmentRecord {
        id: Some(1),
        title: some("rolling ball"),
        image_url: some("demo:image-gif"),
        image_width: Some(200),
        image_height: Some(150),
        ..AttachmentRecord::default()
    }];
    out.push(m);
    out
}

/// A message of long unbreakable runs: wraps anywhere, never widens the column (`wrap_overflow`).
pub(crate) const LONG_RUNS: &str = "Builds for the weekend: \
<https://git.example.com/games/weekend-puzzle-game/-/jobs/10000000413/artifacts/file/rust/target/package/weekend-puzzle-game_0.1.0_x64-setup.exe> \
<https://git.example.com/games/weekend-puzzle-game/-/jobs/10000000414/artifacts/file/rust/target/package/weekend-puzzle-game_0.1.0_x86_64.AppImage>\n\
Supercalifragilisticexpialidocious_Supercalifragilisticexpialidocious_Supercalifragilisticexpialidocious_Supercalifragilisticexpialidocious\n\
`cargo_build_--release_--package_rusty-slack_--features_snap_--target-dir_/Users/demo/very/long/target/dir/for/the/demo`\n\
```\ncargo build --release --package rusty-slack --features snap --target-dir /Users/demo/very/long/target/dir/for/the/demo\n```";

const LONG_TITLE: &str = "api-gateway_build_413_artifacts_weekend-puzzle-game_0.1.0_x64-setup_final_release_candidate_two";

/// Adds #links to the main demo.
pub(crate) fn extend(data: &mut Data) {
    let end = chrono::Utc
        .with_ymd_and_hms(2026, 12, 14, 16, 30, 0)
        .unwrap()
        .timestamp()
        - 900 * 60;
    let mut c = conv(LINKS, "links", ConversationKind::Channel);
    c.is_private = false;
    let top = links_messages(end);
    place(&mut c, &top, &[], 0, MAIN.self_id());
    data.messages.extend(top);
    data.convs.push(c);
}

/// The API form of stored attachments, for the demo's history (what Slack would send).
pub(crate) fn api_attachments(list: Vec<AttachmentRecord>) -> Vec<Attachment> {
    list.into_iter()
        .map(|a| Attachment {
            id: a.id,
            fallback: a.fallback,
            pretext: a.pretext,
            title: a.title,
            title_link: a.title_link,
            text: a.text,
            footer: a.footer,
            footer_icon: a.footer_icon,
            ts: a.ts,
            color: a.color,
            from_url: a.from_url,
            original_url: a.original_url,
            service_name: a.service_name,
            service_icon: a.service_icon,
            author_name: a.author_name,
            author_icon: a.author_icon,
            author_link: a.author_link,
            author_id: a.author_id,
            image_url: a.image_url,
            image_width: a.image_width,
            image_height: a.image_height,
            thumb_url: a.thumb_url,
            fields: a
                .fields
                .into_iter()
                .map(|f| AttachmentField {
                    title: f.title,
                    value: f.value,
                    short: f.short,
                })
                .collect(),
            is_share: a.is_share,
            is_msg_unfurl: a.is_msg_unfurl,
            is_reply_unfurl: a.is_reply_unfurl,
            channel_id: a.channel_id,
            channel_name: a.channel_name,
            message_blocks: api_blocks(a.message_blocks),
            blocks: api_blocks(a.blocks),
            ..Attachment::default()
        })
        .collect()
}

fn api_text(t: BlockTextRecord) -> BlockText {
    BlockText {
        text: t.text,
        mrkdwn: t.mrkdwn,
    }
}

pub(crate) fn api_blocks(list: Vec<BlockRecord>) -> Vec<Block> {
    list.into_iter()
        .map(|b| match b {
            BlockRecord::Section {
                text,
                fields,
                accessory_image,
            } => Block::Section {
                text: text.map(api_text),
                fields: fields.into_iter().map(api_text).collect(),
                accessory_image: accessory_image.map(|i| BlockImage {
                    url: i.url,
                    alt: i.alt,
                }),
            },
            BlockRecord::Header { text } => Block::Header { text },
            BlockRecord::Context { elements } => Block::Context {
                elements: elements
                    .into_iter()
                    .map(|e| match e {
                        ContextElementRecord::Image { url, alt } => {
                            ContextElement::Image { url, alt }
                        }
                        ContextElementRecord::Text(t) => ContextElement::Text(api_text(t)),
                    })
                    .collect(),
            },
            BlockRecord::Divider => Block::Divider,
            BlockRecord::Image {
                url,
                alt,
                title,
                width,
                height,
            } => Block::Image {
                url,
                alt,
                title,
                width,
                height,
            },
            BlockRecord::Other => Block::Other,
        })
        .collect()
}
