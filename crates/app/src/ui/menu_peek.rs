//! A menu that scrolls ends half way down a row (`slack_core::peek_height`). Layout reports the
//! list's height and each row's place; the list is then capped at that height.

use super::{State, menu::Menu};
use rune::{El, Tx};
use slack_core::PeekRow;
use std::collections::HashMap;

/// What the open menu's layout told, and the cap that came of it.
#[derive(Default)]
pub(super) struct Peek {
    rows: HashMap<usize, PeekRow>,
    top: f32,
    room: f32,
    /// The cap and the window height it was made in: another height asks again.
    cap: Option<(f32, f32)>,
}

impl Peek {
    pub(super) fn height(&self, window_h: f32) -> Option<f32> {
        self.cap.filter(|c| c.1 == window_h).map(|c| c.0)
    }

    /// Caps the list once its height and all `count` rows are known, and only once: the cap
    /// moves the list. True when this call did.
    fn settle(&mut self, count: usize, window_h: f32) -> bool {
        if self.height(window_h).is_some() {
            return false;
        }
        let mut rows: Vec<PeekRow> = (0..count)
            .filter_map(|i| self.rows.get(&i).copied())
            .collect();
        if rows.len() != count {
            return false;
        }
        // From the first row, so a scrolled list measures the same.
        let first = rows.first().map_or(0.0, |r| r.top);
        rows.iter_mut().for_each(|r| r.top -= first);
        if let Some(h) = slack_core::peek_height(&rows, self.room)
            && h < self.room - 0.5
        {
            self.cap = Some((h, window_h));
            return true;
        }
        false
    }
}

/// Row `i` of the menu reports its place.
pub(super) fn row(el: El, i: usize, rule: bool) -> El {
    el.on_layout_tx(move |s: &mut State, r: [f32; 4], tx: &mut Tx| {
        let row = PeekRow {
            top: r[1],
            height: r[3],
            rule,
        };
        s.menu_laid(tx, |m| {
            m.peek.rows.insert(i, row);
        });
    })
}

/// The list, no taller than the caller's `max` or the cap.
pub(super) fn list(el: El, max: Option<f32>, cap: Option<f32>) -> El {
    let el = match max.into_iter().chain(cap).reduce(f32::min) {
        Some(h) => el.max_h(h),
        None => el,
    };
    el.on_layout_tx(|s: &mut State, r: [f32; 4], tx: &mut Tx| {
        s.menu_laid(tx, |m| (m.peek.top, m.peek.room) = (r[1], r[3]));
    })
}

impl State {
    /// Layout told the open menu something. It is sized once the whole frame has reported, as
    /// rows report one by one.
    fn menu_laid(&mut self, tx: &mut Tx, told: impl FnOnce(&mut Menu)) {
        let window_h = self.frame.window_h;
        let Some(m) = self.menu.as_mut() else {
            return;
        };
        told(m);
        if m.peek.height(window_h).is_none() {
            tx.after_presented(|s: &mut State, _, tx: &mut Tx| s.menu_peek(tx));
        }
    }

    /// Caps a menu that scrolls. One that opened scrolled to its choice keeps it in view.
    fn menu_peek(&mut self, tx: &mut Tx) {
        let window_h = self.frame.window_h;
        let Some(m) = self.menu.as_mut() else {
            return;
        };
        let count = m.len();
        // In sight before the cap.
        let chosen = m.chosen().filter(|(i, _)| {
            let seen =
                |r: &PeekRow| (0.0..=m.peek.room).contains(&(r.top + r.height / 2.0 - m.peek.top));
            m.peek.rows.get(i).is_some_and(seen)
        });
        let chosen = chosen.map(|(_, key)| key.to_string());
        if m.peek.settle(count, window_h) {
            if let Some(key) = chosen {
                tx.scroll_into_view(key);
            }
            tx.animated();
        }
    }
}
