//! Where a conversation opened in its own window goes, and how small it can be.

use crate::min_window::{MIN_WINDOW, zoomed_onto};
use crate::window_memory::moved_onto_screen;

/// Its smallest size in view points: the message pane the main window has at its own minimum,
/// with the frame and no rail or sidebar.
const MIN: (f32, f32) = (400.0, MIN_WINDOW.1);
/// Its first size: a thread fits beside the messages.
const FIRST: (f32, f32) = (800.0, 720.0);
/// How far each one opens from the window before it, right and down, as macOS cascades.
const CASCADE: f64 = 32.0;

/// The key of a window that shows only thread `root` of `channel`, filling it. A conversation
/// window's key is its channel. Neither a channel id nor a ts holds a space.
pub fn thread_window_key(channel: &str, root: &str) -> String {
    format!("{channel} {root}")
}

/// The channel of window `key`, and the thread when that is all it shows.
pub fn window_parts(key: &str) -> (&str, Option<&str>) {
    match key.split_once(' ') {
        Some((channel, root)) => (channel, Some(root)),
        None => (key, None),
    }
}

/// The smallest conversation window at `zoom`, as [`crate::min_window`] is the main one's.
pub fn min_conversation_window(zoom: f32, screen: Option<(f32, f32)>) -> (f32, f32) {
    zoomed_onto(MIN, zoom, screen)
}

/// The first size at `zoom`.
pub fn conversation_window_size(zoom: f32, screen: Option<(f32, f32)>) -> (f32, f32) {
    zoomed_onto(FIRST, zoom, screen)
}

/// The corner of a window of `size` that opens with `open` others beside the main one, whose
/// corner is `main`: a step further than the last, inside `area` (corner and size). In points.
pub fn conversation_window_corner(
    main: (f64, f64),
    area: ((f64, f64), (f32, f32)),
    size: (f32, f32),
    open: usize,
) -> (f64, f64) {
    let step = CASCADE * (open + 1) as f64;
    let at = (main.0 + step, main.1 + step);
    let wide = |s: (f32, f32)| (f64::from(s.0), f64::from(s.1));
    moved_onto_screen(at, wide(size), (area.0, wide(area.1))).unwrap_or(at)
}

/// Most closed windows "Reopen last closed window" can go back through.
const KEPT: usize = 10;

/// The conversations whose window was closed this run, the last one last.
#[derive(Debug, Default)]
pub(crate) struct ClosedWindows(Vec<String>);

impl ClosedWindows {
    pub(crate) fn push(&mut self, channel: &str) {
        self.0.retain(|c| c != channel);
        self.0.push(channel.into());
        if self.0.len() > KEPT {
            self.0.remove(0);
        }
    }

    /// The one to reopen: closed last, of those that still exist and have no window now.
    pub(crate) fn last(
        &self,
        open: impl Fn(&str) -> bool,
        exists: impl Fn(&str) -> bool,
    ) -> Option<&str> {
        let mut newest = self.0.iter().rev().map(String::as_str);
        newest.find(|c| !open(c) && exists(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_to_reopen_is_the_last_closed_that_exists_and_is_not_open() {
        let mut closed = ClosedWindows::default();
        for c in ["C1", "C2", "C1", "C3"] {
            closed.push(c);
        }
        let last = |open: &[&str], gone: &[&str]| {
            let last = closed.last(|c| open.contains(&c), |c| !gone.contains(&c));
            last.map(str::to_string)
        };
        assert_eq!(last(&[], &[]).as_deref(), Some("C3"));
        // Closed again, C1 is newer than C2.
        assert_eq!(last(&["C3"], &[]).as_deref(), Some("C1"));
        assert_eq!(last(&["C3"], &["C1"]).as_deref(), Some("C2"));
        assert_eq!(last(&["C1", "C2", "C3"], &[]), None);
    }

    #[test]
    fn it_opens_beside_the_main_window_and_on_the_screen() {
        let area = ((0.0, 25.0), (1440.0, 875.0));
        let size = conversation_window_size(1.0, Some(area.1));
        assert_eq!(size, FIRST);
        let corner = |main, open| conversation_window_corner(main, area, size, open);
        assert_eq!(corner((100.0, 60.0), 0), (132.0, 92.0));
        assert_eq!(corner((100.0, 60.0), 1), (164.0, 124.0));
        // Near the edge it is brought back in.
        assert_eq!(corner((900.0, 400.0), 0), (640.0, 180.0));
        // A zoomed one is no larger than the screen.
        assert_eq!(conversation_window_size(2.0, Some(area.1)), area.1);
        assert_eq!(min_conversation_window(1.5, Some(area.1)), (600.0, 810.0));
    }
}
