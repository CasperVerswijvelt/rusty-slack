//! Hex colour values written in message text, which get a swatch.

use crate::settings::Rgb;
use std::ops::Range;

/// The values in `text`: `#` and exactly six hex digits with no letter, digit, `_`, `/`, `#` or
/// `&` touching them. Each with its bytes and its colour.
pub fn hex_colors(text: &str) -> Vec<(Range<usize>, Rgb)> {
    let touches = |c: char| c.is_alphanumeric() || matches!(c, '_' | '/' | '#' | '&');
    let value = |(at, _): (usize, &str)| {
        let range = at..at + 7;
        let digits = text.get(at + 1..range.end)?;
        let before = text[..at].chars().next_back();
        let after = text[range.end..].chars().next();
        if !digits.bytes().all(|b| b.is_ascii_hexdigit())
            || before.is_some_and(touches)
            || after.is_some_and(touches)
        {
            return None;
        }
        let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
        Some((range, Rgb(r, g, b)))
    };
    text.match_indices('#').filter_map(value).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<&str> {
        let all = hex_colors(text).into_iter();
        all.map(|(r, _)| &text[r]).collect()
    }

    #[test]
    fn six_digits_standing_alone() {
        for (text, want) in [
            ("#1264A3", vec!["#1264A3"]),
            (
                "from #000000 to #ffffff, (#AbCdEf).",
                vec!["#000000", "#ffffff", "#AbCdEf"],
            ),
            ("🎨#1264a3🎉 é #1264a3!", vec!["#1264a3", "#1264a3"]),
            ("*#1264a3* -#1264a3- =#1264a3:", vec!["#1264a3"; 3]),
            ("#abc #12345 #1234567 #12345g", vec![]),
            ("a#123456 1#123456 é#123456 _#123456 /#123456", vec![]),
            ("##123456 &#123456; #123456a #123456_ #123456/", vec![]),
            ("#123456#123456 #123456& #123456é", vec![]),
            ("# #é12345 #12345é", vec![]),
        ] {
            assert_eq!(found(text), want, "{text:?}");
        }
    }

    #[test]
    fn a_value_is_its_colour() {
        assert_eq!(hex_colors("x #1264A3"), [(2..9, Rgb(0x12, 0x64, 0xa3))]);
    }
}
