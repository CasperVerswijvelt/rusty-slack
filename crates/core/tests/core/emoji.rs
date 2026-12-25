use super::*;

#[test]
fn custom_emoji_alias_chain_resolves() {
    let names = Custom(custom(&[
        ("a", "alias:b"),
        ("b", "alias:c"),
        ("c", "https://emoji.slack-edge.com/T/c/1.png"),
    ]));
    let e = emoji_of(&names, "hi :a:").unwrap();
    assert_eq!(e.name, "a");
    assert_eq!(e.unicode, None);
    assert_eq!(
        e.custom,
        Some(MediaKey("https://emoji.slack-edge.com/T/c/1.png".into()))
    );
    // Six hops are one too many.
    let long = Custom(custom(&[
        ("h0", "alias:h1"),
        ("h1", "alias:h2"),
        ("h2", "alias:h3"),
        ("h3", "alias:h4"),
        ("h4", "alias:h5"),
        ("h5", "alias:h6"),
        ("h6", "https://emoji.slack-edge.com/T/h/1.png"),
    ]));
    assert!(emoji_of(&long, ":h0:").is_none());
    assert!(emoji_of(&long, ":h1:").is_some());
}

#[test]
fn custom_alias_to_standard_gives_unicode() {
    let names = Custom(custom(&[
        ("like", "alias:thumbsup"),
        ("nope", "alias:no_such"),
    ]));
    let e = emoji_of(&names, ":like:").unwrap();
    assert_eq!(e.unicode.as_deref(), Some("👍"));
    assert_eq!(e.custom, None);
    assert!(emoji_of(&names, ":nope:").is_none());
}

#[test]
fn alias_cycle_stops() {
    let c = custom(&[("a", "alias:b"), ("b", "alias:a"), ("s", "alias:s")]);
    assert_eq!(c.resolve("a"), None);
    assert_eq!(c.resolve("s"), None);
}

#[test]
fn search_emoji_includes_custom() {
    let c = custom(&[
        ("demo-dance", "https://emoji.slack-edge.com/T/d/1.gif"),
        ("vibing", "alias:demo-dance"),
        ("xbroken", "alias:alias-cycle"),
    ]);
    let found = search_emoji("demo", 10, &c);
    assert_eq!(found[0].name, "demo-dance");
    assert!(found[0].custom.is_some());
    assert!(search_emoji("vib", 10, &c)[0].custom.is_some());
    assert!(search_emoji("xbroken", 10, &c).is_empty());
    // Standard first; a third of the limit is kept for custom.
    let all = search_emoji("", 3, &c);
    assert_eq!(all.len(), 3);
    assert!(all[0].custom.is_none() && all[1].custom.is_none() && all[2].custom.is_some());
}

#[test]
fn search_ranks_exact_standard_over_custom_contains() {
    let c = custom(&[("partysmile", "https://emoji.slack-edge.com/T/p/1.png")]);
    let found = search_emoji("smile", 5, &c);
    assert_eq!(found[0].name, "smile");
    assert!(found[0].custom.is_none());
    // Custom wins a tie within a tier.
    let c = custom(&[("smile", "https://emoji.slack-edge.com/T/s/1.png")]);
    assert!(search_emoji("smile", 5, &c)[0].custom.is_some());
}

#[test]
fn search_keeps_standard_with_many_custom() {
    let c = CustomEmoji::from_pairs((0..300).map(|i| {
        (
            format!("zzcat{i}"),
            "https://emoji.slack-edge.com/T/c/1.png".to_string(),
        )
    }));
    let found = search_emoji("cat", 20, &c);
    assert_eq!(found[0].name, "cat");
    assert!(found.iter().filter(|e| e.custom.is_none()).count() > 1);
    let empty = search_emoji("", 30, &c);
    assert_eq!(empty.len(), 30);
    assert_eq!(empty.iter().filter(|e| e.custom.is_some()).count(), 10);
    assert!(empty[0].custom.is_none());
}

#[test]
fn emoji_groups_include_custom_first() {
    let custom = CustomEmoji::from_pairs([
        ("zz-party".into(), "https://e/zz.gif".into()),
        ("aa-wave".into(), "https://e/aa.png".into()),
        ("grin-alias".into(), "alias:grin".into()),
    ]);
    let groups = emoji_groups(&custom);
    assert_eq!(groups[0].name, "Custom");
    let names: Vec<&str> = groups[0].emoji.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["aa-wave", "grin-alias", "zz-party"]);
    assert!(groups[0].emoji[0].custom.is_some());
    assert!(
        groups[0].emoji[1].unicode.is_some(),
        "an alias shows its target"
    );
    assert_eq!(groups[1].name, "Smileys & Emotion");
    assert!(groups[1].emoji.iter().any(|e| e.name == "smile"));
    assert!(
        groups
            .iter()
            .any(|g| g.name == "Flags" && !g.emoji.is_empty())
    );
    // No custom emoji, no Custom section.
    assert_eq!(
        emoji_groups(&CustomEmoji::default())[0].name,
        "Smileys & Emotion"
    );
}

/// Slack allows lower case letters of any script in a custom name (D7).
#[test]
fn custom_name_in_any_script_is_drawn() {
    let names = Custom(custom(&[(
        "café-ねこ",
        "https://emoji.slack-edge.com/T/c/1.png",
    )]));
    let e = emoji_of(&names, "hi :café-ねこ:").unwrap();
    assert!(e.custom.is_some());
    let doc = Doc::from_mrkdwn(":café-ねこ:");
    assert!(format!("{doc:?}").contains("Emoji"), "{doc:?}");
}

#[test]
fn a_new_name_is_cleaned_or_refused() {
    let set = custom(&[
        ("party", "https://emoji.slack-edge.com/T/p/1.png"),
        ("dead", "alias:nothing"),
    ]);
    for (typed, name) in [
        (" :Ship-It_2: ", "ship-it_2"),
        ("ÉCLAIR", "éclair"),
        ("ねこ٣", "ねこ٣"),
    ] {
        assert_eq!(check_name(typed, &set).as_deref(), Ok(name), "{typed}");
    }
    let long = "a".repeat(EMOJI_NAME_MAX);
    assert_eq!(check_name(&long, &set), Ok(long.clone()));
    for (typed, problem) in [
        ("", NameProblem::Empty),
        (" :: ", NameProblem::Empty),
        ("two words", NameProblem::BadCharacters),
        ("a+b", NameProblem::BadCharacters),
        ("a:b", NameProblem::BadCharacters),
        (&format!("{long}a"), NameProblem::TooLong),
        // Custom, resolvable or not; standard; a standard alias.
        ("Party", NameProblem::Taken),
        ("dead", NameProblem::Taken),
        ("thumbsup", NameProblem::Taken),
        ("+1", NameProblem::BadCharacters),
        ("satisfied", NameProblem::Taken),
    ] {
        assert_eq!(check_name(typed, &set), Err(problem), "{typed}");
    }
    assert_eq!(NameProblem::Empty.shown(), None);
    assert!(NameProblem::Taken.shown().is_some());
}

pub fn png_of(len: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, 2, 2);
    enc.set_color(png::ColorType::Rgba);
    let mut w = enc.write_header().unwrap();
    w.write_image_data(&[7; 16]).unwrap();
    w.finish().unwrap();
    // Bytes after the end chunk change the size only.
    out.resize(out.len().max(len), 0);
    out
}

fn gif_of(frames: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = gif::Encoder::new(&mut out, 2, 2, &[0, 0, 0, 255, 255, 255]).unwrap();
    for _ in 0..frames {
        let frame = gif::Frame::from_indexed_pixels(2, 2, vec![0, 1, 1, 0], None);
        enc.write_frame(&frame).unwrap();
    }
    drop(enc);
    out
}

#[test]
fn a_picture_is_judged_by_its_content_size_and_frames() {
    let kind = |b: &[u8]| check_picture(b).map(|p| p.kind());
    assert_eq!(kind(&png_of(0)), Ok(PictureKind::Png));
    assert_eq!(kind(&png_of(EMOJI_PICTURE_MAX)), Ok(PictureKind::Png));
    assert_eq!(
        kind(&png_of(EMOJI_PICTURE_MAX + 1)),
        Err(PictureProblem::TooLarge)
    );
    assert_eq!(kind(&[0xff, 0xd8, 0xff, 0xe0, 0]), Ok(PictureKind::Jpg));
    assert_eq!(kind(&gif_of(EMOJI_FRAMES_MAX)), Ok(PictureKind::Gif));
    assert_eq!(
        kind(&gif_of(EMOJI_FRAMES_MAX + 1)),
        Err(PictureProblem::TooManyFrames)
    );
    for other in [&b"<svg/>"[..], b"RIFF....WEBP", b""] {
        assert_eq!(kind(other), Err(PictureProblem::NotAPicture));
    }
    let png = png_of(0);
    let gif = gif_of(3);
    for broken in [&png[..png.len() - 20], &gif[..gif.len() - 6], &gif_of(0)] {
        assert_eq!(kind(broken), Err(PictureProblem::Damaged), "{broken:?}");
    }
    // Neither bytes nor a file name show in Debug output.
    let picture = check_picture(&png).unwrap();
    assert_eq!(
        format!("{:?}", NewEmoji::Picture(picture)),
        "Picture(EmojiPicture(Png))"
    );
    let file = PickedFile("/tmp/secret-plans.png".into());
    assert_eq!(format!("{file:?}"), "PickedFile");
}
