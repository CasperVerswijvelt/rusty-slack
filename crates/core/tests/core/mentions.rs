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
            Span::Broadcast { name } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(names, vec!["here", "channel", "everyone"]);
}

#[test]
fn mrkdwn_unmatched_markers_linear() {
    fn time(chars: usize) -> std::time::Duration {
        // Every marker opens (a word follows) and none closes (a space precedes).
        let text = "*a _a ~a ".repeat(chars / 9);
        let start = std::time::Instant::now();
        let spans = parse_mrkdwn(&text, &Names);
        let took = start.elapsed();
        assert!(!spans.is_empty());
        took
    }
    // Warm up, then compare 100k against 25k: linear is about 4x, quadratic 16x.
    time(25_000);
    let small = time(25_000).max(std::time::Duration::from_micros(50));
    let big = time(100_000);
    assert!(big <= small * 8, "{big:?} vs {small:?}");
}

#[test]
fn mrkdwn_unmatched_backtick_and_angle_linear() {
    fn time(unit: &str, chars: usize) -> std::time::Duration {
        let text = unit.repeat(chars / unit.len());
        let start = std::time::Instant::now();
        let spans = parse_mrkdwn(&text, &Names);
        let took = start.elapsed();
        assert!(!spans.is_empty());
        took
    }
    // `<` never closes; fences and ticks pair up or stay adjacent, all must stay linear.
    for unit in ["``` a ", "< a ", "`` "] {
        // Best of five: a loaded runner only ever slows a run down, never speeds it up.
        let best = |chars| (0..5).map(|_| time(unit, chars)).min().unwrap();
        let small = best(25_000).max(std::time::Duration::from_micros(50));
        let big = best(100_000);
        assert!(big <= small * 8, "{unit:?}: {big:?} vs {small:?}");
    }
}
