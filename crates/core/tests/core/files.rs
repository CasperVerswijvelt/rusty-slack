use super::*;

#[test]
fn image_file_preview_box_fits_288_design_units() {
    let rows = file_rows(vec![
        image("land", 1440, 1080, 720),
        image("tall", 1080, 1440, 720),
        image("wide", 1920, 400, 720),
        // 2x the box is 576 x 384: no thumbnail covers it, the largest is used.
        image("mid", 600, 400, 480),
    ]);
    let got: Vec<_> = rows.iter().map(preview).collect();
    assert_eq!(
        got,
        [
            ("https://files.slack.com/land_720.png".into(), 288, 216),
            ("https://files.slack.com/tall_720.png".into(), 216, 288),
            // 2x is 576 x 120: the 720 thumbnail (720 x 150) covers it.
            ("https://files.slack.com/wide_720.png".into(), 288, 60),
            ("https://files.slack.com/mid_480.png".into(), 288, 192),
        ]
    );
    assert_eq!(rows[0].id, "land");
    assert_eq!(rows[0].name, "land.png");
    assert_eq!(rows[0].kind_label, "PNG");
    assert_eq!(rows[0].size_label, "338 KB");
    assert_eq!(rows[0].info, "338 KB \u{b7} PNG");
}

#[test]
fn a_described_picture_is_called_by_its_description() {
    let described = |mime: &str, alt: &str| FileRecord {
        mimetype: Some(mime.into()),
        alt: Some(alt.into()),
        ..image("cat", 600, 400, 720)
    };
    let rows = file_rows(vec![
        described("image/png", " A cat asleep "),
        described("image/png", "  "),
        described("application/pdf", "A plan"),
    ]);
    let spoken: Vec<_> = (rows.iter())
        .map(|r| picture_name(r.alt.as_deref(), Some(&r.name)))
        .collect();
    assert_eq!(spoken, ["A cat asleep", "cat.png", "cat.png"]);
    assert_eq!(rows[0].name, "cat.png", "what is drawn stays the name");
    let viewer = ImageViewer::open(Some("C1"), "1.1", "Ada", true, &rows[0]).unwrap();
    assert_eq!(viewer.spoken_name(), "A cat asleep");
    assert!(viewer.subtitle(0).ends_with("cat.png"));
}

#[test]
fn file_info_joins_what_is_known() {
    let file = |size: Option<u64>, filetype: Option<&str>| FileRecord {
        id: "F".into(),
        size,
        filetype: filetype.map(Into::into),
        ..FileRecord::default()
    };
    let rows = file_rows(vec![
        file(Some(1_258_291), Some("pdf")),
        file(None, Some("zip")),
        file(Some(2048), None),
        file(None, None),
    ]);
    let info: Vec<_> = rows.iter().map(|r| r.info.as_str()).collect();
    assert_eq!(
        info,
        ["1.2 MB \u{b7} PDF", "Zip", "2 KB \u{b7} File", "File"]
    );
}

#[test]
fn preview_never_upscales() {
    let rows = file_rows(vec![
        image("small", 200, 100, 360),
        // Thumbnails are never larger than the image: none covers 2x, the largest is used.
        image("half", 150, 150, 720),
    ]);
    let got: Vec<_> = rows.iter().map(preview).collect();
    assert_eq!(
        got,
        [
            ("https://files.slack.com/small_360.png".into(), 200, 100),
            ("https://files.slack.com/half_720.png".into(), 150, 150),
        ]
    );
}

#[test]
fn non_image_file_has_no_preview() {
    let pdf = FileRecord {
        id: "F1".into(),
        name: Some("report.pdf".into()),
        title: Some("Q3 report".into()),
        mimetype: Some("application/pdf".into()),
        filetype: Some("pdf".into()),
        size: Some(1_258_291),
        ..FileRecord::default()
    };
    let zip = FileRecord {
        id: "F2".into(),
        name: Some("assets.zip".into()),
        mimetype: Some("application/zip".into()),
        filetype: Some("zip".into()),
        ..FileRecord::default()
    };
    // An image without any size known cannot reserve its box: a card.
    let no_size = FileRecord {
        original_w: None,
        original_h: None,
        thumbs: vec![],
        ..image("u", 1, 1, 0)
    };
    let rows = file_rows(vec![pdf, zip, no_size]);
    assert!(rows.iter().all(|r| r.preview.is_none()));
    assert_eq!(rows[0].name, "Q3 report");
    assert_eq!(rows[0].kind_label, "PDF");
    assert_eq!(rows[0].size_label, "1.2 MB");
    assert_eq!(rows[1].name, "assets.zip");
    assert_eq!(rows[1].kind_label, "Zip");
    assert_eq!(rows[1].size_label, "");
    assert_eq!(rows[2].kind_label, "PNG");
}

#[test]
fn kind_label_from_filetype_then_mimetype() {
    let kind = |filetype: Option<&str>, mime: Option<&str>| {
        file_rows(vec![FileRecord {
            id: "F".into(),
            filetype: filetype.map(Into::into),
            mimetype: mime.map(Into::into),
            ..FileRecord::default()
        }])
        .remove(0)
        .kind_label
    };
    assert_eq!(kind(Some("docx"), None), "Word Document");
    assert_eq!(kind(Some("jpg"), Some("image/jpeg")), "JPEG");
    assert_eq!(kind(Some("weird"), Some("video/x-thing")), "Video");
    assert_eq!(kind(None, Some("audio/mpeg")), "Audio");
    assert_eq!(
        kind(Some("binary"), Some("application/octet-stream")),
        "File"
    );
    assert_eq!(kind(None, None), "File");
}

#[test]
fn size_label_formats() {
    assert_eq!(size_label(0), "0 B");
    assert_eq!(size_label(999), "999 B");
    assert_eq!(size_label(1_024), "1 KB");
    assert_eq!(size_label(348_160), "340 KB");
    assert_eq!(size_label(1_048_575), "1 MB");
    assert_eq!(size_label(1_258_291), "1.2 MB");
    assert_eq!(size_label(10_485_760), "10 MB");
    assert_eq!(size_label(15_938_355), "15 MB");
    assert_eq!(size_label(2_254_857_830), "2.1 GB");
}
