use super::*;
use crate::mrkdwn::TextStyle;

/// One highlight range.
fn one(start: usize, end: usize) -> Vec<std::ops::Range<usize>> {
    std::iter::once(start..end).collect()
}

struct NoNames;
impl NameLookup for NoNames {
    fn user(&self, id: &str) -> Option<String> {
        (id == "U1").then(|| "Ann".into())
    }
    fn channel(&self, _id: &str) -> Option<String> {
        None
    }
}

fn text(t: &str, bold: bool) -> Span {
    Span::Text {
        text: t.into(),
        style: TextStyle {
            bold,
            ..TextStyle::default()
        },
    }
}

#[test]
fn highlights_map_onto_spans_by_shown_text() {
    let raw = "Time to \u{E000}deploy\u{E001} *the \u{E000}app\u{E001}* &amp; <https://x.io/deploy|\u{E000}deploy\u{E001} notes> <@U1>";
    let s = spans(raw, &NoNames);
    assert_eq!(s[0].span, text("Time to deploy ", false));
    assert_eq!(s[0].highlights, one(8, 14));
    assert_eq!(s[1].span, text("the app", true));
    assert_eq!(s[1].highlights, one(4, 7));
    assert_eq!(s[2].span, text(" & ", false));
    assert!(s[2].highlights.is_empty());
    assert!(matches!(&s[3].span, Span::Link { text, .. } if text == "deploy notes"));
    assert_eq!(s[3].highlights, one(0, 6));
    assert!(matches!(&s[5].span, Span::UserMention { name, .. } if name == "Ann"));
    assert!(s[5].highlights.is_empty());
}

#[test]
fn stamp_is_short_with_ordinal_day() {
    let t = |d: u32, h: u32| chrono::Utc.with_ymd_and_hms(2026, 12, d, h, 28, 0).unwrap();
    assert_eq!(
        stamp(&t(14, 16), crate::display::HourClock::TwentyFour),
        "Dec 14th at 16:28"
    );
    assert_eq!(
        stamp(&t(1, 0), crate::display::HourClock::TwentyFour),
        "Dec 1st at 00:28"
    );
    assert_eq!(
        stamp(&t(2, 12), crate::display::HourClock::TwentyFour),
        "Dec 2nd at 12:28"
    );
    assert_eq!(
        stamp(&t(3, 9), crate::display::HourClock::TwentyFour),
        "Dec 3rd at 09:28"
    );
    assert_eq!(
        stamp(&t(11, 9), crate::display::HourClock::TwentyFour),
        "Dec 11th at 09:28"
    );
    assert_eq!(
        stamp(&t(22, 9), crate::display::HourClock::TwentyFour),
        "Dec 22nd at 09:28"
    );
}

#[test]
fn mpdm_names_list_handles() {
    assert_eq!(mpdm_handles("mpdm-ann--bob--cy-1"), "ann, bob, cy");
    assert_eq!(mpdm_handles("odd"), "odd");
}
