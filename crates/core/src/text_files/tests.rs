use super::*;

fn record(mimetype: &str, filetype: &str) -> FileRecord {
    FileRecord {
        id: "F1".into(),
        mimetype: Some(mimetype.into()),
        filetype: Some(filetype.into()),
        size: Some(100),
        ..FileRecord::default()
    }
}

fn rows(bytes: &[u8]) -> Vec<(u32, bool, String)> {
    let doc = TextDoc::read(bytes.to_vec());
    (0..doc.len())
        .map(|i| doc.row(i))
        .map(|r| (r.number, r.first, r.text.to_string()))
        .collect()
}

fn line(number: u32, text: &str) -> (u32, bool, String) {
    (number, true, text.to_string())
}

#[test]
fn which_files_are_text() {
    let is = |f: &FileRecord| preview(f).is_some();
    assert!(is(&record("text/plain", "log")));
    assert!(is(&record("application/json", "json")));
    assert!(is(&record("text/html", "html")));
    let snippet = FileRecord {
        mode: Some("snippet".into()),
        ..record("application/octet-stream", "kotlin")
    };
    assert!(is(&snippet));
    assert!(!is(&record("application/pdf", "pdf")));
    assert!(!is(&record("image/svg+xml", "svg")));
    let external = FileRecord {
        is_external: true,
        ..record("text/plain", "text")
    };
    let post = FileRecord {
        mode: Some("post".into()),
        ..record("text/plain", "post")
    };
    assert!(!is(&external) && !is(&post));
}

#[test]
fn the_folded_lines_and_their_button() {
    let of = |lines: Option<u32>, preview_text: &str, truncated: bool| {
        preview(&FileRecord {
            preview: Some(preview_text.into()),
            lines,
            preview_is_truncated: truncated,
            ..record("text/plain", "text")
        })
        .unwrap()
    };
    let label = |p: TextPreview| p.more_label;
    let seven = of(Some(12), "1\r\n2\n3\n4\n5\n6\n7\n", true);
    assert_eq!(seven.lines, ["1", "2", "3", "4", "5"]);
    assert_eq!(label(seven).as_deref(), Some("Show 7 more lines"));
    let one = of(Some(3), "a\nb", true);
    assert_eq!(label(one).as_deref(), Some("Show 1 more line"));
    assert_eq!(label(of(None, "a", false)).as_deref(), Some("Show more"));
    assert_eq!(label(of(Some(1), "a", true)).as_deref(), Some("Show more"));
    assert_eq!(label(of(Some(2), "a\nb", false)), None, "all is shown");
    let long = of(Some(1), &"é".repeat(500), false);
    assert_eq!(long.lines[0].chars().count(), 400);

    let card = preview(&record("text/plain", "text")).unwrap();
    assert!(card.lines.is_empty() && card.more_label.is_none() && card.open);
}

#[test]
fn over_a_megabyte_keeps_the_preview_and_offers_nothing() {
    let at = |size| {
        preview(&FileRecord {
            size: Some(size),
            preview: Some("a".into()),
            ..record("text/plain", "text")
        })
        .unwrap()
    };
    let fits = at(TEXT_MAX);
    assert!(fits.open && fits.more_label.is_some());
    let large = at(TEXT_MAX + 1);
    assert_eq!(large.lines, ["a"]);
    assert!(!large.open && large.more_label.is_none());
}

#[test]
fn the_stored_preview_is_cut() {
    let long = format!("{}\n2\n3\n4\n5\n6", "x".repeat(999));
    let cut = cut_preview(&long);
    assert_eq!(cut, format!("{}\n2\n3\n4\n5", "x".repeat(400)));
}

#[test]
fn html_by_type() {
    assert!(is_html_file(&record("text/html", "text")));
    assert!(is_html_file(&record("text/plain", "html")));
    assert!(!is_html_file(&record("text/plain", "text")));
}

#[test]
fn lines_end_with_lf_or_crlf() {
    let expected = [line(1, "a"), line(2, ""), line(3, "b")];
    assert_eq!(rows(b"a\r\n\r\nb"), expected);
    assert_eq!(rows(b"a\n\nb\n"), expected, "no line after the last end");
    assert_eq!(rows(b""), []);
    assert_eq!(TextDoc::read(Vec::new()).line_count(), 0);
}

#[test]
fn a_long_line_takes_several_rows_with_one_number() {
    let text = format!("{}\nend", "é".repeat(4001));
    let got = rows(text.as_bytes());
    let sizes: Vec<_> = got
        .iter()
        .map(|r| (r.0, r.1, r.2.chars().count()))
        .collect();
    let expected = [
        (1, true, 2000),
        (1, false, 2000),
        (1, false, 1),
        (2, true, 3),
    ];
    assert_eq!(sizes, expected);

    let doc = TextDoc::read(vec![b'x'; TEXT_MAX as usize]);
    assert_eq!((doc.len(), doc.line_count()), (525, 1));
    assert_eq!(doc.shown_lines(), ["x".repeat(400)]);
}

#[test]
fn the_text_between_two_points_keeps_the_files_own_breaks() {
    let long = "x".repeat(2000);
    let doc = TextDoc::read(format!("one\r\n{long}yz\nlast").into_bytes());
    assert_eq!(doc.between((0, 1), (1, 2)), "ne\r\nxx");
    // A split line has no break where it was split.
    assert_eq!(doc.between((1, 1999), (2, 2)), "xyz");
    assert_eq!(doc.between((0, 0), (3, 4)), doc.text());
    assert_eq!(doc.between((0, 0), (9, 0)), "");
}

#[test]
fn utf8_utf16_and_other_bytes() {
    let text = |b: &[u8]| TextDoc::read(b.to_vec()).text().to_string();
    assert_eq!(text("héllo".as_bytes()), "héllo");
    assert_eq!(text(b"\xef\xbb\xbfhi"), "hi");
    assert_eq!(text(b"\xff\xfeh\0i\0\n\0"), "hi\n");
    assert_eq!(text(b"\xfe\xff\0h\0i"), "hi");
    assert_eq!(text(b"\xff\xfeh\0i"), "h\u{fffd}", "a cut unit");
    assert_eq!(text(b"a\xffb"), "a\u{fffd}b");
}

#[test]
fn an_expanded_file_shows_a_hundred_lines() {
    let text: String = (1..=140).map(|i| format!("line {i}\n")).collect();
    let doc = TextDoc::read(text.into_bytes());
    let shown = doc.shown_lines();
    assert_eq!((shown.len(), doc.line_count()), (100, 140));
    assert_eq!(shown[99], "line 100");
}

#[test]
fn twenty_files_stay_expanded_and_late_answers_are_dropped() {
    let mut texts = TextFiles::default();
    let (first, evicted) = texts.expand("F0").unwrap();
    assert_eq!(evicted, None);
    assert_eq!(texts.expand("F0"), None, "on its way");
    for i in 1..20 {
        assert_eq!(texts.expand(&format!("F{i}")).unwrap().1, None);
    }
    assert_eq!(texts.expand("F20").unwrap().1.as_deref(), Some("F0"));
    assert!(!texts.expanded_as(first, Lines::Loading), "evicted");

    let (seq, _) = texts.expand("G").unwrap();
    assert!(texts.expanded_as(seq, Lines::Failed("no".into())));
    let (retry, evicted) = texts.expand("G").unwrap();
    assert_eq!(evicted, None, "a retry takes its own place");
    assert!(!texts.expanded_as(seq, Lines::Loading));
    assert!(texts.fold("G"));
    assert!(!texts.expanded_as(retry, Lines::Loading), "folded");

    let old = texts.open("A".into(), "a".into());
    let new = texts.open("B".into(), "b".into());
    assert!(!texts.loaded(old, TextLoad::Failed("no".into())));
    assert!(texts.close());
    assert!(!texts.loaded(new, TextLoad::Failed("no".into())));
    assert_eq!(texts.view(), None);
}
