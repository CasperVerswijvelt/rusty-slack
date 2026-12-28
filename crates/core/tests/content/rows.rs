use slack_core::interact::control::{Control, Kind};
use slack_core::*;
use slack_store::{
    AttachmentFieldRecord, AttachmentRecord, BlockImageRecord, BlockRecord, BlockTextRecord,
    BotRecord, ButtonRecord, ContextElementRecord, ControlRecord, ElementOptionRecord,
    ElementRecord, ElementValue, MessageRecord, OverflowRecord, PicksRecord, SelectRecord,
    SelectSourceRecord,
};

struct Names;
impl NameLookup for Names {
    fn user(&self, id: &str) -> Option<String> {
        (id == "U1").then(|| "ann".into())
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
    fn custom_emoji(&self, name: &str) -> Option<CustomTarget> {
        (name == "shipit").then(|| CustomTarget::Image(MediaKey("demo:shipit".into())))
    }
    fn is_bot(&self, id: &str) -> bool {
        id == "B1"
    }
    fn avatar(&self, id: &str) -> Option<String> {
        Some(format!("demo:{id}"))
    }
}

pub(super) fn msg(text: &str) -> MessageRecord {
    MessageRecord {
        root: None,
        channel: "C1".into(),
        ts: "1700000000.000100".into(),
        user: Some("U1".into()),
        text: text.into(),
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        bot_id: None,
        app_id: None,
        bot: None,
        thread_ts: None,
        latest_reply: None,
        reply_users: Vec::new(),
        reactions: vec![],
        files: vec![],
        files_deleted: false,
        attachments: vec![],
        blocks: vec![],
        pinned_to: vec![],
        rich_text: Vec::new(),
    }
}

pub(super) fn row(m: &MessageRecord, me: Option<&str>) -> MessageRow {
    let ctx = RowContext {
        self_id: me,
        ..RowContext::default()
    };
    message_rows(std::slice::from_ref(m), &Names, chrono_tz::UTC, ctx).remove(0)
}

#[test]
fn bot_message_has_its_avatar_and_badge() {
    let sent = |user: Option<&str>, emoji: Option<&str>, image: Option<&str>| {
        let mut m = msg("hi");
        m.user = user.map(str::to_string);
        m.bot = Some(BotRecord {
            emoji: emoji.map(str::to_string),
            image: image.map(str::to_string),
            ..BotRecord::default()
        });
        row(&m, None)
    };
    let r = sent(None, Some(":facepalm:"), Some("demo:img"));
    assert!(r.app);
    assert_eq!(r.avatar_emoji.unwrap().name, "facepalm");
    // An unknown emoji falls back to the image, and no image to the bot user's avatar.
    let r = sent(None, Some(":nope:"), Some("demo:img"));
    assert_eq!(
        (r.avatar_emoji, r.avatar.unwrap().0),
        (None, "demo:img".into())
    );
    let r = sent(Some("B1"), None, None);
    assert_eq!((r.app, r.avatar.unwrap().0), (true, "demo:B1".into()));
    // A person's message sent through an app stays the person's.
    let r = sent(Some("U1"), None, Some("demo:img"));
    assert_eq!((r.app, r.avatar.unwrap().0), (false, "demo:U1".into()));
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
        emoji: true,
    }
}

fn key(r: &AttachmentRow) -> &str {
    &r.image.as_ref().unwrap().preview.key.0
}

fn thumb_key(r: &AttachmentRow) -> &str {
    &r.thumb.as_ref().unwrap().preview.key.0
}

/// The row of `a` without its large image, so its thumbnail shows.
fn thumbed(mut a: AttachmentRecord) -> AttachmentRow {
    a.image_url = None;
    let mut m = msg("x");
    m.attachments = vec![a];
    row(&m, None).attachments.remove(0)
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
    let img = &a.image.as_ref().unwrap().preview;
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
        let p = &r.attachments[i].image.as_ref().unwrap().preview;
        (p.display_w, p.display_h)
    };
    // Slack shows the reported px at 100%, which is 0.8 design units each.
    assert_eq!(size(0), (80, 40));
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
        accessory: None,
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
fn forward_card_reads_each_block_as_its_own_kind_of_text() {
    let plain = |t: &str, emoji| BlockTextRecord {
        text: t.into(),
        mrkdwn: false,
        emoji,
    };
    let section = |text| BlockRecord::Section {
        text: Some(text),
        fields: vec![],
        accessory_image: None,
        accessory: None,
    };
    let mut m = msg("");
    m.attachments = vec![AttachmentRecord {
        is_share: true,
        message_blocks: vec![
            BlockRecord::Header {
                text: plain(":fire: header", false),
            },
            section(plain("*section* :fire:", false)),
            section(mrkdwn("*bold*")),
            section(plain("*raw* :fire:", true)),
        ],
        ..AttachmentRecord::default()
    }];
    let f = row(&m, None).attachments.remove(0).forward.unwrap();
    let drawn: Vec<(&str, bool)> = f
        .spans
        .iter()
        .map(|s| match s {
            Span::Text { text, style } => (text.as_str(), style.bold),
            Span::Emoji(e) => (e.name.as_str(), false),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        drawn,
        [
            (":fire: header", true),
            ("\n", false),
            ("*section* :fire:", false),
            ("\n", false),
            ("bold", true),
            ("\n", false),
            ("*raw* ", false),
            ("fire", false),
        ]
    );
}

#[test]
fn block_kit_section_header_context_divider_image() {
    let mut m = msg("Deploy finished");
    m.blocks = vec![
        BlockRecord::Header {
            text: ":x: Deploy *failed*".into(),
        },
        BlockRecord::Section {
            text: Some(mrkdwn("*api-gateway* is live")),
            fields: vec![mrkdwn("*Env*\nprod"), mrkdwn("*Region*\neu-west")],
            accessory_image: Some(BlockImageRecord {
                url: "https://example.com/logo.png".into(),
                alt: Some("logo".into()),
            }),
            accessory: None,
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
            title: Some(":zap: Latency".into()),
            width: Some(1440),
            height: Some(720),
        },
    ];
    let r = row(&m, None);
    assert_eq!(r.blocks.len(), 5);
    // Plain text: emoji, but no other markup.
    let BlockRow::Header(header) = &r.blocks[0] else {
        panic!("header")
    };
    assert!(matches!(&header[0], Span::Emoji(e) if e.name == "x"));
    assert!(matches!(&header[1], Span::Text { text, .. } if text == " Deploy *failed*"));
    let BlockRow::Section {
        spans,
        fields,
        image,
        ..
    } = &r.blocks[1]
    else {
        panic!("section")
    };
    assert!(!spans.is_empty());
    assert_eq!(fields.len(), 2);
    assert!(image.as_ref().unwrap().key.0.contains("slack-imgs.com"));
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
    assert!(
        matches!(title.as_deref(), Some([Span::Emoji(e), Span::Text { text, .. }])
        if e.name == "zap" && text == " Latency")
    );
    let picture = r.blocks[4].picture().expect("picture");
    assert_eq!(&picture.title, title);
    // Drawn blocks replace the notification text.
    assert!(r.spans.is_empty());
}

#[test]
fn empty_and_unknown_blocks_are_skipped() {
    let mut m = msg("fallback");
    m.blocks = vec![
        BlockRecord::Divider,
        BlockRecord::Other,
        BlockRecord::Section {
            text: None,
            fields: vec![],
            accessory_image: None,
            accessory: None,
        },
    ];
    let r = row(&m, None);
    assert_eq!(r.blocks, vec![BlockRow::Divider]);
}

fn button(text: &str, url: Option<&str>) -> ElementRecord {
    ElementRecord::Button(ButtonRecord {
        info: ControlRecord::default(),
        text: text.into(),
        value: Some(ElementValue("s3cret".into())),
        url: url.map(str::to_string),
        style: Some("danger".into()),
    })
}

fn option(text: &str, url: Option<&str>) -> ElementOptionRecord {
    ElementOptionRecord {
        text: text.into(),
        description: None,
        value: None,
        url: url.map(str::to_string),
        raw: ElementValue("{}".into()),
    }
}

fn overflow(options: Vec<ElementOptionRecord>) -> ElementRecord {
    ElementRecord::Overflow(OverflowRecord {
        info: ControlRecord::default(),
        options,
    })
}

fn select(placeholder: &str, initial: Option<ElementOptionRecord>) -> ElementRecord {
    ElementRecord::Select(Box::new(SelectRecord {
        info: ControlRecord::default(),
        multi: false,
        max_selected: None,
        source: SelectSourceRecord::Static,
        placeholder: Some(placeholder.into()),
        groups: vec![],
        initial: PicksRecord::Options(initial.into_iter().collect()),
    }))
}

fn actions(elements: Vec<ElementRecord>) -> BlockRecord {
    BlockRecord::Actions { elements }
}

/// The controls drawn for `elements`.
fn controls(elements: Vec<ElementRecord>) -> Vec<Control> {
    let mut m = msg("alert");
    m.blocks = vec![actions(elements)];
    match row(&m, None).blocks.remove(0) {
        BlockRow::Actions(c) => c.into_iter().map(|c| *c.control).collect(),
        b => panic!("{b:?}"),
    }
}

fn says(r: &MessageRow, want: &str) -> bool {
    matches!(&r.spans[..], [Span::Text { text, .. }] if text == want)
}

#[test]
fn link_button_carries_its_target() {
    let c = controls(vec![
        button("Runbook", Some("https://example.com/runbook")),
        button("Mail", Some("mailto:ops@example.com")),
        button("Silence", None),
    ]);
    assert_eq!(c[0].label, "Runbook");
    assert_eq!(c[0].kind, Kind::Button);
    assert_eq!(c[0].style, ControlStyle::Danger);
    assert_eq!(c[0].link.as_deref(), Some("https://example.com/runbook"));
    assert_eq!(c[1].link.as_deref(), Some("mailto:ops@example.com"));
    // Nothing is sent, so a button without a link is disabled.
    assert!(c[0].enabled && !c[2].enabled);

    // A section's button, and menus: an overflow opens when one of its options is a link.
    let mut m = msg("alert");
    m.blocks = vec![BlockRecord::Section {
        text: Some(mrkdwn("CPU is high")),
        fields: vec![],
        accessory_image: None,
        accessory: Some(button("Open", Some("https://example.com/a"))),
    }];
    assert!(matches!(&row(&m, None).blocks[0],
        BlockRow::Section { accessory: Some(c), .. } if c.control.enabled));
    let c = controls(vec![
        overflow(vec![
            option("Mute", None),
            option("Dashboard", Some("https://example.com/d")),
        ]),
        overflow(vec![option("Mute", None)]),
        select("Severity", Some(option("High", None))),
        ElementRecord::Unsupported {
            label: "Pick a date".into(),
        },
    ]);
    assert_eq!(c[0].kind, Kind::Overflow);
    let items = &c[0].groups[0].options;
    assert_eq!(items[0].link, None);
    assert_eq!(items[1].link.as_deref(), Some("https://example.com/d"));
    let enabled: Vec<bool> = c.iter().map(|c| c.enabled).collect();
    assert_eq!(enabled, [true, false, false, false]);
    assert_eq!(c[2].shown(), "High");
    assert_eq!(c[3].label, "Pick a date");
}

#[test]
fn emoji_codes_resolve_in_labels_and_plain_text() {
    let c = controls(vec![
        button(":white_check_mark: Approve", None),
        button(":+1::skin-tone-2: at 10:30:00", None),
        // A label is a string: a custom emoji, an image, stays its code.
        button(":shipit: Ship", None),
        select(":eyes: Pick", None),
        select(":eyes: Pick", Some(option(":fire: High", None))),
        overflow(vec![option(":wave: Hi", None)]),
    ]);
    let labels: Vec<String> = c.iter().map(Control::shown).collect();
    assert_eq!(
        labels[..5],
        [
            "\u{2705} Approve",
            "\u{1f44d}\u{1f3fb} at 10:30:00",
            ":shipit: Ship",
            "\u{1f440} Pick",
            "\u{1f525} High",
        ]
    );
    assert_eq!(c[5].groups[0].options[0].name, "\u{1f44b} Hi");

    let mut m = msg("");
    m.blocks = vec![
        BlockRecord::Header {
            text: ":fire: Alert".into(),
        },
        BlockRecord::Section {
            text: Some(BlockTextRecord {
                text: "*raw* :shipit:".into(),
                mrkdwn: false,
                emoji: true,
            }),
            fields: vec![],
            accessory_image: None,
            accessory: None,
        },
    ];
    let r = row(&m, None);
    assert!(
        matches!(&r.blocks[0], BlockRow::Header(h) if matches!(&h[..],
        [Span::Emoji(e), Span::Text { text, .. }]
            if e.unicode.as_deref() == Some("\u{1f525}") && text == " Alert"))
    );
    let BlockRow::Section { spans, .. } = &r.blocks[1] else {
        panic!("section")
    };
    assert!(
        matches!(&spans[..], [Span::Text { text, .. }, Span::Emoji(e)]
        if text == "*raw* " && e.custom.is_some())
    );
}

#[test]
fn unsafe_link_scheme_is_refused() {
    for url in [
        "javascript:alert(1)",
        " java\nscript:alert(1)",
        "file:///etc/passwd",
        "slack://open",
        "httpsx://example.com",
        "example.com/no-scheme",
        "https://",
    ] {
        assert!(!controls(vec![button("x", Some(url))])[0].enabled, "{url}");
    }
    // The scheme is read from the parsed URL, and the parsed URL is what opens.
    let c = controls(vec![button("x", Some(" HTTPS://Example.com/a"))]);
    assert_eq!(c[0].link.as_deref(), Some("https://example.com/a"));
}

#[test]
fn rich_text_with_actions_keeps_the_body() {
    let mut m = msg("Please approve");
    m.rich_text = vec![serde_json::json!({"type": "rich_text", "elements": []})];
    m.blocks = vec![BlockRecord::Divider, actions(vec![button("Approve", None)])];
    let r = row(&m, None);
    assert_eq!(r.blocks.len(), 2);
    assert!(says(&r, "Please approve"));
    // A block with text still replaces it.
    m.blocks.push(BlockRecord::Header {
        text: "Deploy".into(),
    });
    assert!(row(&m, None).spans.is_empty());
}

#[test]
fn message_with_only_actions_shows_fallback_text() {
    let mut m = msg("Approve the deploy?");
    m.blocks = vec![actions(vec![button("Approve", None)])];
    let r = row(&m, None);
    assert_eq!(r.blocks.len(), 1);
    assert!(says(&r, "Approve the deploy?"));
    // An attachment with only buttons and a rule says nothing itself.
    let mut m = msg("");
    m.attachments = vec![AttachmentRecord {
        fallback: Some("Approve build 412".into()),
        blocks: vec![BlockRecord::Divider, actions(vec![button("Approve", None)])],
        ..AttachmentRecord::default()
    }];
    let r = row(&m, None);
    assert_eq!(r.attachments.len(), 1);
    assert!(says(&r, "Approve build 412"));
    // A picture is content: no fallback beside it.
    m.attachments[0].blocks.push(BlockRecord::Image {
        url: "https://example.com/graph.png".into(),
        alt: None,
        title: None,
        width: None,
        height: None,
    });
    assert!(row(&m, None).spans.is_empty());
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
    let small = thumbed(a.clone());
    let mut m = msg("x");
    m.attachments = vec![a];
    let a = &row(&m, None).attachments[0];
    assert_eq!(
        key(a),
        "https://slack-imgs.com/?c=1&o1=ro&url=https%3A%2F%2Fexample.com%2Fhero.png"
    );
    assert_eq!(
        thumb_key(&small),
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
    let small = thumbed(a.clone());
    let mut m = msg("x");
    m.attachments = vec![a];
    let a = &row(&m, None).attachments[0];
    assert_eq!(key(a), "https://files.slack.com/files-pri/T1-F1/pic.png");
    assert_eq!(thumb_key(&small), "https://slack-imgs.com/?c=1&o1=ro&url=x");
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
    let small = thumbed(a.clone());
    let mut m = msg("x");
    m.attachments = vec![a];
    let a = &row(&m, None).attachments[0];
    // Slack's file host goes direct, over https.
    assert_eq!(key(a), "https://files.slack.com/files-pri/T1-F1/pic.png");
    // Other Slack hosts: https, through the proxy.
    assert_eq!(
        thumb_key(&small),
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
    let small = thumbed(a.clone());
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
    assert!(proxied(&small.thumb.map(|p| p.preview.key)));
    assert!(proxied(&a.author.as_ref().unwrap().icon));
    assert!(proxied(&a.footer_icon));
}
