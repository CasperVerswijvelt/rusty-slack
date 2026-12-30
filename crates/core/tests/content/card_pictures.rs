//! The pictures of an attachment's card: which show, what they are called, when they open, and
//! a forwarded message's.

use super::rows::{msg, row};
use slack_core::*;
use slack_store::{AttachmentRecord, BlockRecord, ContextElementRecord};

fn attached(a: AttachmentRecord) -> AttachmentRow {
    let mut m = msg("");
    m.attachments = vec![a];
    row(&m, Some("U9")).attachments.remove(0)
}

fn card() -> AttachmentRecord {
    AttachmentRecord {
        id: Some(1),
        text: Some("words".into()),
        image_url: Some("demo:image-wide".into()),
        image_width: Some(720),
        image_height: Some(405),
        ..AttachmentRecord::default()
    }
}

fn name(p: &Option<Picture>) -> Option<String> {
    p.as_ref()?.title_text()
}

#[test]
fn a_card_picture_is_named_by_title_else_fallback_else_image() {
    let mut a = card();
    assert_eq!(name(&attached(a.clone()).image).as_deref(), Some("Image"));
    a.fallback = Some("A graph".into());
    assert_eq!(name(&attached(a.clone()).image).as_deref(), Some("A graph"));
    a.title = Some("Latency".into());
    assert_eq!(name(&attached(a.clone()).image).as_deref(), Some("Latency"));
    a.image_url = None;
    a.thumb_url = Some("demo:image-square".into());
    assert_eq!(name(&attached(a).thumb).as_deref(), Some("Latency"));
}

#[test]
fn a_thumb_shows_only_without_an_image_and_opens_only_with_a_size() {
    let mut a = card();
    a.thumb_url = Some("demo:image-square".into());
    assert!(attached(a.clone()).thumb.is_none(), "only the large image");
    a.image_url = None;
    let thumb = attached(a.clone()).thumb.expect("thumb");
    assert_eq!(thumb.natural, None);
    assert_eq!((thumb.preview.display_w, thumb.preview.display_h), (64, 64));
    a.thumb_width = Some(150);
    a.thumb_height = Some(75);
    let thumb = attached(a).thumb.expect("thumb");
    assert_eq!(thumb.natural, Some((150, 75)));
    assert_eq!((thumb.preview.display_w, thumb.preview.display_h), (64, 32));
}

#[test]
fn icons_show_only_beside_a_name_or_a_footer() {
    let mut a = card();
    a.author_icon = Some("demo:avatar-1".into());
    a.footer_icon = Some("demo:avatar-2".into());
    a.ts = Some("1796000000".into());
    let r = attached(a.clone());
    assert!(r.author.is_none() && r.footer_icon.is_none());
    a.author_name = Some("Ann".into());
    a.footer = Some("CI".into());
    let r = attached(a);
    assert!(r.author.unwrap().icon.is_some() && r.footer_icon.is_some());
}

fn image_block() -> BlockRecord {
    BlockRecord::Image {
        url: "demo:image-landscape".into(),
        alt: Some("a chart".into()),
        title: None,
        width: Some(400),
        height: Some(300),
    }
}

#[test]
fn a_forwarded_message_keeps_its_image_blocks_and_context_images() {
    let context = BlockRecord::Context {
        elements: vec![ContextElementRecord::Image {
            url: "demo:avatar-1".into(),
            alt: Some("Ann".into()),
        }],
    };
    let mut a = AttachmentRecord {
        id: Some(1),
        is_share: true,
        message_blocks: vec![image_block(), context],
        ..AttachmentRecord::default()
    };
    let f = attached(a.clone()).forward.expect("forward");
    assert!(matches!(
        f.blocks.as_slice(),
        [BlockRow::Image { .. }, BlockRow::Context(items)]
            if matches!(&items[0], ContextItem::Image { alt: Some(alt), .. } if alt == "Ann")
    ));
    // Without a picture the words say it all.
    a.message_blocks = vec![BlockRecord::Divider];
    a.text = Some("words".into());
    assert!(attached(a).forward.unwrap().blocks.is_empty());
}

#[test]
fn a_forwarded_markdown_table_draws_as_a_table() {
    let mut a = AttachmentRecord {
        id: Some(1),
        is_share: true,
        message_blocks: vec![BlockRecord::Markdown("| a |\n|---|\n| 1 |".into())],
        ..AttachmentRecord::default()
    };
    let f = attached(a.clone()).forward.expect("forward");
    assert!(matches!(f.blocks.as_slice(), [BlockRow::Table(_)]));
    a.message_blocks = vec![BlockRecord::Markdown("words".into())];
    assert!(attached(a).forward.expect("forward").blocks.is_empty());
}
