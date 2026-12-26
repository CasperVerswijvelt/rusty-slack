//! A text file or snippet in a message (D10, D11): the file card's head over Slack's first
//! lines in a monospace box. Core decides the lines, the labels and what can be pressed
//! ([`TextPreview`]); this draws them and eases the row when its height changes.

use super::{
    Pane, State,
    attachments::CARD_MAX_W,
    clickable::{clickable, grown, roomy, waiting},
    files::{CARD_GAP, CARD_RADIUS, head, text_viewer},
    theme::*,
    thread,
};
use rune::{Cursor, El, TextStyle, Tx, col, el, row, text};
use slack_core::{Command, FileRow, MessageRow, TextFilesCommand, TextPreview, ViewState};
use std::{collections::HashMap, sync::Arc};

const FONT: f32 = z(12.0);
const LINE_H: f32 = z(18.0);
const PAD_X: f32 = z(12.0);
const PAD_Y: f32 = z(8.0);

/// Grows the press area of the words under a preview to 24 px high.
const GROW: f32 = 3.0;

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
    // The words with their press area, a little taller than they are drawn.
    let button = |key: String, label: String| {
        let target = row()
            .key(key)
            .role("button")
            .label(label.clone())
            .radius(z(3.0));
        let drawn = row()
            .px(z(4.0))
            .py(z(2.0))
            .radius(z(3.0))
            .child(words(label, t.link));
        (target, drawn)
    };
    let more = p.more_label.clone().map(|label| {
        let key = format!("{prefix}text-more-{}", f.id);
        if p.loading {
            let (target, drawn) = button(key, "Loading…".into());
            return waiting(grown(target, drawn, (GROW, GROW)));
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
        let (target, drawn) = button(key, label);
        roomy(
            target,
            drawn,
            (GROW, GROW),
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
        let (target, drawn) = button(key, label);
        roomy(target, drawn, (GROW, GROW), t.hover_pane, open)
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

/// The first row whose text files changed their height, and whether it lost lines. It runs on
/// every view taken, with thousands of rows: one pass, and nothing when no row has a text file.
fn resized<'a>(
    before: &[Arc<MessageRow>],
    after: &'a [Arc<MessageRow>],
) -> Option<(&'a str, bool)> {
    let has_text = |rows: &[Arc<MessageRow>]| rows.iter().any(|m| shape(m).next().is_some());
    if std::ptr::eq(before, after) || !(has_text(before) || has_text(after)) {
        return None;
    }
    // Where a row of `after` mostly is in `before`: next to the last one. The map is for when
    // it is not (an older page above, a row gone or new).
    let mut next = 0;
    let mut by_ts = None;
    after.iter().find_map(|new| {
        let at = match before.get(next) {
            Some(old) if old.ts == new.ts => next,
            _ => *by_ts
                .get_or_insert_with(|| {
                    // Backwards, so that the first of a ts wins.
                    let rows = before.iter().enumerate().rev();
                    rows.map(|(i, m)| (m.ts.as_str(), i))
                        .collect::<HashMap<_, _>>()
                })
                .get(new.ts.as_str())?,
        };
        next = at + 1;
        let old = &before[at];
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

#[cfg(test)]
mod tests {
    use super::*;
    use slack_core::{DemoWorkspace, Source};

    /// A row of the demo, renamed, with a text file of `lines` lines, or with no file.
    fn row(base: &MessageRow, ts: &str, lines: Option<usize>) -> Arc<MessageRow> {
        let mut m = base.clone();
        m.ts = ts.to_string();
        m.files = Vec::from_iter(lines.map(|n| FileRow {
            alt: None,
            id: format!("F{ts}"),
            name: "notes.txt".into(),
            size_label: String::new(),
            kind_label: String::new(),
            info: String::new(),
            preview: None,
            full: None,
            permalink: None,
            clip: None,
            text: Some(TextPreview {
                lines: vec!["line".to_string(); n],
                ..Default::default()
            }),
            pdf: false,
            downloadable: true,
            can_delete: false,
        }));
        Arc::new(m)
    }

    fn base() -> MessageRow {
        let source = Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        };
        let mut state = State::new(None, Some(source), chrono_tz::Tz::UTC);
        let started = std::time::Instant::now();
        while state.view_state().messages.is_empty() {
            assert!(started.elapsed().as_secs() < 20, "no demo messages");
            std::thread::yield_now();
            state.refresh();
        }
        (*state.view_state().messages[0]).clone()
    }

    #[test]
    fn the_first_row_whose_text_files_changed_height_is_found() {
        let m = base();
        let (a, b, c) = (
            row(&m, "1", None),
            row(&m, "2", Some(5)),
            row(&m, "3", None),
        );
        let before = [a.clone(), b.clone(), c.clone()];
        let grown = row(&m, "2", Some(9));
        let of = |after: &[Arc<MessageRow>]| {
            resized(&before, after).map(|(ts, shrank)| (ts.to_string(), shrank))
        };
        let found = |ts: &str, shrank| Some((ts.to_string(), shrank));
        assert_eq!(resized(&before, &before), None);
        assert_eq!(of(&before.clone()), None);
        // The same content in new rows.
        assert_eq!(of(&[a.clone(), row(&m, "2", Some(5)), c.clone()]), None);
        assert_eq!(
            of(&[a.clone(), grown.clone(), c.clone()]),
            found("2", false)
        );
        assert_eq!(
            of(&[a.clone(), row(&m, "2", Some(2)), c.clone()]),
            found("2", true)
        );
        // A row gains a text file, or loses it.
        assert_eq!(
            of(&[row(&m, "1", Some(1)), b.clone(), c.clone()]),
            found("1", false)
        );
        assert_eq!(
            of(&[a.clone(), row(&m, "2", None), c.clone()]),
            found("2", true)
        );
        // An older page above, a new message below, a row gone, rows out of ts order.
        let (older, newer) = (row(&m, "0", Some(3)), row(&m, "4", Some(3)));
        let shifted = [older, a.clone(), grown.clone(), c.clone(), newer.clone()];
        assert_eq!(of(&shifted), found("2", false));
        assert_eq!(of(&[a.clone(), b.clone(), c.clone(), newer]), None);
        assert_eq!(of(&[a.clone(), c.clone()]), None);
        assert_eq!(of(&[c.clone(), grown, a.clone()]), found("2", false));
        // The first of two in the order of the new rows.
        let both = [row(&m, "3", Some(1)), row(&m, "2", Some(9))];
        assert_eq!(of(&both), found("3", false));
    }
}
