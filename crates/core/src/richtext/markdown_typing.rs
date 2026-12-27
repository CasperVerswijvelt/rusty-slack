//! Markdown typed in the field: `*b*`, `_i_`, `~s~` and `` `c` `` turn into the style when
//! the closing marker is typed. `>` at a line start makes the line a quote, three backticks
//! there a code block (docs/reference/slack-ui.md, "Formatting toolbar").

use super::Style;
use std::ops::Range;

/// What to convert: `range` covers both markers, in chars of the text before the caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownConversion {
    pub range: Range<usize>,
    pub style: Style,
}

/// The last typed character is a `>` that starts its line: the line becomes a quote.
pub fn quote_trigger(before_caret: &str) -> bool {
    before_caret.rsplit('\n').next() == Some(">")
}

/// The last typed character is the space after `- `, `* ` or `1. ` at the start of a line,
/// which holds nothing else before the caret: the line becomes a list item. Returns whether
/// the list is numbered and the marker's length in bytes.
pub fn list_trigger(before_caret: &str) -> Option<(bool, usize)> {
    let line = before_caret.rsplit('\n').next()?;
    match line {
        "- " | "* " => Some((false, line.len())),
        "1. " => Some((true, line.len())),
        _ => None,
    }
}

/// The last typed character is the third backtick of a line holding nothing else before the
/// caret: the line becomes a code block.
pub fn fence_trigger(before_caret: &str) -> bool {
    before_caret.rsplit('\n').next() == Some("```")
}

/// The conversion the last typed character completes, if any: it is a closing marker, the
/// nearest same marker earlier on the line opens it at the line start or after whitespace
/// or punctuation, and the text between is not empty and neither starts nor ends with
/// whitespace.
pub fn markdown_trigger(before_caret: &str) -> Option<MarkdownConversion> {
    let chars: Vec<char> = before_caret.chars().collect();
    let close = chars.len().checked_sub(1)?;
    let m = chars[close];
    let mut style = Style::default();
    match m {
        '*' => style.bold = true,
        '_' => style.italic = true,
        '~' => style.strike = true,
        '`' => style.code = true,
        _ => return None,
    }
    let open = chars[..close].iter().rposition(|&c| c == m || c == '\n')?;
    if chars[open] != m || close - open < 2 {
        return None;
    }
    if chars[open + 1].is_whitespace() || chars[close - 1].is_whitespace() {
        return None;
    }
    if open > 0 && chars[open - 1].is_alphanumeric() {
        return None;
    }
    Some(MarkdownConversion {
        range: open..close + 1,
        style,
    })
}

#[cfg(test)]
mod tests {
    use super::list_trigger;

    #[test]
    fn list_markers_start_a_list_only_alone_on_their_line() {
        assert_eq!(list_trigger("- "), Some((false, 2)));
        assert_eq!(list_trigger("line\n* "), Some((false, 2)));
        assert_eq!(list_trigger("1. "), Some((true, 3)));
        for s in ["-", "a - ", "2. ", "1) ", "-  ", "- a ", ""] {
            assert_eq!(list_trigger(s), None, "{s:?}");
        }
    }
}
