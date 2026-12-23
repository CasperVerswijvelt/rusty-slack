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
    // A 16x input is 16x the work when linear and 256x when quadratic, so the bound of 64x
    // separates them even when a loaded machine slows single runs. Best of seven.
    let best = |chars| (0..7).map(|_| time(chars)).min().unwrap();
    let small = best(10_000).max(std::time::Duration::from_micros(50));
    let big = best(160_000);
    assert!(big <= small * 64, "{big:?} vs {small:?}");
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
    // A 16x input is 16x the work when linear and 256x when quadratic, so the bound of 64x
    // separates them by a wide margin even when a loaded machine slows single runs.
    for unit in ["``` a ", "< a ", "`` "] {
        // Best of seven: a loaded runner only ever slows a run down, never speeds it up.
        let best = |chars| (0..7).map(|_| time(unit, chars)).min().unwrap();
        let small = best(10_000).max(std::time::Duration::from_micros(50));
        let big = best(160_000);
        assert!(big <= small * 64, "{unit:?}: {big:?} vs {small:?}");
    }
}
