use super::*;

struct Names;

impl NameLookup for Names {
    fn user(&self, id: &str) -> Option<String> {
        (id == "U1").then(|| "ada".into())
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
}

/// A span, short: its marks, then its words.
fn short(span: &Span) -> String {
    let marked = |text: &str, s: &TextStyle| {
        let marks = [
            (s.bold, "b"),
            (s.italic, "i"),
            (s.strike, "s"),
            (s.code, "c"),
        ];
        let marks: String = marks.iter().filter(|m| m.0).map(|m| m.1).collect();
        match marks.is_empty() {
            true => text.to_string(),
            false => format!("{marks}:{text}"),
        }
    };
    match span {
        Span::Text { text, style } => marked(text, style),
        Span::Link { url, text, .. } => format!("link:{text}>{url}"),
        Span::CodeBlock(code) => format!("code:{code}"),
        Span::QuoteStart => "[".into(),
        Span::QuoteEnd => "]".into(),
        Span::UserMention { name, .. } => format!("@{name}"),
        other => format!("{other:?}"),
    }
}

fn shape(text: &str) -> Vec<String> {
    (parse(text, &Names).into_iter())
        .flat_map(|p| match p {
            Piece::Said(s) => s.iter().map(short).collect(),
            Piece::Header(s) => vec![format!("H:{}", s.iter().map(short).collect::<String>())],
            Piece::Divider => vec!["---".into()],
            Piece::Table { rows, aligns } => vec![format!(
                "T{aligns:?}:{:?}",
                rows.iter()
                    .map(|r| r.iter().map(|c| c.iter().map(short).collect()).collect())
                    .collect::<Vec<Vec<String>>>()
            )],
        })
        .collect()
}

#[test]
fn emphasis_nests() {
    assert_eq!(
        shape("**a _b_ c** ***d*** ~~e~~ __f__ snake_case_name"),
        [
            "b:a ",
            "bi:b",
            "b: c",
            " ",
            "bi:d",
            " ",
            "s:e",
            " ",
            "b:f",
            " snake_case_name"
        ]
    );
}

#[test]
fn lists_nest_count_from_their_start_and_tick() {
    let text = "3. c\n4. d\n    - e\n      - f\n5. g\n\n- [ ] open\n- [x] done";
    assert_eq!(
        shape(text),
        ["3. c\n4. d\n    • e\n        • f\n5. g\n☐ open\n☑ done"]
    );
}

#[test]
fn blocks_become_their_pieces() {
    assert_eq!(
        shape("## Head\n> one\n> two\n\n---\n```rust\nlet a;\n```"),
        ["H:Head", "[", "one\ntwo", "]", "---", "code:let a;"]
    );
}

#[test]
fn a_table_has_cells_and_alignment() {
    assert_eq!(
        shape("| a | b |\n|:--|--:|\n| `x|y` |\n| p\\|q | **r** | extra |"),
        ["T[Left, Right]:[[\"a\", \"b\"], [\"`x\", \"y`\"], [\"p|q\", \"b:r\"]]"]
    );
}

#[test]
fn code_keeps_its_markers() {
    assert_eq!(
        shape("`**a** [b](https://e.com) <@U1>` and\n```\n# no\n- **x**\n```"),
        [
            "c:**a** [b](https://e.com) <@U1>",
            " and\n",
            "code:# no\n- **x**"
        ]
    );
}

#[test]
fn unclosed_markers_stay_as_text() {
    for text in [
        "**a",
        "a ` b",
        "[a](https://e.com",
        "```\nopen",
        "~~a",
        "_a*",
        "<@U1",
    ] {
        assert_eq!(shape(text).concat(), text, "{text:?}");
    }
}

#[test]
fn what_is_unknown_keeps_its_text() {
    for text in [
        "<div>x</div>",
        "Term\n: definition[^1]",
        "```\n```",
        "#tag",
        ">",
        "| a |",
        "2 * 3 * 4",
    ] {
        assert_eq!(shape(text).concat(), text, "{text:?}");
    }
    assert_eq!(shape(r"\*not bold\* \# x"), ["*not bold* # x"]);
}

#[test]
fn links_open_only_the_usual_schemes() {
    assert_eq!(
        shape(
            "[a](https://e.com/(x)) ![logo](https://e.com/l.png) [b](javascript:alert(1)) <file:///x|c>"
        ),
        [
            "link:a>https://e.com/(x)",
            " ",
            "link:logo>https://e.com/l.png",
            " b c"
        ]
    );
}

#[test]
fn slack_tokens_resolve() {
    assert_eq!(shape("hi <@U1>"), ["hi ", "@ada"]);
}

#[test]
fn as_text_it_reads_as_mrkdwn() {
    assert_eq!(
        mrkdwn("# T\n**a** <b> [c](https://e.com) <@U1>\n| x | y |\n|---|---|\n| 1 | 2 |"),
        "T\n*a* &lt;b&gt; <https://e.com|c> <@U1>\nx | y\n1 | 2"
    );
}

#[test]
fn hostile_input_ends() {
    for unit in [
        "*a ",
        "_a* ",
        "[",
        "[a](",
        "`",
        "<",
        "<@",
        ":a",
        "> ",
        "- ",
        "```x\n",
        "|\n",
        "a*_~~",
        "![",
        "1. a\n",
        "    - a\n",
    ] {
        let text = unit.repeat(40_000 / unit.len());
        assert!(!parse(&text, &Names).is_empty(), "{unit:?}");
    }
}

/// What no run of the same opening may make quadratic: the reading ahead stays within a
/// bound per character.
#[test]
fn hostile_input_reads_ahead_a_bounded_amount() {
    let nested = |unit: &str| unit.repeat(8_000) + &")".repeat(8_000);
    for text in [">\n".repeat(20_000), nested("[](x"), nested("[a](b c ")] {
        STEPS.with(|s| s.set(0));
        assert!(!parse(&text, &Names).is_empty());
        let steps = STEPS.with(|s| s.get());
        assert!(steps < text.len() * 64, "{steps} for {:?}", &text[..8]);
    }
}

#[test]
fn an_image_in_a_link_label_shows_its_alt_text() {
    assert_eq!(
        shape("[![Build](https://e.com/b.svg)](https://ci.example) [![a](x) b](https://e.com)"),
        [
            "link:Build>https://ci.example",
            " ",
            "link:a b>https://e.com"
        ]
    );
}

#[test]
fn a_backslash_that_ends_the_text_stays() {
    for text in [r"C:\temp\", "\\", "- a\\"] {
        let shown = text.replace("- ", "• ");
        assert_eq!(shape(text).concat(), shown, "{text:?}");
    }
    // One before a line break is still a hard break.
    assert_eq!(shape("a\\\nb").concat(), "a\nb");
}
