use super::*;

fn strings(of: &[&str]) -> Vec<String> {
    of.iter().map(|s| s.to_string()).collect()
}

fn used(name: &str, count: u32, used_at: i64) -> EmojiUseRecord {
    EmojiUseRecord {
        name: name.into(),
        count,
        used_at,
    }
}

fn none() -> CustomEmoji {
    CustomEmoji::default()
}

#[test]
fn with_no_history_the_starting_set_shows() {
    assert_eq!(ranked(&[], &[], &none()), STARTING);
}

#[test]
fn one_use_does_not_beat_slacks_history_but_many_do() {
    let slack = strings(&["eyes", "fire"]);
    let once = ranked(&[used("rocket", 1, 5)], &slack, &none());
    assert_eq!(once[..3], ["eyes", "fire", "rocket"]);
    let often = ranked(&[used("rocket", 31, 5)], &slack, &none());
    assert_eq!(often[..2], ["rocket", "eyes"]);
    // A use here lifts a name of Slack's list.
    let lifted = ranked(&[used("fire", 2, 5)], &slack, &none());
    assert_eq!(lifted[..2], ["fire", "eyes"]);
}

#[test]
fn ties_go_to_the_latest_use_and_unknown_names_are_left_out() {
    let now = [
        used("dog", 2, 1),
        used("cat", 2, 9),
        used("gone_custom", 9, 9),
    ];
    let out = ranked(&now, &[], &none());
    assert_eq!(out[..2], ["cat", "dog"]);
    assert!(!out.contains(&"gone_custom".to_string()));
    let custom = CustomEmoji::from_pairs([("gone_custom".into(), "https://x/p.gif".into())]);
    assert_eq!(ranked(&now, &[], &custom)[0], "gone_custom");
}

#[test]
fn the_table_is_bounded_and_drops_the_least_used_oldest_first() {
    let mut all: Vec<_> = (0..KEEP as i64)
        .map(|i| used(&format!("n{i}"), 2, i + 1))
        .collect();
    all[7].count = 1;
    count(&mut all, &strings(&["new"]), 500);
    assert_eq!(all.len(), KEEP);
    assert!(all.iter().any(|u| u.name == "new"));
    assert!(all.iter().all(|u| u.name != "n7"));
    count(&mut all, &strings(&["newer"]), 501);
    // "new" has one use, so it goes before the older ones with two.
    assert!(all.iter().all(|u| u.name != "new"));
    assert!(all.iter().any(|u| u.name == "n0"));
}

#[test]
fn a_message_counts_each_emoji_once_without_tone() {
    let custom = CustomEmoji::from_pairs([("parrot".into(), "https://x/p.gif".into())]);
    let text = "hi :+1::skin-tone-3: \u{1f44d}\u{1f3fd} :parrot: :parrot: `:eyes:` \
                <https://x.org/:fire:> :nothing: \u{1f389} (c) 1 \u{a9}";
    assert_eq!(in_message(text, &custom), ["+1", "parrot", "tada"]);
}

#[test]
fn the_picker_shows_at_most_three_rows_and_skips_removed_custom() {
    let custom = CustomEmoji::from_pairs([("parrot".into(), "https://x/p.gif".into())]);
    let names = ranked(&[used("parrot", 99, 1)], &[], &custom);
    let frequent = refs(&names, &custom);
    let groups = picker_groups(&custom, &frequent, 2);
    assert_eq!(groups[0].name, FREQUENT);
    assert_eq!(groups[0].emoji.len(), 6);
    assert_eq!(groups[0].emoji[0].name, "parrot");
    let after = picker_groups(&none(), &frequent, 2);
    assert!(after[0].emoji.iter().all(|e| e.name != "parrot"));
}
