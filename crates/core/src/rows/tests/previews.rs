//! What a row still draws with link previews or file previews switched off.

use super::*;
use crate::{AttachmentKind, FileLook};
use slack_store::{AttachmentRecord, FileRecord, ThumbRecord};

#[test]
fn only_link_previews_go_when_they_are_off() {
    let link = Some("https://example.com/a".to_string());
    let card = |a: AttachmentRecord| AttachmentRecord {
        text: Some("words".into()),
        ..a
    };
    let attachments = vec![
        card(AttachmentRecord {
            from_url: link.clone(),
            ..Default::default()
        }),
        // An app's unfurl of its own link.
        card(AttachmentRecord {
            from_url: link.clone(),
            service_name: Some("Tracker".into()),
            ..Default::default()
        }),
        card(AttachmentRecord::default()),
        card(AttachmentRecord {
            from_url: link.clone(),
            is_share: true,
            ..Default::default()
        }),
        card(AttachmentRecord {
            from_url: link,
            is_msg_unfurl: true,
            ..Default::default()
        }),
    ];
    let row = row_of(MessageRecord {
        attachments,
        ..rec(1, "U1", "see https://example.com/a")
    });
    use AttachmentKind::{Bot, Forward, Unfurl};
    let drawn = |on| {
        let kept = row.attachments.iter().filter(|a| a.drawn(on));
        kept.map(|a| a.kind).collect::<Vec<_>>()
    };
    assert_eq!(drawn(true), [Unfurl, Unfurl, Bot, Forward, Forward]);
    assert_eq!(drawn(false), [Bot, Forward, Forward]);
    assert!(!row.spans.is_empty(), "the text stays");
}

#[test]
fn every_kind_of_file_is_a_card_with_file_previews_off_but_sound() {
    let file = |id: &str, mime: &str, more: fn(&mut FileRecord)| {
        let mut f = FileRecord {
            id: id.into(),
            name: Some(id.into()),
            mimetype: Some(mime.into()),
            size: Some(100),
            ..Default::default()
        };
        more(&mut f);
        f
    };
    let thumb = |f: &mut FileRecord| {
        f.thumbs = vec![ThumbRecord {
            w: Some(100),
            h: Some(100),
            url: "https://files.slack.com/t.png".into(),
            size: 360,
        }];
        (f.original_w, f.original_h) = (Some(100), Some(50));
    };
    let files = vec![
        file("image", "image/png", thumb),
        file("video", "video/mp4", thumb),
        file("audio", "audio/mp4", |_| {}),
        file("text", "text/plain", |f| f.preview = Some("one".into())),
        file("empty-text", "text/plain", |_| {}),
        file("pdf", "application/pdf", thumb),
    ];
    let row = row_of(MessageRecord {
        files,
        ..rec(1, "U1", "files")
    });
    let looks = |on| {
        let name = |look: FileLook| match look {
            FileLook::Image(_) => "image",
            FileLook::Clip(_) => "clip",
            FileLook::Text(_) => "text",
            FileLook::Card => "card",
        };
        row.files
            .iter()
            .map(|f| name(f.look(on)))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        looks(true),
        ["image", "clip", "clip", "text", "card", "card"]
    );
    assert_eq!(
        looks(false),
        ["card", "card", "clip", "card", "card", "card"]
    );
}

/// A link image with no reported size gets a box that is not its shape: it is drawn whole there.
#[test]
fn an_image_of_unknown_size_is_drawn_whole() {
    let image = |w, h| {
        let row = row_of(MessageRecord {
            attachments: vec![AttachmentRecord {
                image_url: Some("demo:image-portrait".into()),
                image_width: w,
                image_height: h,
                title: Some("a page".into()),
                ..Default::default()
            }],
            ..rec(1, "U1", "see https://example.com/a")
        });
        row.attachments[0].image.clone().expect("an image").preview
    };
    assert!(image(None, None).draw_whole());
    assert!(image(Some(480), None).draw_whole());
    assert!(!image(Some(480), Some(640)).draw_whole());
    assert!(!image(Some(1200), Some(630)).draw_whole());
}
