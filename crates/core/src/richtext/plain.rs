//! A document as plain text, to read and to copy.

use super::{Doc, DocBlock, Inline, Out, group_lists};

impl Doc {
    /// Every character of the document, lines kept: typed markers stay, formatting goes, a
    /// link's label has its URL after it. `name` words a mention, an emoji and what this
    /// client does not edit.
    pub(crate) fn to_plain(&self, name: impl Fn(&Inline) -> String) -> String {
        let line = |inlines: &[Inline]| -> String {
            let word = |i: &Inline| match i {
                Inline::Text { text, .. } => text.clone(),
                Inline::Link { url, text, .. } => match text {
                    Some(label) if label != url => format!("{label} ({url})"),
                    _ => url.clone(),
                },
                other => name(other),
            };
            inlines.iter().map(word).collect()
        };
        let mut lines: Vec<String> = Vec::new();
        for out in group_lists(self.trimmed()) {
            match out {
                Out::List(run) => {
                    for (n, item) in run.items.iter().enumerate() {
                        let quote = if run.border { "> " } else { "" };
                        let indent = "    ".repeat(run.indent.into());
                        let mark = match run.ordered {
                            true => format!("{}. ", u64::from(run.offset) + n as u64 + 1),
                            false => "• ".into(),
                        };
                        lines.push(format!("{quote}{indent}{mark}{}", line(item)));
                    }
                }
                Out::Block(DocBlock::Paragraph(inlines)) => lines.push(line(inlines)),
                Out::Block(DocBlock::Quote(inlines)) => lines.push(format!("> {}", line(inlines))),
                Out::Block(DocBlock::Code { text, .. }) => lines.push(text.clone()),
                Out::Block(DocBlock::Other(v)) => lines.push(name(&Inline::Other(v.clone()))),
                Out::Block(DocBlock::List { .. }) => unreachable!("lists are grouped"),
            }
        }
        lines.join("\n")
    }
}
