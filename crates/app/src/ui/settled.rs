//! When the window has all it draws from: what a snap waits for.

use super::*;

impl State {
    /// Nothing is waiting on core or the decoder, and the first data and saved set are in.
    pub fn images_settled(&self) -> bool {
        (self.workspaces.is_empty() || self.view.status != Status::Loading)
            && self.workspaces.iter().all(|w| w.media.settled())
            && self.pdf_settled()
            && self
                .workspaces
                .iter()
                .all(|w| w.view.status != Status::Ready || w.view.saved_loaded)
    }

    /// [`State::images_settled`], and every load the shell draws from (channel facts, stars,
    /// pins, bookmarks, counts) has arrived or failed and is in the view drawn: what
    /// `--snap --settle` waits for, with the kept recordings. A load nobody asked for or the source does not serve is
    /// not counted by core.
    pub fn shell_settled(&self) -> bool {
        // The count first, then the view: a load publishes before it stops counting, so a
        // zero count means the view read next already holds its result, and a drawn view
        // that is not core's latest has not taken it yet.
        let loaded = self
            .workspaces
            .iter()
            .all(|w| w.core.pending_loads() == 0 && Arc::ptr_eq(&w.view, &w.core.view()));
        let opened = self.open_requested.borrow().as_ref().is_none_or(|id| {
            self.ws().is_some_and(|w| {
                w.view.selected.as_deref() == Some(id.as_str())
                    || id.starts_with("dialog-") && w.view.dialog.is_some()
            })
        });
        loaded && opened && self.recordings_restored() && self.images_settled()
    }
}
