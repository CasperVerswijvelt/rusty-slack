//! [`crate::Command::SetDisplay`]: labels are written again the new way.

use super::serve::Ctx;
use crate::display::{Display, HourClock};
use crate::model::Model;
use crate::source::SlackSource;

impl Model {
    /// Returns whether anything changed.
    pub(crate) fn set_display(&mut self, display: Display) -> bool {
        if self.display == display {
            return false;
        }
        self.display = display;
        self.display_gen += 1;
        true
    }
}

impl<S: SlackSource> Ctx<S> {
    pub(super) fn clock(&self) -> HourClock {
        self.model.lock().unwrap().display.clock
    }
}

pub(super) fn set<S: SlackSource + 'static>(ctx: &Ctx<S>, display: Display) {
    let changed = ctx.model.lock().unwrap().set_display(display);
    if changed {
        ctx.publish();
    }
}
