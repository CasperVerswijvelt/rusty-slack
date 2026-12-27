//! Fitting names and controls into a row.
//!
//! Names: a name stays on one line and ends in an ellipsis when the row is short; whatever sits
//! beside it (a time, a count, a button, an icon) keeps its size and its place.
//!
//! Controls: built only while they fit. Layout reports each control's width and its row's,
//! `slack_core::fit_leading` says how many fit, and the next build leaves out the rest: a
//! control left out is not in the Tab order and cannot be activated. A width is kept while its
//! control is not built, as the bookmarks bar keeps its chips'. Nothing is measured on the first
//! build, which shows everything.

use super::State;
use rune::{Color, El, TextStyle, text};
use std::collections::HashMap;

/// A single-line name: it shrinks first and truncates with an ellipsis.
pub(super) fn name(label: impl Into<String>, font: TextStyle, color: Color) -> El {
    text(label.into()).font(font).color(color).truncate()
}

/// A box around names (a row of a name and its status): it may shrink below its content, so the
/// names inside truncate instead of pushing their siblings out.
pub(super) fn fit(e: El) -> El {
    e.shrink().min_w(0.0)
}

#[derive(Default)]
pub(super) struct Fit {
    values: HashMap<String, f32>,
}

impl Fit {
    pub(super) fn get(&self, key: &str) -> f32 {
        self.values.get(key).copied().unwrap_or(0.0)
    }

    /// How many of the leading `keys` fit in `avail`, the keys' own widths `gap` apart.
    pub(super) fn leading(&self, keys: &[&str], gap: f32, avail: f32) -> usize {
        let widths: Vec<f32> = keys.iter().map(|k| self.get(k)).collect();
        slack_core::fit_leading(&widths, gap, avail)
    }
}

/// `el` reports its width under `key`.
pub(super) fn measured(el: El, key: impl Into<String>) -> El {
    measured_by(el, key, |r| r[2])
}

/// `el` reports what `pick` takes of its rect under `key`.
pub(super) fn measured_by(el: El, key: impl Into<String>, pick: fn([f32; 4]) -> f32) -> El {
    let key = key.into();
    el.on_layout(move |s: &mut State, r: [f32; 4]| {
        let value = pick(r);
        if s.fit.values.get(&key) != Some(&value) {
            s.fit.values.insert(key.clone(), value);
        }
    })
}
