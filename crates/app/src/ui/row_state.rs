//! The state of single message rows, and the eased change of their height.

use super::*;

impl State {
    /// Whether the long text of attachment `id` of message `ts` is expanded.
    pub(super) fn shows_more(&self, ts: &str, id: i64) -> bool {
        self.shown_more.contains(&(ts.to_string(), id))
    }

    /// "Show more" / "Show less" of an attachment's long text.
    pub(super) fn toggle_show_more(&mut self, ts: &str, id: i64, pane: Pane, tx: &mut Tx) {
        let k = (ts.to_string(), id);
        if !self.shown_more.remove(&k) {
            self.shown_more.insert(k);
        }
        self.glide_row(ts, pane, tx);
    }

    /// As `at_bottom`, for the shown thread's list (`None` until it reports: a fresh list sits
    /// at its bottom).
    pub(super) fn thread_at_bottom(&self) -> Option<bool> {
        let root = &self.thread_shown()?.root_ts;
        self.open.thread_bottoms.get(root).copied()
    }

    /// The row of message `ts` in `pane` changes its height in this commit, and eases it. Its
    /// top stays under the pointer (the rows below move), except in a list at its bottom, where
    /// the bottom stays: the row below holds, and with none the list's end does.
    pub(super) fn glide_row(&mut self, ts: &str, pane: Pane, tx: &mut Tx) {
        // Only this row glides, as a saved toggle's does.
        self.open.saved_glide = HashSet::from([ts.to_string()]);
        let (pinned, own) = match pane {
            Pane::Channel => (self.open.at_bottom != Some(false), ts.to_string()),
            Pane::Thread => (
                self.thread_at_bottom() != Some(false),
                super::thread::row_key(ts),
            ),
        };
        let keep = if pinned {
            match pane {
                Pane::Channel => {
                    let mut rows = self.view.messages.iter().skip_while(|m| m.ts != ts);
                    rows.nth(1).map(|m| m.key().to_string())
                }
                Pane::Thread => self.thread_shown().and_then(|th| {
                    let mut rows = th.rows.iter().skip_while(|m| m.ts != ts);
                    rows.nth(1).map(|m| super::thread::row_key(m.key()))
                }),
            }
        } else {
            Some(own)
        };
        if let Some(keep) = keep {
            tx.keep_on_screen(keep);
        }
    }

    /// A control under the content of row `ts` ("Show less", "Show fewer rows") folded it:
    /// with the row's top out of sight, what follows the row stays, not its top. Called after
    /// [`State::glide_row`].
    pub(super) fn keep_what_follows(&self, ts: &str, pane: Pane, tx: &mut Tx) {
        let shown = match pane {
            Pane::Channel => &self.open.shown_rows,
            Pane::Thread => &self.open.shown_replies,
        };
        if shown.first().is_none_or(|first| first != ts) {
            return;
        }
        let below = match pane {
            Pane::Channel => {
                let mut rows = self.view.messages.iter().skip_while(|m| m.ts != ts);
                rows.nth(1).map(|m| m.key().to_string())
            }
            Pane::Thread => {
                let mut rows = (self.view.thread.iter())
                    .flat_map(|t| &t.rows)
                    .skip_while(|m| m.ts != ts);
                rows.nth(1).map(|m| super::thread::row_key(m.key()))
            }
        };
        if let Some(below) = below {
            tx.keep_on_screen(below);
        }
    }
}
