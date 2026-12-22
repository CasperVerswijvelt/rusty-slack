//! Link previews, bot attachments and forwarded cards. Headless, on demo data with attachments
//! put on the last rows.

mod support;
use rune::Runtime;
use rusty_slack::ui::State;
use slack_core::{
    AttachmentKind, AttachmentRow, BlockRow, Command, FileRow, ForwardCard, IconLabel,
    ImagePreview, MediaKey, Picture, Span, TextStyle,
};
use std::sync::Arc;
use support::{channel, demo_state, has_text, hover, info, launch, settle};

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
        image: Some(ImagePreview {
            key: MediaKey("demo:image-wide".into()),
            display_w: 200,
            display_h: 100,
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
        title: Some("GIF".into()),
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
        title: Some(url.into()),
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
