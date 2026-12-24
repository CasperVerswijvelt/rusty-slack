//! Typed emoticons: which words convert, what is sent, and the autocomplete staying closed.

use slack_core::autocomplete::{FieldText, trigger};
use slack_core::emoticons::{at_end, edited, note, sent};
use slack_core::{Doc, DocBlock, Inline, Style};

const TABLE: &[(&str, &str)] = &[
    (":) :-) (:", "slightly_smiling_face"),
    (";) ;-)", "wink"),
    (":D :-D", "smile"),
    ("=) =-)", "smiley"),
    (":> :->", "laughing"),
    (":( :-( ):", "disappointed"),
    (":'(", "cry"),
    (">:( >:-(", "angry"),
    (":p :-p :P :-P :b :-b", "stuck_out_tongue"),
    (";p ;-p ;P ;-P ;b ;-b", "stuck_out_tongue_winking_eye"),
    (":o :-o :O :-O", "open_mouth"),
    (":| :-|", "neutral_face"),
    (":/ :-/ :\\ :-\\", "confused"),
    (":* :-*", "kissing_heart"),
    ("<3", "heart"),
    ("</3", "broken_heart"),
    (":o)", "monkey_face"),
];

#[test]
fn each_emoticon_alone_and_after_text() {
    for (words, name) in TABLE {
        for word in words.split(' ') {
            assert_eq!(at_end(word), Some((0..word.len(), *name)), "{word}");
            for before in ["hi ", "one\n", "é\t"] {
                let text = format!("{before}{word}");
                let want = Some((before.len()..text.len(), *name));
                assert_eq!(at_end(&text), want, "{text}");
            }
        }
    }
}

#[test]
fn only_whole_words_convert() {
    for text in [
        "10:30", "http://x", "a:)", "foo:/bar", ":)x", "8)", "C:", "c:", "D:", ":) ", "", "((:",
        "👍:)",
    ] {
        assert_eq!(at_end(text), None, "{text}");
    }
    // The longest wins: `>:(` is not `:(` after a `>`.
    assert_eq!(at_end(">:(").map(|(_, n)| n), Some("angry"));
}

fn text(t: &str) -> Inline {
    Inline::Text {
        text: t.into(),
        style: Style::default(),
    }
}

fn bold(t: &str) -> Inline {
    Inline::Text {
        text: t.into(),
        style: Style {
            bold: true,
            ..Style::default()
        },
    }
}

fn emoji(name: &str) -> Inline {
    Inline::Emoji {
        name: name.into(),
        skin_tone: None,
        style: Style::default(),
    }
}

fn para(i: Vec<Inline>) -> Doc {
    Doc {
        blocks: vec![DocBlock::Paragraph(i)],
    }
}

fn user() -> Inline {
    Inline::User("U1".into(), Style::default())
}

#[test]
fn sending_converts_the_tail() {
    assert_eq!(
        sent(&para(vec![text(":)")])),
        para(vec![emoji("slightly_smiling_face")])
    );
    assert_eq!(
        sent(&para(vec![user(), text(" hi :D")])),
        para(vec![user(), text(" hi "), emoji("smile")])
    );
    // The word before is in another style run.
    assert_eq!(
        sent(&para(vec![bold("hi "), text(":)")])),
        para(vec![bold("hi "), emoji("slightly_smiling_face")])
    );
    let styled = sent(&para(vec![bold("yes ;)")]));
    let Inline::Emoji { style, .. } = &styled_last(&styled) else {
        panic!("{styled:?}");
    };
    assert!(style.bold);
    let list = |i: Vec<Inline>| Doc {
        blocks: vec![DocBlock::List {
            ordered: true,
            indent: 0,
            offset: 0,
            border: false,
            items: vec![vec![text("a :(")], i],
        }],
    };
    assert_eq!(
        sent(&list(vec![text("b <3")])),
        list(vec![text("b "), emoji("heart")])
    );
    let quote = |i| Doc {
        blocks: vec![DocBlock::Quote(i)],
    };
    assert_eq!(
        sent(&quote(vec![text(":P")])),
        quote(vec![emoji("stuck_out_tongue")])
    );
}

fn styled_last(doc: &Doc) -> Inline {
    match &doc.blocks[0] {
        DocBlock::Paragraph(i) => i.last().unwrap().clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn what_is_not_an_emoticon_at_the_end_stays() {
    let code = Inline::Text {
        text: ":)".into(),
        style: Style {
            code: true,
            ..Style::default()
        },
    };
    let link = Inline::Link {
        url: "https://x.test".into(),
        text: Some(":)".into()),
        style: Style::default(),
    };
    let kept = [
        para(vec![text(":) and more")]),
        para(vec![text(":) ")]),
        para(vec![code]),
        para(vec![link]),
        para(vec![user(), text(":)")]),
        para(vec![bold("a"), text(":)")]),
        para(vec![text("/shrug :)")]),
        Doc {
            blocks: vec![DocBlock::code(":)")],
        },
        Doc {
            blocks: vec![
                DocBlock::Paragraph(vec![text("hi :)")]),
                DocBlock::Paragraph(Vec::new()),
            ],
        },
        Doc::default(),
    ];
    for doc in kept {
        assert_eq!(sent(&doc), doc);
    }
}

#[test]
fn an_edit_converts_only_a_tail_that_is_new() {
    let old = para(vec![text("see :)")]);
    let new = para(vec![text("look :)")]);
    assert_eq!(edited(&old, &new), new, "it ended so before");
    let added = para(vec![text("see :) ;)")]);
    assert_eq!(
        edited(&old, &added),
        para(vec![text("see :) "), emoji("wink")])
    );
    assert_eq!(edited(&para(vec![text("see")]), &old), sent(&old));
}

#[test]
fn a_forward_note_converts_as_a_send() {
    assert_eq!(note("look :)"), "look :slightly_smiling_face:");
    assert_eq!(note(">:("), ":angry:");
    assert_eq!(note("10:30"), "10:30");
    assert_eq!(note("/shrug :)"), "/shrug :)");
}

#[test]
fn the_autocomplete_stays_closed_on_an_emoticon() {
    let trig = |t: &str| {
        trigger(&FieldText {
            text: t.into(),
            caret: t.chars().count(),
            in_code: false,
        })
    };
    for t in [":-D", "hi :-D", ":-p", ":-O", ":-b"] {
        assert!(trig(t).is_none(), "{t}");
    }
    for t in [":-Do", ":smi", "(:-D"] {
        assert!(trig(t).is_some(), "{t}");
    }
}
