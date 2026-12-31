//! Link previews, bot attachments and forwarded cards. Headless, on demo data with attachments
//! put on the last rows.

use crate::support;
use rune::Runtime;
use rusty_slack::ui::State;
use slack_core::interact::OptionKey;
use slack_core::interact::control::{Control, Kind, OptionGroup, OptionRow};
use slack_core::{
    AttachmentKind, AttachmentRow, BlockRow, Command, ControlRow, ControlStyle, EmojiRef,
    EphemeralRow, FileRow, FoldAll, ForwardCard, IconLabel, ImagePreview, MediaKey, MessageRow,
    Picture, Span, TextStyle,
};
use std::sync::Arc;
use support::{channel, demo_state, has_text, hover, info, launch, settle, wait};

fn card(id: i64, kind: AttachmentKind) -> AttachmentRow {
    AttachmentRow {
        id,
        kind,
        bar_color: None,
        pretext: Vec::new(),
        service: Some(IconLabel {
            icon: None,
            name: "Example Blog".into(),
            link: None,
        }),
        author: None,
        title: Some(("Release 2.4".into(), Some("https://example.com/r".into()))),
        text: Vec::new(),
        text_long: false,
        fields: Vec::new(),
        image: Some(Picture {
            preview: ImagePreview {
                key: MediaKey("demo:image-wide".into()),
                display_w: 200,
                display_h: 100,
            },
            natural: Some((400, 200)),
            title: None,
            link: None,
            alt: None,
        }),
        thumb: None,
        footer: None,
        footer_icon: None,
        time_label: None,
        can_hide: false,
        forward: None,
        blocks: Vec::new(),
        picture: None,
    }
}

fn forward(channel_id: Option<&str>) -> AttachmentRow {
    let mut a = card(3, AttachmentKind::Forward);
    a.title = None;
    a.image = None;
    a.forward = Some(ForwardCard {
        author: "Ken Thompson".into(),
        avatar: None,
        channel_label: "#engineering".into(),
        time_label: "Nov 30th".into(),
        spans: vec![Span::Text {
            text: "The cache is disposable".into(),
            style: TextStyle::default(),
        }],
        blocks: Vec::new(),
        from_thread: false,
        link: Some("https://example.slack.com/archives/C1/p1".into()),
        channel_id: channel_id.map(str::to_string),
        ts: channel_id.map(|_| "1700000000.000100".to_string()),
    });
    a
}

/// The runtime with `rows` put on the last messages (last first); each row's ts is returned.
fn runtime(rows: Vec<Vec<AttachmentRow>>) -> (Runtime<State>, Vec<String>) {
    let mut state = demo_state();
    let mut ts = Vec::new();
    state.edit_view(|v| {
        let n = v.messages.len();
        for (i, a) in rows.into_iter().enumerate() {
            let m = Arc::make_mut(&mut v.messages[n - 1 - i]);
            m.attachments = a;
            ts.push(m.ts.clone());
        }
    });
    let mut rt = launch(state, false);
    settle(&mut rt);
    (rt, ts)
}

#[test]
fn link_unfurl_card_draws_title_and_image() {
    let (rt, ts) = runtime(vec![vec![card(1, AttachmentKind::Unfurl)]]);
    assert!(has_text(&rt, "Release 2.4"), "title");
    assert!(has_text(&rt, "Example Blog"), "service");
    assert!(info(&rt, &format!("title-{}-1", ts[0])).is_some());
    // The image keeps the box core reserved (design units, 1.25 px each), loaded or not.
    let img = info(&rt, &format!("attachment-image-{}-1", ts[0])).expect("image box");
    assert_eq!((img.rect[2].round(), img.rect[3].round()), (250.0, 125.0));
    // The card's left bar is 4 px wide.
    let bar = info(&rt, &format!("bar-{}-1", ts[0])).expect("bar");
    assert_eq!(bar.rect[2].round(), 4.0);
}

#[test]
fn hide_button_only_on_own_unfurl() {
    let mut own = card(1, AttachmentKind::Unfurl);
    own.can_hide = true;
    let other = card(2, AttachmentKind::Unfurl);
    let (mut rt, ts) = runtime(vec![vec![own], vec![other]]);
    let key = |t: &str, id: i64| format!("hide-unfurl-{t}-{id}");
    assert!(info(&rt, &key(&ts[0], 1)).is_some());
    assert!(info(&rt, &key(&ts[1], 2)).is_none());

    hover(&mut rt, &format!("attachment-{}-1", ts[0]));
    settle(&mut rt);
    rt.click(&key(&ts[0], 1));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::HideUnfurl {
            channel: channel(&rt),
            ts: ts[0].clone(),
            attachment_id: 1
        }]
    );
}

/// A title that fills its line, on the first line of your own card: the caret sits in the card's
/// top right corner, the X in its top left one.
#[test]
fn the_caret_of_a_card_stays_clear_of_the_remove_x() {
    let title = "A long title ".repeat(12);
    let mut plain = card(1, AttachmentKind::Unfurl);
    plain.service = None;
    plain.title = Some((title.clone(), None));
    let mut with_block = plain.clone();
    with_block.title = None;
    with_block.image = None;
    with_block.text = Vec::new();
    let mut image = block_image("demo:image-square");
    if let BlockRow::Image { title: t, .. } = &mut image {
        *t = Some(vec![Span::Text {
            text: title,
            style: TextStyle::default(),
        }]);
    }
    with_block.blocks = vec![image];
    for mut a in [plain, with_block] {
        a.can_hide = true;
        let (rt, ts) = runtime(vec![vec![a]]);
        // Sidebar folds are keyed `fold-` too: the card's caret names its message.
        let carets = keys(&rt, "fold-");
        let caret = carets.iter().find(|k| k.contains(&ts[0])).expect("a caret");
        let caret = info(&rt, caret).unwrap().rect;
        let x = info(&rt, &format!("hide-unfurl-{}-1", ts[0])).unwrap().rect;
        let card = info(&rt, &format!("attachment-{}-1", ts[0])).unwrap().rect;
        assert!(
            card[0] + card[2] - caret[0] - caret[2] < 40.0,
            "the title fills its line"
        );
        let apart = caret[0] >= x[0] + x[2] || caret[0] + caret[2] <= x[0];
        assert!(apart, "{caret:?} under {x:?}");
    }
}

#[test]
fn forward_card_view_message_jumps() {
    let (mut rt, ts) = runtime(vec![vec![forward(Some("C1"))], vec![forward(None)]]);
    assert!(has_text(&rt, "Ken Thompson"));
    assert!(has_text(&rt, "Posted in #engineering | Nov 30th |"));
    // Without a known channel the link opens the browser: no command.
    rt.click(&format!("view-message-{}-3", ts[1]));
    assert!(rt.state.sent_commands().is_empty());
    rt.click(&format!("view-message-{}-3", ts[0]));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::JumpToMessage {
            channel: "C1".into(),
            ts: "1700000000.000100".into(),
            thread_ts: None
        }]
    );
}

/// A GIF-picker style attachment: a title and an image at 160 x 120 design units.
fn gif(id: i64) -> AttachmentRow {
    let mut a = card(id, AttachmentKind::Bot);
    a.service = None;
    a.title = None;
    a.image = None;
    a.picture = Some(Picture {
        preview: ImagePreview {
            key: MediaKey("demo:image-wide".into()),
            display_w: 160,
            display_h: 120,
        },
        natural: Some((200, 150)),
        title: Some(vec![Span::Text {
            text: "GIF".into(),
            style: TextStyle::default(),
        }]),
        link: None,
        alt: None,
    });
    a
}

#[test]
fn a_picture_has_no_bar_and_its_caret_folds_the_image_and_back() {
    let (mut rt, ts) = runtime(vec![vec![gif(1)]]);
    let image = format!("preview-pic-{}-a1", ts[0]);
    let caret = format!("fold-pic-{}-a1", ts[0]);
    assert!(has_text(&rt, "GIF"));
    assert!(info(&rt, &format!("bar-{}-1", ts[0])).is_none(), "no bar");
    let img = info(&rt, &image).expect("image");
    assert_eq!((img.rect[2].round(), img.rect[3].round()), (200.0, 150.0));
    assert_eq!(
        info(&rt, &caret).unwrap().label.as_deref(),
        Some("Collapse GIF")
    );

    rt.click(&caret);
    settle(&mut rt);
    assert!(info(&rt, &image).is_none(), "folded");
    assert_eq!(
        info(&rt, &caret).unwrap().label.as_deref(),
        Some("Expand GIF")
    );
    assert!(has_text(&rt, "GIF"), "the title stays");

    rt.click(&caret);
    settle(&mut rt);
    assert!(info(&rt, &image).is_some(), "back");
}

#[test]
fn an_untitled_picture_and_the_images_in_a_card_fold_too() {
    let mut untitled = gif(1);
    untitled.picture.as_mut().unwrap().title = None;
    let mut described = untitled.clone();
    described.picture.as_mut().unwrap().alt = Some("A cat".into());
    let mut bare = card(1, AttachmentKind::Unfurl);
    bare.title = None;
    let mut with_block = card(1, AttachmentKind::Unfurl);
    with_block.image = None;
    with_block.blocks = vec![block_image("demo:image-square")];
    let titled = card(1, AttachmentKind::Unfurl);
    for (a, image, name) in [
        (untitled, "preview-pic-", "Image"),
        (described, "preview-pic-", "A cat"),
        (bare, "attachment-image-", "Image"),
        (with_block, "block-", "demo:image-square"),
        (titled, "attachment-image-", "Release 2.4"),
    ] {
        let (mut rt, _) = runtime(vec![vec![a]]);
        let shown = |rt: &Runtime<State>| {
            let mut found = keys(rt, image);
            found.retain(|k| !image.starts_with("block") || k.ends_with("-image"));
            found.len()
        };
        let caret = keys(&rt, "fold-").pop().expect("a caret");
        assert_eq!(shown(&rt), 1, "{image}");
        let label = info(&rt, &caret).unwrap().label;
        assert_eq!(label, Some(format!("Collapse {name}")));
        rt.click(&caret);
        settle(&mut rt);
        assert_eq!(shown(&rt), 0, "{image} folded");
        rt.click(&caret);
        settle(&mut rt);
        assert_eq!(shown(&rt), 1, "{image} back");
    }
}

#[test]
fn collapse_folds_every_picture_of_its_conversation_until_expand() {
    let (mut rt, ts) = runtime(vec![vec![gif(1)], vec![card(2, AttachmentKind::Unfurl)]]);
    let images = [
        format!("preview-pic-{}-a1", ts[0]),
        format!("attachment-image-{}-2", ts[1]),
    ];
    let shown = |rt: &Runtime<State>| images.each_ref().map(|i| info(rt, i).is_some());
    let fold_all = |rt: &mut Runtime<State>, seq: u64, channel: String, folded: bool| {
        let all = FoldAll {
            seq,
            channel,
            folded,
        };
        let mut v = rt.state.view_state().clone();
        v.fold_all = Some(all);
        rt.state.publish_view(Arc::new(v));
        rt.invalidate();
        settle(rt);
    };
    let here = channel(&rt);
    fold_all(&mut rt, 1, "CDEMOGEN".into(), true);
    assert_eq!(shown(&rt), [true, true], "another conversation's");

    fold_all(&mut rt, 2, here.clone(), true);
    assert_eq!(shown(&rt), [false, false]);
    rt.click(&format!("fold-pic-{}-a1", ts[0]));
    settle(&mut rt);
    assert_eq!(shown(&rt), [true, false], "a caret still opens one");
    fold_all(&mut rt, 3, here.clone(), true);
    assert_eq!(shown(&rt), [false, false], "again folds that one too");
    fold_all(&mut rt, 4, here, false);
    assert_eq!(shown(&rt), [true, true]);
}

#[test]
fn a_picture_title_draws_custom_emoji_and_stays_a_link() {
    // The title's laid-out width, with `:demo-dance:` custom (an image) or unknown (its name).
    let width = |custom: Option<MediaKey>| {
        let mut a = gif(1);
        let p = a.picture.as_mut().unwrap();
        p.title = Some(vec![Span::Emoji(EmojiRef {
            name: "demo-dance".into(),
            unicode: None,
            custom,
        })]);
        p.link = Some("https://example.com/gif".into());
        let (mut rt, ts) = runtime(vec![vec![a]]);
        let title = rt
            .elements()
            .into_iter()
            .find(|e| e.role == "text" && e.text.as_deref() == Some(":demo-dance:"))
            .expect("the title");
        let caret = info(&rt, &format!("fold-pic-{}-a1", ts[0])).expect("caret");
        assert_eq!(caret.label.as_deref(), Some("Collapse :demo-dance:"));
        rt.click(&format!("title-pic-{}-a1", ts[0]));
        assert_eq!(rt.take_url_requests(), ["https://example.com/gif"]);
        title.text_size.expect("text")[0]
    };
    let image = width(Some(MediaKey("demo:emoji-demo-dance".into())));
    let name = width(None);
    assert!(image < name / 2.0, "image {image}, name {name}");
}

#[test]
fn a_picture_opens_the_viewer_which_cannot_download_it() {
    let (mut rt, ts) = runtime(vec![vec![gif(1)]]);
    // Downloads work in general; this picture has no file behind it.
    rt.state.edit_view(|v| v.can_download = true);
    rt.click(&format!("preview-open-pic-{}-a1", ts[0]));
    settle(&mut rt);
    assert_eq!(
        rt.state.viewer_file(),
        Some(format!("pic-{}-a1", ts[0]).as_str())
    );
    let download = info(&rt, "viewer-download").expect("download button");
    assert!(download.disabled, "no file to download");
}

#[test]
fn a_picture_without_a_reported_size_is_drawn_whole_not_dimmed() {
    let mut a = gif(1);
    a.picture.as_mut().unwrap().natural = None;
    let (rt, ts) = runtime(vec![vec![a]]);
    let open = info(&rt, &format!("preview-open-pic-{}-a1", ts[0]));
    assert!(
        open.is_none_or(|e| !e.disabled && e.opacity > 0.99),
        "no dimmed button over the image"
    );
    assert!(info(&rt, &format!("preview-image-pic-{}-a1", ts[0])).is_some());
}

fn block_image(url: &str) -> BlockRow {
    BlockRow::Image {
        preview: ImagePreview {
            key: MediaKey(url.into()),
            display_w: 160,
            display_h: 120,
        },
        natural: Some((200, 150)),
        title: Some(vec![Span::Text {
            text: url.into(),
            style: TextStyle::default(),
        }]),
        alt: None,
    }
}

/// The keys of the elements on screen that start with `prefix`.
fn keys(rt: &Runtime<State>, prefix: &str) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key.filter(|k| k.starts_with(prefix)))
        .collect()
}

#[test]
fn an_image_block_stays_folded_when_blocks_before_it_come_and_go() {
    let mut state = demo_state();
    let ts = state.view_state().messages.last().unwrap().ts.clone();
    state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().unwrap());
        m.blocks = vec![
            block_image("demo:image-wide"),
            block_image("demo:image-square"),
        ];
    });
    let mut rt = launch(state, false);
    settle(&mut rt);
    let open = format!("preview-open-pic-{ts}-");
    assert_eq!(keys(&rt, &open).len(), 2);
    let carets = keys(&rt, &format!("fold-pic-{ts}-"));
    assert_eq!(carets.len(), 2);
    rt.click(&carets[0]);
    settle(&mut rt);
    assert_eq!(keys(&rt, &open).len(), 1, "one folded");
    let left = keys(&rt, &open);

    rt.state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().unwrap());
        m.blocks.insert(0, BlockRow::Divider);
    });
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(keys(&rt, &open), left, "the same image is still folded");
}

fn upload(id: &str) -> FileRow {
    FileRow {
        id: id.into(),
        alt: None,
        name: format!("{id}.png"),
        size_label: String::new(),
        kind_label: "PNG".into(),
        info: "PNG".into(),
        preview: Some(ImagePreview {
            key: MediaKey("demo:image-wide".into()),
            display_w: 160,
            display_h: 120,
        }),
        full: None,
        permalink: None,
        edit_url: None,
        clip: None,
        text: None,
        pdf: false,
        downloadable: true,
        can_delete: false,
    }
}

#[test]
fn uploaded_images_stay_folded_when_another_image_joins() {
    let mut state = demo_state();
    let ts = state.view_state().messages.last().unwrap().ts.clone();
    state.edit_view(|v| Arc::make_mut(v.messages.last_mut().unwrap()).files = vec![upload("F1")]);
    let mut rt = launch(state, false);
    settle(&mut rt);
    let caret = keys(&rt, &format!("fold-file-{ts}-"));
    assert_eq!(caret.len(), 1);
    rt.click(&caret[0]);
    settle(&mut rt);
    assert!(keys(&rt, &format!("preview-{}", "F1")).is_empty(), "folded");

    rt.state.edit_view(|v| {
        Arc::make_mut(v.messages.last_mut().unwrap()).files = vec![upload("F1"), upload("F2")];
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(keys(&rt, "preview-F").is_empty(), "still folded");
    assert!(has_text(&rt, "2 images"));
    assert_eq!(
        info(&rt, &caret[0]).unwrap().label.as_deref(),
        Some("Expand 2 images")
    );
}

#[test]
fn the_senders_link_preview_that_is_only_a_picture_has_the_remove_x_on_it() {
    let mut a = gif(1);
    a.can_hide = true;
    let (mut rt, ts) = runtime(vec![vec![a]]);
    let x = format!("hide-unfurl-{}-1", ts[0]);
    assert!(info(&rt, &format!("bar-{}-1", ts[0])).is_none(), "no card");
    hover(&mut rt, &format!("preview-pic-{}-a1", ts[0]));
    settle(&mut rt);
    rt.click(&x);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::HideUnfurl {
            channel: channel(&rt),
            ts: ts[0].clone(),
            attachment_id: 1
        }]
    );
}

fn full(kind: Kind) -> Box<Control> {
    Box::new(Control {
        id: None,
        stamp: None,
        kind,
        style: ControlStyle::Default,
        label: String::new(),
        selected: None,
        unsent: false,
        groups: vec![],
        confirm: None,
        link: None,
        busy: false,
        enabled: false,
    })
}

fn button(label: &str, link: Option<&str>) -> ControlRow {
    let mut control = full(Kind::Button);
    control.label = label.into();
    control.link = link.map(str::to_string);
    control.enabled = link.is_some();
    ControlRow {
        press: None,
        control,
    }
}

#[test]
fn link_button_opens_and_a_disabled_one_does_nothing() {
    let mut state = demo_state();
    let mut ts = String::new();
    state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().unwrap());
        m.blocks = vec![BlockRow::Actions(vec![
            button("Open runbook", Some("https://example.com/runbook")),
            button("Acknowledge", None),
        ])];
        ts = m.ts.clone();
    });
    let mut rt = launch(state, false);
    settle(&mut rt);
    rt.click(&format!("block-m-{ts}-0-control-1"));
    assert!(rt.take_url_requests().is_empty());
    assert!(rt.state.sent_commands().is_empty());
    rt.click(&format!("block-m-{ts}-0-control-0"));
    assert_eq!(rt.take_url_requests(), ["https://example.com/runbook"]);
    assert!(rt.state.sent_commands().is_empty());
}

fn overflow() -> BlockRow {
    let mut more = full(Kind::Overflow);
    more.enabled = true;
    more.groups = vec![OptionGroup {
        heading: None,
        options: vec![OptionRow {
            key: OptionKey::Own(0),
            name: "Runbook".into(),
            text: vec![Span::Text {
                text: "Runbook".into(),
                style: TextStyle::default(),
            }],
            description: None,
            link: Some("https://example.com/runbook".into()),
            enabled: true,
        }],
    }];
    BlockRow::Actions(vec![ControlRow {
        press: None,
        control: more,
    }])
}

/// Opens #general and its thread, the root changed by `f` in both panes.
fn thread_with(f: impl Fn(&mut MessageRow)) -> (Runtime<State>, String) {
    let mut rt = launch(demo_state(), false);
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    change_root(&mut rt, &root, f);
    (rt, root)
}

/// Publishes message `root` changed by `f`, in the channel and the open thread.
fn change_root(rt: &mut Runtime<State>, root: &str, f: impl Fn(&mut MessageRow)) {
    let mut v = rt.state.view_state().clone();
    let thread = v.open.thread.as_mut().unwrap();
    let rows = v.open.messages.iter_mut().chain(&mut thread.rows);
    for m in rows.filter(|m| m.ts == root) {
        f(Arc::make_mut(m));
    }
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(rt);
}

fn thread_with_overflow() -> (Runtime<State>, String) {
    thread_with(|m| m.blocks = vec![overflow()])
}

#[test]
fn a_card_image_folds_in_both_panes_and_stays_folded() {
    let image_card = |above: bool| {
        let mut a = card(1, AttachmentKind::Unfurl);
        a.image = None;
        a.blocks = vec![block_image("demo:image-square")];
        if above {
            a.blocks.insert(0, BlockRow::Divider);
        }
        a
    };
    let (mut rt, root) = thread_with(|m| m.attachments = vec![image_card(false)]);
    let shown = |rt: &Runtime<State>| {
        let mut images = keys(rt, "block-");
        images.retain(|k| k.ends_with("-image"));
        images.len()
    };
    assert_eq!(shown(&rt), 2);
    rt.click(&format!("fold-block-thread-a-{root}-1-0"));
    settle(&mut rt);
    assert_eq!(shown(&rt), 0, "folded in both");
    change_root(&mut rt, &root, |m| m.attachments = vec![image_card(true)]);
    assert_eq!(shown(&rt), 0, "a block came above it");

    let mut v = rt.state.view_state().clone();
    v.thread = None;
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert!(
        !keys(&rt, "fold-block-thread-").is_empty(),
        "the pane still closes"
    );
    assert_eq!(shown(&rt), 0, "while the thread closes");
}

#[test]
fn a_collapse_answered_while_its_workspace_is_hidden_counts() {
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    support::wait_state(&mut state, "the demo", |s| {
        s.view_state().selected.is_some()
    });
    let (teams, _) = state.workspace_teams();
    let mut first = state.view_state().clone();
    let channel = first.selected.clone().unwrap();
    let last = Arc::make_mut(first.messages.last_mut().unwrap());
    last.attachments = vec![gif(1)];
    first.fold_all = Some(FoldAll {
        seq: 1,
        channel: channel.clone(),
        folded: true,
    });
    state.notification_clicked_in(&teams[1], "CNWLGEN", None);
    state.publish_view_in(&teams[0], Arc::new(first));
    state.notification_clicked_in(&teams[0], &channel, None);
    let mut rt = launch(state, false);
    settle(&mut rt);
    assert!(!keys(&rt, "fold-pic-").is_empty(), "the picture's caret");
    assert!(keys(&rt, "preview-pic-").is_empty(), "folded");
}

#[test]
fn overflow_menu_opens_at_the_clicked_pane_copy() {
    let (mut rt, root) = thread_with_overflow();
    let key = format!("block-thread-m-{root}-0-control-0");
    let at = info(&rt, &key).expect("the thread copy").rect;
    rt.click(&key);
    settle(&mut rt);
    let opt = info(&rt, &format!("{key}-option-0")).expect("the menu");
    assert!(
        (opt.rect[0] - at[0]).abs() < 40.0,
        "menu at x {} for a control at x {}",
        opt.rect[0],
        at[0]
    );
}

#[test]
fn overflow_menu_closes_with_its_message_or_controls() {
    for drop_message in [true, false] {
        let (mut rt, root) = thread_with_overflow();
        rt.click(&format!("block-m-{root}-0-control-0"));
        settle(&mut rt);
        assert!(rt.state.menu_open());
        let mut v = rt.state.view_state().clone();
        if drop_message {
            v.messages.retain(|m| m.ts != root);
        } else {
            for m in v.messages.iter_mut().filter(|m| m.ts == root) {
                Arc::make_mut(m).blocks.clear();
            }
        }
        rt.state.publish_view(Arc::new(v));
        assert!(
            !rt.state.menu_open(),
            "menu left open (message dropped: {drop_message})"
        );
    }
}

/// An app's ephemeral message is not one of the pane's rows, but its menu belongs to it.
#[test]
fn overflow_menu_of_an_ephemeral_stays_until_the_row_goes() {
    let mut rt = launch(demo_state(), false);
    settle(&mut rt);
    let mut v = rt.state.view_state().clone();
    let mut message = (**v.messages.last().unwrap()).clone();
    message.ts = "1900000000.000100".into();
    message.blocks = vec![overflow()];
    v.ephemerals = vec![EphemeralRow {
        id: 1,
        conversation: v.selected.clone().unwrap(),
        thread: None,
        message,
        rev: 0,
        busy: false,
    }];
    rt.state.publish_view(Arc::new(v.clone()));
    rt.invalidate();
    settle(&mut rt);
    rt.click("block-m-1900000000.000100-0-control-0");
    rt.state.publish_view(Arc::new(v.clone()));
    assert!(rt.state.menu_open());
    v.ephemerals.clear();
    rt.state.publish_view(Arc::new(v));
    assert!(!rt.state.menu_open());
}

#[test]
fn a_flat_thumb_is_still_a_target() {
    let mut a = card(1, AttachmentKind::Unfurl);
    let mut thumb = a.image.take().expect("picture");
    // A 300 x 50 logo in the thumbnail's square.
    (thumb.preview.display_w, thumb.preview.display_h) = (64, 10);
    thumb.natural = Some((300, 50));
    a.thumb = Some(thumb);
    let (rt, ts) = runtime(vec![vec![a]]);
    let size = |key: String| {
        let r = info(&rt, &key).unwrap_or_else(|| panic!("no {key}")).rect;
        (r[2], r[3])
    };
    let pic = format!("pic-{}-t1", ts[0]);
    let target = size(format!("preview-open-{pic}"));
    assert!(target.0 >= 24.0 && target.1 >= 24.0, "{target:?}");
    // Drawn at its own size still, in a row as high as the target.
    assert_eq!(size(format!("preview-image-{pic}")), (80.0, 12.5));
    assert!(size(format!("thumb-{}-1", ts[0])).1 >= 24.0);
}
