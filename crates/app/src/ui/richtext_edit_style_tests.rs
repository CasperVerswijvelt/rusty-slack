//! Styled mentions and emoji through the edit box.

use super::*;
use serde_json::{Value, json};
use slack_core::{CustomEmoji, edit_doc};

fn elements() -> [Value; 5] {
    [
        json!({"type": "user", "user_id": "U1"}),
        json!({"type": "channel", "channel_id": "C1"}),
        json!({"type": "usergroup", "usergroup_id": "S1"}),
        json!({"type": "broadcast", "range": "here"}),
        json!({"type": "emoji", "name": "wave", "unicode": "1f44b"}),
    ]
}

fn message(element: &Value) -> Value {
    json!([{"type": "rich_text", "elements": [
        {"type": "rich_text_section", "elements": [{"type": "text", "text": "a "}, element]}
    ]}])
}

/// The field an edit of `blocks` opens.
fn opened(blocks: &Value) -> TextEdit {
    let doc = edit_doc(blocks.as_array().unwrap(), "");
    edit_from_doc(&doc, &PillNames::default())
}

fn sent(edit: &TextEdit) -> Value {
    serde_json::to_value(doc_from_edit(edit).to_blocks(&CustomEmoji::default())).unwrap()
}

#[test]
fn an_untouched_mention_is_saved_with_the_style_it_had() {
    for element in elements() {
        for style in ["bold", "italic", "strike", "underline"] {
            let mut styled = element.clone();
            styled["style"] = json!({ style: true });
            let blocks = message(&styled);
            assert_eq!(sent(&opened(&blocks)), blocks, "{style}");
        }
        // Unstyled: no style key.
        let blocks = message(&element);
        assert_eq!(sent(&opened(&blocks)), blocks);
    }
}

/// A new message: the format button on a selection with a mention pill in it.
#[test]
fn a_mention_bolded_in_the_composer_is_sent_bold() {
    let mut edit = empty_edit();
    edit.insert("a ");
    edit.insert_pill(format!("{USER}U1"), "@Annie");
    edit.set_selection(2, edit.text.len());
    edit.toggle_mark(Mark::Bold);
    assert_eq!(
        sent(&edit),
        message(&json!({"type": "user", "user_id": "U1", "style": {"bold": true}}))
    );
}
