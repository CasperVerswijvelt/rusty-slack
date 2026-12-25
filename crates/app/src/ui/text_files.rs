//! A text file or snippet in a message (D10, D11): the file card's head over Slack's first
//! lines in a monospace box. Core decides the lines, the labels and what can be pressed
//! ([`TextPreview`]); this draws them and eases the row when its height changes.

use super::{
    Pane, State,
    attachments::CARD_MAX_W,
    clickable::{clickable, waiting},
    files::{CARD_GAP, CARD_RADIUS, head, text_viewer},
    theme::*,
    thread,
};
use rune::{Cursor, El, TextStyle, Tx, col, el, row, text};
use slack_core::{Command, FileRow, MessageRow, TextFilesCommand, TextPreview, ViewState};
use std::sync::Arc;

const FONT: f32 = z(12.0);
const LINE_H: f32 = z(18.0);
const PAD_X: f32 = z(12.0);
const PAD_Y: f32 = z(8.0);

/// The text of `f` when its message shows lines: without them the file is a plain card.
pub(super) fn preview(f: &FileRow) -> Option<&TextPreview> {
    f.text
        .as_ref()
        .filter(|p| p.expanded || !p.lines.is_empty())
}

pub(super) fn card(
    s: &State,
    m: &MessageRow,
    f: &FileRow,
    p: &TextPreview,
    t: &Theme,
    pane: Pane,
) -> El {
    let prefix = pane.prefix();
    let viewer = text_viewer(s, m, f, pane);
    let cursor = match viewer {
        Some(_) => Cursor::Pointer,
        None => Cursor::Text,
    };
    let lines = p.lines.iter().enumerate().map(|(i, line)| {
        row().h(LINE_H).w_full().min_w(0.0).child(
            text(line.clone())
                .key(format!("{prefix}snippet-line-{}-{i}", f.id))
                .font(TextStyle::new(FONT, 400.0).mono().lh(LINE_H))
                .color(t.text_strong)
                .nowrap()
                .truncate()
                .selectable(true)
                .selection_color(t.text_selection)
                .cursor(cursor),
        )
    });
    let body = col()
        .key(format!("{prefix}snippet-box-{}", f.id))
        .w_full()
        .px(PAD_X)
        .py(PAD_Y)
        .fill(t.code_block_fill)
        .children(lines);
    // A click on the lines is one on the head; a drag over them selects.
    let body = match viewer {
        Some(v) => {
            let back = format!("{prefix}file-open-{}", f.id);
            let open = move |s: &mut State, tx: &mut Tx| {
                s.open_listed_viewer(v.clone(), back.clone(), tx);
            };
            clickable(body, t.row_hover, Some(open)).focusable(false)
        }
        None => body,
    };
    col()
        .key(format!("file-{}", f.id))
        .w_full()
        .max_w(CARD_MAX_W)
        .my(CARD_GAP)
        .radius(CARD_RADIUS)
        .clip_rounded(CARD_RADIUS)
        .border(HAIRLINE, t.divider)
        .child(head(s, m, f, t, pane))
        .child(el().w_full().h(HAIRLINE).fill(t.divider))
        .child(body)
        .children(controls(s, m, f, p, t, pane))
}

/// Under the lines: why expanding failed, the button, and the way to the rest of a long file.
fn controls(
    s: &State,
    m: &MessageRow,
    f: &FileRow,
    p: &TextPreview,
    t: &Theme,
    pane: Pane,
) -> Option<El> {
    if p.more_label.is_none() && p.footer.is_none() {
        return None;
    }
    let prefix = pane.prefix();
    let words = |label: String, color| {
        text(label)
            .font(TextStyle::new(SECONDARY_FONT, 600.0))
            .color(color)
    };
    let button = |key: String, label: String| {
        row()
            .key(key)
            .role("button")
            .label(label.clone())
            .px(z(4.0))
            .py(z(2.0))
            .radius(z(3.0))
            .child(words(label, t.link))
    };
    let more = p.more_label.clone().map(|label| {
        let key = format!("{prefix}text-more-{}", f.id);
        if p.loading {
            return waiting(button(key, "Loading…".into()));
        }
        let label = if p.error.is_some() {
            "Retry".into()
        } else {
            label
        };
        let command = Command::TextFiles(if p.expanded {
            TextFilesCommand::Fold {
                file_id: f.id.clone(),
            }
        } else {
            TextFilesCommand::Expand {
                // A thread whose rows are still loading has no channel of its own.
                channel: s
                    .pane_channel(pane)
                    .or(s.view_state().selected.as_deref())
                    .unwrap_or_default()
                    .to_string(),
                ts: m.ts.clone(),
                file_id: f.id.clone(),
            }
        });
        clickable(
            button(key, label),
            t.hover_pane,
            Some(move |s: &mut State| s.command(command.clone())),
        )
    });
    let footer = p.footer.clone().map(|label| {
        let key = format!("{prefix}text-open-{}", f.id);
        let open = text_viewer(s, m, f, pane).map(|v| {
            let back = key.clone();
            move |s: &mut State, tx: &mut Tx| s.open_listed_viewer(v.clone(), back.clone(), tx)
        });
        clickable(button(key, label), t.hover_pane, open)
    });
    let error = p.error.clone().map(|why| words(why, t.danger));
    Some(
        row()
            .w_full()
            .flex_wrap()
            .px(PAD_X - z(4.0))
            .py(z(6.0))
            .gap(z(10.0))
            .center_y()
            .children(error.map(|e| row().pl(z(4.0)).child(e)))
            .children(more)
            .children(footer),
    )
}

/// What of a message's text files decides its row's height.
fn shape(m: &MessageRow) -> impl Iterator<Item = (&str, usize, bool, bool)> {
    m.files.iter().filter_map(|f| {
        let p = f.text.as_ref()?;
        Some((
            f.id.as_str(),
            p.lines.len(),
            p.error.is_some(),
            p.footer.is_some(),
        ))
    })
}

/// The first row whose text files changed their height, and whether it lost lines.
fn resized<'a>(
    before: &[Arc<MessageRow>],
    after: &'a [Arc<MessageRow>],
) -> Option<(&'a str, bool)> {
    after.iter().find_map(|new| {
        let old = before.iter().find(|m| m.ts == new.ts)?;
        if Arc::ptr_eq(old, new) || shape(old).eq(shape(new)) {
            return None;
        }
        let lines = |m| shape(m).map(|s| s.1).sum::<usize>();
        Some((new.ts.as_str(), lines(new) < lines(old)))
    })
}

impl State {
    /// A text file that expanded, folded or failed in this view eases its row, anchored as a
    /// folded picture's. True when one did.
    pub(super) fn ease_texts(&mut self, before: &ViewState, tx: &mut Tx) -> bool {
        let view = self.view.clone();
        if before.team_id != view.team_id {
            return false;
        }
        let channel = (before.selected == view.selected)
            .then(|| resized(&before.messages, &view.messages))
            .flatten();
        let replies = match (&before.thread, &view.thread) {
            (Some(a), Some(b)) if a.channel == b.channel && a.root_ts == b.root_ts => {
                resized(&a.rows, &b.rows)
            }
            _ => None,
        };
        let mut glide = std::collections::HashSet::new();
        for (pane, changed) in [(Pane::Channel, channel), (Pane::Thread, replies)] {
            let Some((ts, shrank)) = changed else {
                continue;
            };
            self.glide_row(ts, pane, tx);
            glide.insert(ts.to_string());
            // "Show less" sits under the lines: with the row's top out of sight, what follows
            // the row stays, not its top.
            let shown = match pane {
                Pane::Channel => &self.shown_rows,
                Pane::Thread => &self.shown_replies,
            };
            if shrank && shown.first().is_some_and(|first| first == ts) {
                let below = match pane {
                    Pane::Channel => view.messages.iter().skip_while(|m| m.ts != ts).nth(1),
                    Pane::Thread => (view.thread.iter())
                        .flat_map(|t| &t.rows)
                        .skip_while(|m| m.ts != ts)
                        .nth(1),
                };
                if let Some(below) = below {
                    tx.keep_on_screen(match pane {
                        Pane::Channel => below.ts.clone(),
                        Pane::Thread => thread::row_key(&below.ts),
                    });
                }
            }
        }
        if glide.is_empty() {
            return false;
        }
        self.saved_glide = glide;
        true
    }
}
