//! Picture-only attachments and image blocks: what counts as one and when it opens.

use super::rows::{msg, row};
use slack_core::*;
use slack_store::{AttachmentRecord, BlockRecord};

/// What the GIF picker most likely sends: a title and an image, nothing else.
fn gif() -> AttachmentRecord {
    AttachmentRecord {
        id: Some(1),
        title: Some("GIF".into()),
        image_url: Some("https://media.example.com/dance.gif".into()),
        image_width: Some(200),
        image_height: Some(150),
        ..AttachmentRecord::default()
    }
}

fn gif_message(a: AttachmentRecord) -> MessageRow {
    let mut m = msg("");
    m.attachments = vec![a];
    row(&m, Some("U9"))
}

fn image_block(w: Option<u32>, h: Option<u32>, title: Option<&str>) -> BlockRecord {
    BlockRecord::Image {
        url: "https://media.example.com/dance.gif".into(),
        alt: Some("dance".into()),
        title: title.map(Into::into),
        width: w,
        height: h,
    }
}

#[test]
fn a_title_and_an_image_is_a_picture_at_the_reported_size() {
    let r = gif_message(gif());
    let p = r.attachments[0].picture.as_ref().expect("picture");
    assert_eq!(p.title_text().as_deref(), Some("GIF"));
    assert_eq!(p.natural, Some((200, 150)));
    // Derived from the reference shot: 0.8 design units per reported px.
    assert_eq!((p.preview.display_w, p.preview.display_h), (160, 120));
}

#[test]
fn a_linked_title_keeps_its_link_on_the_picture() {
    let mut a = gif();
    a.title_link = Some("https://example.com/gif".into());
    let r = gif_message(a);
    let p = r.attachments[0].picture.as_ref().unwrap();
    assert_eq!(p.link.as_deref(), Some("https://example.com/gif"));
}

#[test]
fn an_attachment_whose_blocks_hold_only_an_image_is_a_picture() {
    let mut a = AttachmentRecord {
        id: Some(1),
        ..AttachmentRecord::default()
    };
    a.blocks = vec![image_block(Some(400), Some(300), Some("GIF"))];
    let r = gif_message(a);
    let p = r.attachments[0].picture.as_ref().expect("picture");
    assert_eq!(p.title_text().as_deref(), Some("GIF"));
    assert_eq!(p.natural, Some((400, 300)));
    assert_eq!((p.preview.display_w, p.preview.display_h), (288, 216));
}

#[test]
fn a_top_level_image_block_is_a_picture() {
    let mut m = msg("");
    m.blocks = vec![image_block(Some(200), Some(150), Some("GIF"))];
    let r = row(&m, None);
    let p = r.blocks[0].picture().expect("picture");
    assert_eq!(p.natural, Some((200, 150)));
    assert_eq!(p.title_text().as_deref(), Some("GIF"));
}

#[test]
fn more_than_a_title_and_an_image_keeps_the_card() {
    let more: [fn(&mut AttachmentRecord); 8] = [
        |a| a.color = Some("36a64f".into()),
        |a| a.text = Some("words".into()),
        |a| a.author_name = Some("Ann".into()),
        |a| a.service_name = Some("Giphy".into()),
        |a| a.footer = Some("via".into()),
        |a| a.pretext = Some("look".into()),
        |a| a.thumb_url = Some("https://example.com/t.png".into()),
        |a| a.blocks = vec![BlockRecord::Divider],
    ];
    for (i, f) in more.iter().enumerate() {
        let mut a = gif();
        f(&mut a);
        let r = gif_message(a);
        assert!(r.attachments[0].picture.is_none(), "case {i}");
        assert!(r.attachments[0].image.is_some(), "case {i}");
    }
    // A link preview you can hide is a picture for you too, and keeps its X.
    let mut m = msg("");
    let mut a = gif();
    a.from_url = Some("https://example.com/gif".into());
    m.attachments = vec![a];
    let mut mine = row(&m, Some("U1"));
    let mine = mine.attachments.remove(0);
    assert!(mine.picture.is_some() && mine.can_hide);
    assert!(row(&m, Some("U2")).attachments[0].picture.is_some());
}

#[test]
fn a_picture_opens_in_the_viewer_only_with_a_reported_size_in_a_sent_message() {
    let r = gif_message(gif());
    let p = r.attachments[0].picture.as_ref().unwrap();
    let open =
        |sent, p: &Picture| ImageViewer::for_picture(Some("C1"), "1.1", "Ann", sent, "pic-1", p);
    let v = open(true, p).expect("opens");
    assert!(!v.downloadable);
    assert_eq!(v.file_id, "pic-1");
    assert_eq!(v.loaded, (200, 150));
    assert!(open(false, p).is_none());
    let unsized_ = Picture {
        natural: None,
        ..p.clone()
    };
    assert!(open(true, &unsized_).is_none());
    assert!(ImageViewer::for_picture(None, "1.1", "Ann", true, "pic-1", p).is_none());
}

/// The title keeps its spans, so a custom emoji is drawn; labels read it as `:name:`.
#[test]
fn an_image_block_title_keeps_its_custom_emoji() {
    let block = image_block(Some(200), Some(150), Some(":shipit: Latency"));
    let mut top = msg("");
    top.blocks = vec![block.clone()];
    let mut a = AttachmentRecord {
        id: Some(1),
        ..AttachmentRecord::default()
    };
    a.blocks = vec![block];
    let pictures = [
        row(&top, None).blocks[0].picture().expect("block"),
        gif_message(a).attachments[0].picture.clone().expect("card"),
    ];
    for p in pictures {
        assert!(matches!(
            p.title.as_deref(),
            Some([Span::Emoji(e), Span::Text { text, .. }])
                if e.custom == Some(MediaKey("demo:shipit".into())) && text == " Latency"
        ));
        assert_eq!(p.title_text().as_deref(), Some(":shipit: Latency"));
        let v = ImageViewer::for_picture(Some("C1"), "1.1", "Ann", true, "pic-1", &p);
        assert_eq!(v.expect("opens").name, ":shipit: Latency");
    }
}
