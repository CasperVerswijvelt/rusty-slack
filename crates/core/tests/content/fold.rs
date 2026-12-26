//! The title line over a message's uploaded images.

use slack_core::{ClipKind, ClipRow, FileRow, ImagePreview, MediaKey, image_fold};

fn file(name: &str, image: bool) -> FileRow {
    FileRow {
        id: format!("F{name}"),
        alt: None,
        name: name.into(),
        size_label: String::new(),
        kind_label: String::new(),
        info: String::new(),
        preview: image.then(|| ImagePreview {
            key: MediaKey(format!("u:{name}")),
            display_w: 100,
            display_h: 80,
        }),
        full: None,
        permalink: None,
        clip: None,
        text: None,
        pdf: false,
        downloadable: true,
        can_delete: false,
    }
}

#[test]
fn no_image_no_line() {
    assert!(image_fold(&[]).is_none());
    assert!(image_fold(&[file("a.pdf", false)]).is_none());
}

#[test]
fn one_image_is_titled_with_its_name() {
    let f = image_fold(&[file("cat.png", true)]).unwrap();
    assert_eq!((f.title.as_str(), f.first), ("cat.png", 0));
}

#[test]
fn several_images_are_counted_as_images() {
    let f = image_fold(&[
        file("a.png", true),
        file("b.png", true),
        file("c.png", true),
    ])
    .unwrap();
    assert_eq!(f.title, "3 images");
}

#[test]
fn only_images_are_counted_and_the_line_sits_over_the_first() {
    let files = [
        file("a.pdf", false),
        file("b.png", true),
        file("c.zip", false),
        file("d.png", true),
    ];
    let f = image_fold(&files).unwrap();
    assert_eq!((f.title.as_str(), f.first), ("2 images", 1));
    // One image among other files keeps its own name.
    let f = image_fold(&files[..3]).unwrap();
    assert_eq!((f.title.as_str(), f.first), ("b.png", 1));
}

#[test]
fn videos_do_not_count_as_images_in_a_fold() {
    let mut video = file("a.mp4", true);
    video.clip = Some(ClipRow {
        kind: ClipKind::Video,
        duration: None,
        wave: None,
        poster: None,
        natural: None,
    });
    assert!(image_fold(std::slice::from_ref(&video)).is_none());
    let f = image_fold(&[video, file("cat.png", true)]).unwrap();
    assert_eq!((f.title.as_str(), f.first), ("cat.png", 1));
}
