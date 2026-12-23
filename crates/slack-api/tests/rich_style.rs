//! The style of mentions and emoji survives reading and writing a `rich_text` element.

use serde_json::{Value, json};
use slack_api::RichTextInline;

fn elements() -> [Value; 5] {
    [
        json!({"type": "user", "user_id": "U1"}),
        json!({"type": "channel", "channel_id": "C1"}),
        json!({"type": "usergroup", "usergroup_id": "S1"}),
        json!({"type": "broadcast", "range": "here"}),
        json!({"type": "emoji", "name": "wave", "unicode": "1f44b"}),
    ]
}

fn round_trip(v: &Value) -> Value {
    let read: RichTextInline = serde_json::from_value(v.clone()).unwrap();
    assert!(!matches!(read, RichTextInline::Other(_)), "{v}");
    serde_json::to_value(read).unwrap()
}

#[test]
fn every_variant_keeps_every_style() {
    let styles = [
        json!({"bold": true}),
        json!({"italic": true}),
        json!({"strike": true}),
        json!({"underline": true}),
        json!({"bold": true, "italic": true, "strike": true}),
    ];
    for element in elements() {
        for style in &styles {
            let mut styled = element.clone();
            styled["style"] = style.clone();
            assert_eq!(round_trip(&styled), styled);
        }
    }
}

#[test]
fn an_unstyled_element_writes_no_style_key() {
    for element in elements() {
        assert_eq!(round_trip(&element), element);
        // Read-only flags alone are no style.
        let mut marked = element.clone();
        marked["style"] = json!({"highlight": true, "unlink": true});
        assert_eq!(round_trip(&marked), element);
    }
}
