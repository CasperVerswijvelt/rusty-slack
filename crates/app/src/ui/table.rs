//! A table block: the header on a tint over hairline rows, in a box that scrolls sideways
//! when it is wider than the message. Core decides the cells, widths, rows shown and sentences.

use super::{Pane, State, blocks::Owner, clickable::clickable, theme::*, thread};
use rune::{Align, El, Key, KeyEvent, Mods, TextStyle, Tx, col, el, row, text};
use slack_core::{TableAlign, TableView, table_fold};

const PAD_X: f32 = 8.0;
const PAD_Y: f32 = 4.0;
const RADIUS: f32 = z(6.0);
/// How far one press of Left or Right scrolls.
const STEP: f64 = 80.0;
const BUTTON_H: f32 = 24.0;
/// The lines between rows and columns: a hairline drops out of some rows at 1x.
const LINE: f32 = 1.0;

/// `key` is the block's, which keeps the two panes' copies apart.
pub(super) fn table(s: &State, table: &TableView, key: String, owner: Owner, t: &Theme) -> El {
    let presses = s.table_presses.get(&key).copied().unwrap_or(0);
    let fold = table_fold(table.data_rows(), presses);
    let width = table.width();
    let wide = s.wide_tables.contains(&key);
    let scroll_key = format!("{key}-scroll");

    let mut grid = col().w(width);
    for (n, line) in table.rows.iter().take(fold.shown + 1).enumerate() {
        if n > 0 {
            grid = grid.child(el().w_full().h(LINE).fill(t.divider));
        }
        let cells = line.cells.iter().zip(&table.columns).enumerate();
        let mut r = row()
            .key(format!("{key}-row-{n}"))
            .role("row")
            .label(line.sentence.clone())
            .row_index(n + 1)
            .w(width)
            .items_start();
        if n == 0 {
            r = r.fill(t.code_fill);
        }
        grid = grid.child(r.children(cells.map(|(i, (spans, column))| {
            let align = match column.align {
                TableAlign::Left => Align::Start,
                TableAlign::Center => Align::Center,
                TableAlign::Right => Align::End,
            };
            let words = owner.spans(s, spans, t).into_iter().map(|e| {
                let e = e.w_full().align(align);
                let e = if n == 0 {
                    e.font(TextStyle::new(BODY_FONT, 700.0).lh(BODY_LINE_H))
                        .color(t.text_strong)
                } else {
                    e
                };
                if column.wrapped { e } else { e.max_lines(1) }
            });
            let role = match n {
                0 => "columnheader",
                _ if table.row_header == Some(i) => "rowheader",
                _ => "cell",
            };
            col()
                .key(format!("{key}-cell-{n}-{i}"))
                .role(role)
                .column_index(i + 1)
                .w(column.width)
                .px(PAD_X)
                .py(PAD_Y)
                .children(words)
        })));
    }
    // The lines between the columns, once over all rows.
    let mut x = 0.0;
    for column in table
        .columns
        .iter()
        .take(table.columns.len().saturating_sub(1))
    {
        x += column.width;
        grid = grid.child(el().absolute(x, 0.0).w(LINE).h_full().fill(t.divider));
    }

    let full = width + 2.0 * HAIRLINE;
    let mut frame = col()
        .key(format!("{key}-box"))
        .role("table")
        .label(table.label.clone())
        .row_count(table.rows.len())
        .column_count(table.columns.len())
        .w(full)
        .max_w_frac(1.0)
        .min_w(0.0)
        .radius(RADIUS)
        .clip_rounded(RADIUS)
        .border(HAIRLINE, t.divider)
        .on_layout_tx({
            let key = key.clone();
            move |s: &mut State, [_, _, w, _], tx: &mut Tx| {
                let changed = if full > w + 0.5 {
                    s.wide_tables.insert(key.clone())
                } else {
                    s.wide_tables.remove(&key)
                };
                if !changed {
                    tx.live_only();
                }
            }
        })
        .child(
            col()
                .key(scroll_key.clone())
                .w_full()
                .scroll_x()
                .child(grid),
        );
    if wide {
        let scroll = scroll_key;
        frame = frame
            .focusable(true)
            .focus_ring(RING_W, -RING_W, t.focus_ring)
            .on_key(move |_: &mut State, ev: &KeyEvent, tx: &mut Tx| {
                if ev.mods != Mods::NONE {
                    return false;
                }
                match ev.key {
                    Key::Left => tx.scroll_by_f64(scroll.clone(), Some(-STEP), None),
                    Key::Right => tx.scroll_by_f64(scroll.clone(), Some(STEP), None),
                    Key::Home => tx.scroll_to_x(scroll.clone(), 0.0),
                    Key::End => tx.scroll_to_x(scroll.clone(), full),
                    _ => return false,
                }
                true
            });
    }

    let caption = table.caption.as_ref().map(|c| {
        text(c.clone())
            .font(TextStyle::new(BODY_FONT, 700.0).lh(BODY_LINE_H))
            .color(t.text_strong)
            .wrap_anywhere()
            .a11y_hidden()
    });
    let button = |part: &str, label: String, more: bool| {
        let (key, pane, ts) = (key.clone(), owner.pane, owner.ts.to_string());
        let target = row()
            .key(format!("{key}-{part}"))
            .role("button")
            .label(label.clone())
            .h(BUTTON_H)
            .px(z(3.0))
            .center_y()
            .radius(z(3.0))
            .child(
                text(label)
                    .font(TextStyle::new(SECONDARY_FONT, 600.0))
                    .color(t.link),
            );
        let press = move |s: &mut State, tx: &mut Tx| s.turn_table(&key, &ts, pane, more, tx);
        clickable(target, t.hover_pane, Some(press))
    };
    let more = fold.more.clone().map(|label| button("more", label, true));
    let fewer = (fold.fewer).then(|| button("fewer", "Show fewer rows".into(), false));
    let buttons = (more.is_some() || fewer.is_some())
        .then(|| row().gap(z(9.6)).children(more).children(fewer));

    col()
        .key(key.clone())
        .w_full()
        .min_w(0.0)
        .items_start()
        .my(z(3.2))
        .gap(z(3.2))
        .children(caption)
        .child(frame)
        .children(buttons)
}

impl State {
    /// "Show N more rows" (`more`) or "Show fewer rows" of the table keyed `key`: its row eases
    /// as an expanded text card's does.
    fn turn_table(&mut self, key: &str, ts: &str, pane: Pane, more: bool, tx: &mut Tx) {
        if more {
            *self.table_presses.entry(key.to_string()).or_default() += 1;
        } else {
            self.table_presses.remove(key);
        }
        self.glide_row(ts, pane, tx);
        if more {
            return;
        }
        // "Show fewer rows" sits under the table: with the row's top out of sight, what
        // follows the row stays, not its top.
        let shown = match pane {
            Pane::Channel => &self.open.shown_rows,
            Pane::Thread => &self.open.shown_replies,
        };
        if shown.first().is_none_or(|first| first != ts) {
            return;
        }
        match pane {
            Pane::Channel => {
                let mut rows = self.view.messages.iter().skip_while(|m| m.ts != ts);
                if let Some(below) = rows.nth(1) {
                    tx.keep_on_screen(below.key().to_string());
                }
            }
            Pane::Thread => {
                let mut rows = (self.view.thread.iter())
                    .flat_map(|t| &t.rows)
                    .skip_while(|m| m.ts != ts);
                if let Some(below) = rows.nth(1) {
                    tx.keep_on_screen(thread::row_key(below.key()));
                }
            }
        }
    }
}
