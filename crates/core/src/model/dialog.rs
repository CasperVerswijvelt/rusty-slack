//! `Model` methods: the open app dialog.

use super::*;
use crate::dialogs::view_data::DialogView;

impl Model {
    /// The top dialog. The same `Arc` until it changes. An ended session has none.
    pub(super) fn dialog_view(&mut self, tz: chrono_tz::Tz) -> Option<Arc<DialogView>> {
        if matches!(self.status, Status::SignedOut { .. }) {
            self.dialogs = Default::default();
        }
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        let new = self.dialogs.view(&names, tz);
        self.dialog_view = match (new, self.dialog_view.take()) {
            (Some(new), Some(old)) if *old == new => Some(old),
            (new, _) => new.map(Arc::new),
        };
        self.dialog_view.clone()
    }
}
