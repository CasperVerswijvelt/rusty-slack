//! What happens in a rich field as the writer types and pastes: HTML and links from the
//! clipboard, and typed markdown turning into marks. Which text is a link and which markers
//! convert is `slack-core`'s (`pasted_url` and the `*_trigger` functions); this maps the
//! answers onto Rune's field. Lists keep their keys in Rune itself: Enter continues an item and,
//! on an empty one, leaves the list; Tab and Shift+Tab indent and outdent.

use super::{State, format_strip::Field, keys, richtext_edit::holds_block_pill};
use rune::{Block, ClipboardContent, InputCause, KeyEvent, Mark, Tx};
use slack_core::shortcuts::{Held, Key as K};
use slack_core::{Style, fence_trigger, list_trigger, markdown_trigger, pasted_url, quote_trigger};

/// The link address the clipboard holds, when that is all it holds.
pub(super) fn pasted_link(c: &ClipboardContent) -> Option<String> {
    pasted_url(c.text()).or_else(|| c.url().and_then(pasted_url))
}

impl State {
    /// A paste into a rich field: a link address over a selection links it, HTML keeps its
    /// marks, lists and links (Rune flattens what the field has no block for), plain text is
    /// left to the field. True when the paste was taken.
    pub(super) fn paste_rich(&mut self, field: &Field, c: &ClipboardContent) -> bool {
        let Some(edit) = self.field_mut(field) else {
            return false;
        };
        let url = pasted_link(c).filter(|_| !edit.selected().is_empty());
        let taken = match (url, c.html()) {
            (Some(url), _) => {
                edit.set_link(Some(&url));
                true
            }
            (_, Some(html)) => {
                edit.paste_html(html, c.text());
                true
            }
            _ => false,
        };
        if taken && let Field::Composer(id) = field {
            self.draft_edited(id);
        }
        taken
    }

    /// Enter in a code block that is one empty line adds a line in it: Rune would leave the
    /// block, and three backticks then Enter is typed out of habit. True when taken.
    pub(super) fn code_enter(&mut self, field: &Field, ev: &KeyEvent) -> bool {
        let plain_enter = keys::chord(ev)
            .is_some_and(|c| c.key == K::Enter && c.primary != Held::Yes && c.alt != Held::Yes);
        if !plain_enter {
            return false;
        }
        let Some(edit) = self.field_mut(field) else {
            return false;
        };
        let (a, b) = edit.range();
        let code: Vec<_> = edit
            .paragraphs()
            .into_iter()
            .map(|p| (p.block == Block::Code, p.range.clone()))
            .collect();
        let is_code = |n: usize| code.get(n).is_some_and(|(c, _)| *c);
        let alone = code.iter().position(|(_, r)| r.start == a && r.is_empty());
        let alone =
            alone.is_some_and(|n| is_code(n) && !is_code(n + 1) && (n == 0 || !is_code(n - 1)));
        if a != b || !alone {
            return false;
        }
        edit.insert("\n");
        if let Field::Composer(id) = field {
            self.draft_edited(id);
        }
        true
    }

    /// The field was edited: when a typed marker closes a pair (`*b*`, `_i_`, `~s~`, `` `c` ``),
    /// the pair turns into the style. A typed `>` that starts a plain line makes it a quote, three
    /// backticks there a code block, `- `, `* ` or `1. ` a list item.
    /// Pasting, deleting, undo and typing inside code never convert.
    pub(super) fn typed_markdown(&mut self, field: &Field, tx: &mut Tx) {
        self.typed_emoticon(field, tx);
        self.long_paste_edited(field, tx);
        let typed = matches!(
            tx.input_cause(),
            Some(InputCause::Typed | InputCause::ImeCommit)
        );
        // Before any conversion below: the words as they were typed.
        match field {
            Field::Edit => {
                if let Some(e) = &mut self.editing {
                    e.opened.observe(&e.edit, typed);
                }
            }
            Field::Scheduled => {
                if let Some(e) = &mut self.scheduled_edit {
                    e.observe(typed);
                }
            }
            Field::Composer(_) | Field::New => {}
        }
        if !typed {
            return;
        }
        let Some(edit) = self.field_mut(field) else {
            return;
        };
        let (a, b) = edit.range();
        if a != b
            || edit.active_block() == Block::Code
            || edit.has_mark(&Mark::Code)
            || edit.text.get(..a).is_none()
        {
            return;
        }
        let before = &edit.text[..a];
        if edit.active_block() == Block::Paragraph && quote_trigger(before) {
            // One undo step, back to a literal `>`.
            edit.undo_group(|e| {
                e.set_block(Block::Quote);
                e.set_selection(a - 1, a);
                e.insert("");
            });
            return;
        }
        if edit.active_block() == Block::Paragraph
            && let Some((ordered, len)) = list_trigger(before)
        {
            let block = match ordered {
                true => Block::Numbered(0),
                false => Block::Bullet(0),
            };
            // One undo step, back to the typed marker.
            edit.undo_group(|e| {
                e.set_block(block);
                e.set_selection(a - len, a);
                e.insert("");
            });
            return;
        }
        // As the Code block button: not over an element a code line cannot keep.
        if edit.active_block() == Block::Paragraph
            && fence_trigger(before)
            && !holds_block_pill(edit)
        {
            // One undo step, back to the three backticks.
            edit.undo_group(|e| {
                e.set_block(Block::Code);
                e.set_selection(a - 3, a);
                e.insert("");
            });
            return;
        }
        let Some(conv) = markdown_trigger(before) else {
            return;
        };
        let at = |n: usize| before.char_indices().nth(n).map_or(a, |(i, _)| i);
        let (open, close) = (at(conv.range.start), at(conv.range.end - 1));
        if edit.pills().any(|(r, _)| r.start < a && open < r.end) {
            return;
        }
        // Markers are one byte: the closing one goes first so the opening offset holds.
        edit.set_selection(close, close + 1);
        edit.insert("");
        edit.set_selection(open, open + 1);
        edit.insert("");
        edit.set_selection(open, close - 1);
        let mark = mark_of(conv.style);
        edit.set_mark(mark.clone());
        // Typing goes on outside the style.
        edit.set_caret(close - 1);
        if edit.has_mark(&mark) {
            edit.toggle_mark(mark);
        }
        if let Field::Composer(id) = field {
            self.draft_edited(id);
        }
    }
}

/// The mark of the one style a marker pair gives.
fn mark_of(s: Style) -> Mark {
    if s.bold {
        Mark::Bold
    } else if s.italic {
        Mark::Italic
    } else if s.strike {
        Mark::Strike
    } else if s.underline {
        Mark::Underline
    } else {
        Mark::Code
    }
}
