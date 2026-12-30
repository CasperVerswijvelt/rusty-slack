//! The title line over a message's uploaded images.

use slack_core::{ClipKind, ClipRow, FileRow, ImagePreview, MediaKey, file_said_name, image_fold};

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
        edit_url: None,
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

#[test]
fn files_of_one_name_are_counted_in_their_buttons() {
    let mut second = file("a.pdf", false);
    second.id = "F2".into();
    let files = [file("a.pdf", false), file("b.pdf", false), second];
    assert_eq!(file_said_name(&files, &files[0]), "a.pdf, 1 of 2");
    assert_eq!(file_said_name(&files, &files[1]), "b.pdf");
    assert_eq!(file_said_name(&files, &files[2]), "a.pdf, 2 of 2");
}
