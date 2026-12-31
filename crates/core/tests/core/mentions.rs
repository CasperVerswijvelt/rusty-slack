use super::*;

#[test]
fn mention_of_other_user_is_not_self() {
    let spans = parse_mrkdwn("<@U1> <@U2> <!here>", &Me);
    let selfs: Vec<_> = spans
        .iter()
        .filter_map(|s| match s {
            Span::UserMention { id, is_self, .. } => Some((id.as_str(), *is_self)),
            _ => None,
        })
        .collect();
    assert_eq!(selfs, vec![("U1", true), ("U2", false)]);
}

#[test]
fn broadcast_mentions_styled_as_self() {
    let spans = parse_mrkdwn("<!here> <!channel|channel> <!everyone>", &Me);
    let names: Vec<_> = spans
        .iter()
        .filter_map(|s| match s {
            Span::Broadcast { name, style: _ } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(names, vec!["here", "channel", "everyone"]);
}

/// Parsing `unit` repeated must take time linear in the length of the text.
fn assert_parses_linearly(unit: &str) {
    let time = |chars: usize| {
        let text = unit.repeat(chars / unit.len());
        let start = std::time::Instant::now();
        let spans = parse_mrkdwn(&text, &Names);
        let took = start.elapsed();
        assert!(!spans.is_empty());
        took
    };
    // A 64x input is 64x the work when linear and 4096x when quadratic. A linear run has
    // measured well above its 64x on a CI runner, so the bound of 512x leaves 8x of room on
    // both sides. Best of seven: a loaded runner only ever slows a run down.
    let best = |chars| (0..7).map(|_| time(chars)).min().unwrap();
    let small = best(10_000).max(std::time::Duration::from_micros(50));
    let big = best(640_000);
    assert!(big <= small * 512, "{unit:?}: {big:?} vs {small:?}");
}

#[test]
fn mrkdwn_unmatched_markers_linear() {
    // Every marker opens (a word follows) and none closes (a space precedes).
    assert_parses_linearly("*a _a ~a ");
}

#[test]
fn mrkdwn_unmatched_backtick_and_angle_linear() {
    // `<` never closes; fences and ticks pair up or stay adjacent, all must stay linear.
    for unit in ["``` a ", "< a ", "`` "] {
        assert_parses_linearly(unit);
    }
}
