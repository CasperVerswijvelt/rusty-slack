//! The formatting strip over a rich composer, the formatting shortcuts and the look of the rich
//! field. The strip and the chords only drive Rune's marks and blocks; the document they make is
//! read back by `richtext_edit`.

use super::{
    Pane, State,
    clickable::{DISABLED, clickable},
    composer::separator,
    fit::measured,
    icons,
    motion::Motion,
    richtext_edit::{doc_from_edit, edit_from_doc, holds_block_pill},
    theme::*,
    tooltip,
};
use rune::{
    Block, CodeBlockStyle, El, Icon, Key, KeyEvent, Mark, PillStyle, RichStyle, TextEdit, Tx, el,
    icon, row,
};
use std::time::Duration;

/// A mark or block the strip and the chords toggle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Format {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Ordered,
    Bullet,
    Quote,
    CodeBlock,
    /// Opens the link dialog; active on a link.
    Link,
}

impl Format {
    fn apply(self, e: &mut TextEdit) {
        match self {
            Format::Bold => e.toggle_mark(Mark::Bold),
            Format::Italic => e.toggle_mark(Mark::Italic),
            Format::Underline => e.toggle_mark(Mark::Underline),
            Format::Strike => e.toggle_mark(Mark::Strike),
            Format::Code => e.toggle_mark(Mark::Code),
            Format::Ordered => e.toggle_block(Block::Numbered(0)),
            Format::Bullet => e.toggle_block(Block::Bullet(0)),
            Format::Quote => e.toggle_block(Block::Quote),
            // A code line holds plain text: the pill of an unsupported block would turn into its
            // label, so a selection holding one stays as it is.
            Format::CodeBlock if holds_block_pill(e) => {}
            Format::CodeBlock => e.toggle_block(Block::Code),
            // The dialog is opened by the caller: it needs the window.
            Format::Link => {}
        }
    }

    /// Whether the caret or the whole selection has it.
    fn active(self, e: &TextEdit) -> bool {
        let kind = e.active_block();
        match self {
            Format::Bold => e.has_mark(&Mark::Bold),
            Format::Italic => e.has_mark(&Mark::Italic),
            Format::Underline => e.has_mark(&Mark::Underline),
            Format::Strike => e.has_mark(&Mark::Strike),
            Format::Code => e.has_mark(&Mark::Code),
            Format::Ordered => matches!(kind, Block::Numbered(_)),
            Format::Bullet => matches!(kind, Block::Bullet(_)),
            Format::Quote => kind == Block::Quote,
            Format::CodeBlock => kind == Block::Code,
            Format::Link => e.active_link().is_some(),
        }
    }
}

/// One slot of the strip: its key name, glyph, what it does (`None`: not built yet) and its label
/// with the shortcut.
type Slot = (&'static str, &'static Icon, Option<Format>, &'static str);

/// The strip in its groups 5|3|4, 12 icons (slack-ui.md "Composer (channel)"). Paragraph
/// styles and the divider block are not built yet: they render disabled. The paragraph icon
/// carries a small chevron.
static STRIP: [&[Slot]; 3] = [
    &[
        ("bold", &icons::BOLD, Some(Format::Bold), "Bold (⌘B)"),
        (
            "italic",
            &icons::ITALIC,
            Some(Format::Italic),
            "Italic (⌘I)",
        ),
        (
            "underline",
            &icons::UNDERLINE,
            Some(Format::Underline),
            "Underline (⌘U)",
        ),
        (
            "strike",
            &icons::STRIKE,
            Some(Format::Strike),
            "Strikethrough (⌘⇧X)",
        ),
        ("paragraph", &icons::PARAGRAPH, None, "Paragraph styles"),
    ],
    &[
        ("link", &icons::LINK, Some(Format::Link), "Link (⌘⇧U)"),
        (
            "ordered",
            &icons::LIST_ORDERED,
            Some(Format::Ordered),
            "Numbered list (⌘⇧7)",
        ),
        (
            "bullet",
            &icons::LIST_BULLET,
            Some(Format::Bullet),
            "Bulleted list (⌘⇧8)",
        ),
    ],
    &[
        ("quote", &icons::QUOTE, Some(Format::Quote), "Quote (⌘⇧9)"),
        ("code", &icons::CODE, Some(Format::Code), "Code (⌘⇧C)"),
        (
            "code-block",
            &icons::CODE_BLOCK,
            Some(Format::CodeBlock),
            "Code block (⌘⌥⇧C)",
        ),
        ("divider", &icons::DIVIDER, None, "Divider"),
    ],
];

/// The element key prefix of `field`'s strip and buttons: the pane's for a composer.
pub(super) fn scope(pane: Pane, field: &Field) -> &'static str {
    match field {
        Field::Composer(_) | Field::New => pane.prefix(),
        Field::Edit => "edit-",
        Field::Scheduled => "scheduled-edit-",
    }
}

/// The strip's id among the folds on the move (`folds.rs`).
pub(super) const FOLD: &str = "strip";

/// The strip of `field` in `pane`, drawn from `edit`'s active marks and block. `active` is
/// whether its box is in use; otherwise the strip is muted.
pub(super) fn strip(
    s: &State,
    t: &Theme,
    pane: Pane,
    field: &Field,
    edit: &TextEdit,
    active: bool,
) -> El {
    let pre = scope(pane, field);
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    // A narrow box builds only the icons that fit, from the left. A separator travels with the
    // icon after it.
    let mut items: Vec<(String, El)> = Vec::new();
    let row_key = format!("{pre}strip");
    let r = measured(row(), row_key.clone())
        .key(row_key.clone())
        .w_full()
        .h(COMPOSER_STRIP_H)
        .pl(COMPOSER_STRIP_PAD_L)
        .pr(COMPOSER_INSET)
        .items_start()
        .clip_soft(0.0)
        // Muted until the composer is in use, then back to full over `SHORT`.
        .opacity(if active { 1.0 } else { COMPOSER_STRIP_MUTED })
        .opacity_motion(fade);
    for (i, group) in STRIP.iter().enumerate() {
        items.extend(
            group
                .iter()
                .enumerate()
                .map(|(j, (name, glyph, format, label))| {
                    // "Bold (⌘B)": the tooltip names it and shows the chord as keycaps.
                    let (name_, keys) = label
                        .split_once(" (")
                        .map_or((*label, ""), |(n, k)| (n, k.trim_end_matches(')')));
                    let label = if keys.is_empty() {
                        name_.to_string()
                    } else {
                        format!("{name_} ({})", tooltip::chord_label(keys))
                    };
                    let key = format!("{pre}format-{name}");
                    let on = format.is_some_and(|f| f.active(edit));
                    let mut b = row()
                        .key(key.clone())
                        .role("button")
                        .label(label)
                        .center_y()
                        // The active fill reaches past the glyph without changing the layout.
                        .child(
                            el().key(format!("{key}-on"))
                                .pin(Some(-4.0), Some(-4.0), Some(-4.0), Some(-4.0))
                                .radius(TOOLBAR_BUTTON_RADIUS)
                                .fill(t.strip_active)
                                .opacity(if on { 1.0 } else { 0.0 })
                                .opacity_motion(fade),
                        )
                        .child(icon(glyph, COMPOSER_STRIP_ICON).color(if on {
                            t.text_strong
                        } else {
                            t.text_secondary
                        }));
                    if *name == "paragraph" {
                        b = b.child(
                            icon(&icons::CHEVRON_DOWN, COMPOSER_STRIP_CHEVRON)
                                .color(t.text_secondary),
                        );
                    }
                    let b = tooltip::tip(b, name_, keys);
                    let field = field.clone();
                    let b = match format {
                        Some(f) => {
                            let f = *f;
                            clickable(
                                b,
                                t.hover_pane,
                                Some(move |s: &mut State, tx: &mut Tx| {
                                    s.format_clicked(pane, &field, f, tx)
                                }),
                            )
                        }
                        None => clickable(b, t.hover_pane, DISABLED),
                    };
                    let lead = (i > 0 && j == 0).then(|| separator(t));
                    let item = row()
                        .h(COMPOSER_STRIP_H)
                        .center_y()
                        .gap(COMPOSER_STRIP_GAP)
                        .pr(COMPOSER_STRIP_GAP)
                        .children(lead)
                        .child(b);
                    (format!("{pre}strip-item-{name}"), item)
                }),
        );
    }
    let room = s.fit.get(&row_key) - COMPOSER_STRIP_PAD_L - COMPOSER_INSET;
    let avail = if room > 0.0 { room } else { 0.0 };
    let keys: Vec<&str> = items.iter().map(|(k, _)| k.as_str()).collect();
    let shown = s.fit.leading(&keys, 0.0, avail);
    r.children(items.into_iter().take(shown).map(|(k, e)| measured(e, k)))
}

/// Which rich field a shortcut or a button acts on.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Field {
    /// The composer of a conversation or thread, by its key.
    Composer(String),
    /// The New message pane's composer.
    New,
    /// The inline edit of a message.
    Edit,
    /// The inline edit of a scheduled message.
    Scheduled,
}

/// What a formatting chord does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shortcut {
    Format(Format),
    /// Cmd+Shift+F: the field's text read as mrkdwn.
    Markdown,
    /// Cmd+Shift+U: the link dialog.
    Link,
}

/// The chord of `ev`, if it is one of ours. Cmd+B, I and U are Rune's own.
pub(super) fn shortcut(ev: &KeyEvent) -> Option<Shortcut> {
    let Key::Command(c) = ev.key else {
        return None;
    };
    let m = ev.mods;
    if !m.cmd || !m.shift {
        return None;
    }
    let c = c.to_ascii_lowercase();
    Some(match (m.alt, c) {
        (true, 'c') => Shortcut::Format(Format::CodeBlock),
        (true, _) => return None,
        (false, 'x') => Shortcut::Format(Format::Strike),
        (false, 'c') => Shortcut::Format(Format::Code),
        // Shifted digits arrive as the digit or as the symbol on its key.
        (false, '7' | '&') => Shortcut::Format(Format::Ordered),
        (false, '8' | '*') => Shortcut::Format(Format::Bullet),
        (false, '9' | '(') => Shortcut::Format(Format::Quote),
        (false, 'f') => Shortcut::Markdown,
        (false, 'u') => Shortcut::Link,
        _ => return None,
    })
}

impl State {
    pub(super) fn field_mut(&mut self, field: &Field) -> Option<&mut TextEdit> {
        match field {
            Field::Composer(id) => Some(self.composer_mut(id)),
            Field::New => self.new_msg.as_mut().map(|n| &mut n.text),
            Field::Edit => self.editing.as_mut().map(|e| &mut e.edit),
            Field::Scheduled => self.scheduled_edit.as_mut().map(|e| &mut e.edit),
        }
    }

    /// Runs the chord of `ev` on `field`; true when it was one.
    pub(super) fn formatting_key(&mut self, field: &Field, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(sc) = shortcut(ev) else {
            return false;
        };
        if sc == Shortcut::Link {
            self.open_link_dialog(field.clone(), tx);
            return true;
        }
        let names = self.view.pill_names.clone();
        let Some(edit) = self.field_mut(field) else {
            return false;
        };
        match sc {
            Shortcut::Format(f) => f.apply(edit),
            Shortcut::Markdown => {
                let focused = edit.focused;
                *edit = edit_from_doc(&doc_from_edit(edit).apply_markdown(), &names);
                edit.focused = focused;
            }
            Shortcut::Link => {}
        }
        if let Field::Composer(id) = field {
            self.draft_edited(id);
        }
        true
    }

    /// A strip button: toggles `f` and gives the focus back to the field.
    fn format_clicked(&mut self, pane: Pane, field: &Field, f: Format, tx: &mut Tx) {
        if f == Format::Link {
            self.open_link_dialog(field.clone(), tx);
            return;
        }
        if let Some(edit) = self.field_mut(field) {
            f.apply(edit);
        }
        if let Field::Composer(id) = field {
            self.draft_edited(id);
        }
        self.focus_field(pane, field);
    }

    /// The focus goes to `field`: an edit box or a composer.
    pub(super) fn focus_field(&mut self, pane: Pane, field: &Field) {
        match field {
            Field::Edit | Field::Scheduled => {
                self.msg_focus = None;
                if let Some(e) = self.field_mut(field) {
                    e.focused = true;
                }
            }
            Field::Composer(_) | Field::New => self.focus_composer(pane),
        }
    }

    /// Aa: shows or hides the strip. Kept for the run, for every composer and edit box.
    pub(super) fn toggle_strip(&mut self, pane: Pane, field: &Field, tx: &mut Tx) {
        self.strip_hidden = !self.strip_hidden;
        self.fold_turns(FOLD, tx);
        self.focus_field(pane, field);
    }
}

/// Colours of the rich field from the theme: code, links, quotes and pills.
pub(super) fn rich_look(field: El, t: &Theme) -> El {
    let style = RichStyle {
        code_fg: Some(t.code_text),
        code_bg: t.code_fill,
        code_block_bg: t.code_block_fill,
        link: t.link,
        quote_bar: t.quote_bar,
        marker: None,
    };
    let (link, clear) = (t.link, rune::Color::TRANSPARENT);
    field
        .rich_style(style)
        .code_block_style(CodeBlockStyle::new().padding(COMPOSER_CODE_PAD_X, COMPOSER_CODE_PAD_Y))
        .pill_style(move |id| {
            // An emoji pill is its glyph, bare. A mention is a tinted link.
            if id.starts_with(super::richtext_edit::EMOJI) {
                PillStyle::new().bg(clear)
            } else {
                PillStyle::new().bg(link.alpha(0.15)).fg(link)
            }
        })
}
