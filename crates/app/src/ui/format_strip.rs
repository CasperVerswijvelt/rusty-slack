//! The formatting strip over a rich composer, the formatting shortcuts and the look of the rich
//! field. The strip and the chords only drive Rune's marks and blocks; the document they make is
//! read back by `richtext_edit`.

use super::keys;
use super::{
    Pane, State,
    clickable::roomy_inner,
    composer::separator,
    fit::measured,
    icons,
    motion::Motion,
    richtext_edit::{doc_from_edit, edit_from_doc, holds_block_pill},
    theme::*,
    tooltip,
};
use rune::{
    Block, CodeBlockStyle, El, Icon, KeyEvent, Mark, PillStyle, RichStyle, TextEdit, Tx, el, icon,
    row,
};
use slack_core::shortcuts::{self, Action, BoxAction, FormatKey, Platform, ToolkitAction};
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

/// One slot of the strip: its key name, glyph, what it does and its label.
type Slot = (&'static str, &'static Icon, Format, &'static str);

/// The strip in its groups 4|3|3 (slack-ui.md "Composer (channel)"). Slack's paragraph styles
/// and divider are left out: ordinary messages must not send those blocks
/// (slack-web-api.md, `rich_text_headers_and_dividers`).
static STRIP: [&[Slot]; 3] = [
    &[
        ("bold", &icons::BOLD, Format::Bold, "Bold"),
        ("italic", &icons::ITALIC, Format::Italic, "Italic"),
        (
            "underline",
            &icons::UNDERLINE,
            Format::Underline,
            "Underline",
        ),
        ("strike", &icons::STRIKE, Format::Strike, "Strikethrough"),
    ],
    &[
        ("link", &icons::LINK, Format::Link, "Link"),
        (
            "ordered",
            &icons::LIST_ORDERED,
            Format::Ordered,
            "Numbered list",
        ),
        (
            "bullet",
            &icons::LIST_BULLET,
            Format::Bullet,
            "Bulleted list",
        ),
    ],
    &[
        ("quote", &icons::QUOTE, Format::Quote, "Quote"),
        ("code", &icons::CODE, Format::Code, "Code"),
        (
            "code-block",
            &icons::CODE_BLOCK,
            Format::CodeBlock,
            "Code block",
        ),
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

/// What a button is pressed on beyond its glyph, to make 24 pt.
const STRIP_GROW: f32 = z(1.5);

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
                    // The tooltip names it and shows the chord as keycaps.
                    let action = action_of(*format);
                    let keys = shortcuts::keycaps(Platform::here(), action);
                    let chord = shortcuts::label(Platform::here(), action);
                    let (name_, label) = (*label, format!("{label} ({chord})"));
                    let key = format!("{pre}format-{name}");
                    let on = format.active(edit);
                    let target = row()
                        .key(key.clone())
                        .role("button")
                        .label(label)
                        .checked(on);
                    let drawn = row()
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
                    let target = tooltip::tip(target, name_, keys);
                    let field = field.clone();
                    let f = *format;
                    let b = roomy_inner(
                        target,
                        drawn,
                        (STRIP_GROW, STRIP_GROW),
                        0.0,
                        t.hover_pane,
                        Some(move |s: &mut State, tx: &mut Tx| {
                            s.format_clicked(pane, &field, f, tx)
                        }),
                    );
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
pub(super) fn shortcut(ev: &KeyEvent, tx: &Tx) -> Option<Shortcut> {
    let Some(BoxAction::Format(key)) = keys::box_action(ev, tx) else {
        return None;
    };
    Some(match key {
        FormatKey::CodeBlock => Shortcut::Format(Format::CodeBlock),
        FormatKey::Strike => Shortcut::Format(Format::Strike),
        FormatKey::Code => Shortcut::Format(Format::Code),
        FormatKey::Ordered => Shortcut::Format(Format::Ordered),
        FormatKey::Bullet => Shortcut::Format(Format::Bullet),
        FormatKey::Quote => Shortcut::Format(Format::Quote),
        FormatKey::Markdown => Shortcut::Markdown,
        FormatKey::Link => Shortcut::Link,
    })
}

/// The table's action for `f`, for its tooltip.
fn action_of(f: Format) -> Action {
    let key = |k| Action::Box(BoxAction::Format(k));
    match f {
        Format::Bold => Action::Toolkit(ToolkitAction::Bold),
        Format::Italic => Action::Toolkit(ToolkitAction::Italic),
        Format::Underline => Action::Toolkit(ToolkitAction::Underline),
        Format::Strike => key(FormatKey::Strike),
        Format::Link => key(FormatKey::Link),
        Format::Ordered => key(FormatKey::Ordered),
        Format::Bullet => key(FormatKey::Bullet),
        Format::Quote => key(FormatKey::Quote),
        Format::Code => key(FormatKey::Code),
        Format::CodeBlock => key(FormatKey::CodeBlock),
    }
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
        if self.code_enter(field, ev) {
            return true;
        }
        let Some(sc) = shortcut(ev, tx) else {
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
        if sc == Shortcut::Markdown {
            match field {
                Field::Edit => {
                    if let Some(e) = &mut self.editing {
                        e.opened.relabel(&e.edit);
                    }
                }
                Field::Scheduled => {
                    if let Some(e) = &mut self.scheduled_edit {
                        e.relabel();
                    }
                }
                Field::Composer(_) | Field::New => {}
            }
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
                self.conv_ui_mut(pane).msg_focus = None;
                if let Some(e) = self.field_mut(field) {
                    e.focused = true;
                }
            }
            Field::Composer(_) | Field::New => self.focus_composer(pane),
        }
    }

    /// Whether the strips show: the run's choice, except in a low window, where they are away
    /// until Aa asks.
    pub(super) fn strip_shown(&self) -> bool {
        if self.frame.low.get().strip {
            self.frame.low_strip_shown
        } else {
            !self.strip_hidden
        }
    }

    /// Aa: shows or hides the strip. Kept for the run, for every composer and edit box; in a low
    /// window only while it is low.
    pub(super) fn toggle_strip(&mut self, pane: Pane, field: &Field, tx: &mut Tx) {
        if self.frame.low.get().strip {
            self.frame.low_strip_shown = !self.frame.low_strip_shown;
        } else {
            self.strip_hidden = !self.strip_hidden;
        }
        self.fold_turns(FOLD, tx);
        // What has no `frame_motion` of its own, the rows above among it, moves with the box.
        tx.motion_curve(Motion::size(Motion::MEDIUM));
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
