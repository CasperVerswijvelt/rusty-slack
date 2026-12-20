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
