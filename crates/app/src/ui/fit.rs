//! Controls that are built only while they fit. Layout reports each control's width and its
//! row's, `slack_core::fit_leading` says how many fit, and the next build leaves out the rest: a
//! control left out is not in the Tab order and cannot be activated. A width is kept while its
//! control is not built, as the bookmarks bar keeps its chips'. Nothing is measured on the first
//! build, which shows everything.

use super::State;
use rune::El;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Fit {
    widths: HashMap<String, f32>,
    /// The conversation name's text and its natural width: a name measured while squeezed would
    /// read as a short one.
    name: (String, f32),
}

impl Fit {
    pub(super) fn get(&self, key: &str) -> f32 {
        self.widths.get(key).copied().unwrap_or(0.0)
    }

    /// How many of the leading `keys` fit in `avail`, the keys' own widths `gap` apart.
    pub(super) fn leading(&self, keys: &[&str], gap: f32, avail: f32) -> usize {
        let widths: Vec<f32> = keys.iter().map(|k| self.get(k)).collect();
        slack_core::fit_leading(&widths, gap, avail)
    }

    pub(super) fn name_width(&self, title: &str) -> Option<f32> {
        (self.name.0 == title).then_some(self.name.1)
    }

    pub(super) fn set_name(&mut self, title: &str, w: f32) {
        if self.name.0 != title || self.name.1 != w {
            self.name = (title.to_string(), w);
        }
    }
}

/// `el` reports its width under `key`.
pub(super) fn measured(el: El, key: impl Into<String>) -> El {
    let key = key.into();
    el.on_layout(move |s: &mut State, r: [f32; 4]| {
        if s.fit.widths.get(&key) != Some(&r[2]) {
            s.fit.widths.insert(key.clone(), r[2]);
        }
    })
}
