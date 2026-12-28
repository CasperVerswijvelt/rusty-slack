//! "Start me where I left off": an opened conversation's list starts at its first unread
//! message, with the "New" line in view.

use crate::model::Model;
use crate::on_view::OnView;
use crate::unread_bar::unread_bar;
use crate::view::ts_num;

/// Where the open conversation is on its way to its first unread message.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) enum LeftOff {
    /// Not asked for, or done.
    #[default]
    None,
    /// The history will say; holds the message already placed from the cache.
    Waits(Option<String>),
    /// A window was loaded for it: opening the conversation again keeps it.
    Window,
}

impl Model {
    /// The open conversation's cursor when it says what was read: Slack gives a zero one to a
    /// conversation never read.
    fn left_cursor(&self) -> Option<&str> {
        self.open
            .divider_cursor
            .as_deref()
            .filter(|c| ts_num(c).0 > 0)
    }

    /// The first unread message of others among the rows: `None` without any, `Some(None)`
    /// when it is older than the rows.
    fn left_first(&self) -> Option<Option<String>> {
        let me = self.self_id.as_deref();
        let (older, newer) = (self.has_older(), self.open.window.newer);
        let bar = unread_bar(&self.open.messages, self.left_cursor()?, me, older, newer)?;
        Some(bar.first)
    }

    /// The conversation just opened as a click opens it: places it when the cached rows hold
    /// the first unread message, else waits for its history.
    pub(crate) fn open_left_off(&mut self) {
        if self.choices.on_view != OnView::LeftOff || self.left_cursor().is_none() {
            return;
        }
        let selected = self.open.selected.as_deref();
        let conv = self.convs.iter().find(|c| Some(c.id.as_str()) == selected);
        let unread = conv.is_some_and(|c| c.unread || c.mentions > 0);
        let first = self.left_first();
        if first.is_none() && !unread {
            return;
        }
        let first = first.flatten();
        if let Some(ts) = &first {
            self.scroll_to_row(ts.clone());
        }
        self.open.window.left_off = LeftOff::Waits(first);
    }

    /// The latest page of the open conversation is among the rows (`loaded`), or did not come.
    /// Returns the cursor to load a window around when the first unread message is older.
    pub(crate) fn left_off_page(&mut self, loaded: bool) -> Option<String> {
        let LeftOff::Waits(placed) = std::mem::take(&mut self.open.window.left_off) else {
            return None;
        };
        match self.left_first().filter(|_| loaded)? {
            Some(ts) => {
                if placed.as_ref() != Some(&ts) {
                    self.scroll_to_row(ts);
                }
                None
            }
            None => self.left_cursor().map(str::to_owned),
        }
    }
}
