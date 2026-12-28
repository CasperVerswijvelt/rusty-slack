//! The widths the sidebar and the thread pane are drawn at: the saved ones, limited to what fits
//! the window. All in view points, so the zoom is already in them.

/// One side pane and its saved width.
#[derive(Debug, Clone, Copy)]
pub struct SidePane {
    pub saved: Option<u32>,
    pub default: f32,
    pub min: f32,
    pub max: f32,
    /// What the message pane keeps beside it.
    pub main_min: f32,
}

impl SidePane {
    /// The saved width, no wider than `room` and never under the pane's minimum: with no room at
    /// all the layout degrades (a thread covers the messages). Whole points, as panes keep them.
    fn drawn(self, room: f32) -> f32 {
        let default = self.default.round();
        let Some(saved) = self.saved.map(|w| w as f32) else {
            return default;
        };
        let w = saved.min(room.floor()).clamp(self.min, self.max);
        // A reset is only reported when it changes the drawn width: one point under the default
        // keeps it able to drop a saved width the window cuts down to exactly that.
        if w == default && saved != default {
            default - 1.0
        } else {
            w
        }
    }
}

/// `[sidebar, thread]` in a window whose card (sidebar, messages and thread) is `card` wide, 0
/// before the first layout. The sidebar comes first; the thread gets what it leaves.
pub fn pane_widths(card: f32, sidebar: SidePane, sidebar_open: bool, thread: SidePane) -> [f32; 2] {
    let card = if card > 0.0 { card } else { f32::INFINITY };
    let s = sidebar.drawn(card - sidebar.main_min);
    let beside = if sidebar_open { s } else { 0.0 };
    [s, thread.drawn(card - beside - thread.main_min)]
}

/// What a resize the user ended saves for a pane now `width` wide: none for the default.
/// `split`, for a change no drag made, is `(card, main_min)` of the split view, which lets no
/// pane leave its message column under `main_min`. In a card too narrow for that beside the
/// default, a double-click reset ends short of it, where the split cut it: that is none too (as
/// is End, "as wide as it goes").
pub fn saved_width(width: f32, default: f32, split: Option<(f32, f32)>) -> Option<u32> {
    let cut =
        split.is_some_and(|(card, main_min)| card > 0.0 && width >= (card - main_min).round());
    (width != default && !(cut && width < default)).then_some(width as u32)
}

/// The least the window keeps beside the channel list shown over the messages.
const LIST_OVER_GAP: f32 = 48.0;

/// Whether the split view docks a list `list` wide in a card `card` wide beside a message column
/// of at least `main_min`: the rule of Rune's `resolve_effective_panes`, whose flat split has no
/// frame. A card not laid out yet (0) has room.
pub fn list_has_room(card: f32, list: f32, main_min: f32) -> bool {
    card <= 0.0 || card - list >= main_min
}

/// The width of the channel list shown over the messages, `left` of it from the window's edge: the
/// saved one, else the default, not the one cut to fit beside the messages. Never past the window
/// less a strip to press beside it, nor under the list's minimum.
pub fn list_over_width(list: SidePane, left: f32, window: f32) -> f32 {
    let room = window - left - LIST_OVER_GAP;
    // The default too: docked it takes no limit, over the messages it must leave the strip.
    list.drawn(room).min(room.floor().max(list.min))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_has_room_down_to_the_message_columns_minimum() {
        assert!(list_has_room(592.0, 272.0, 320.0));
        assert!(!list_has_room(591.0, 272.0, 320.0));
        // A side list keeps a narrower column beside it.
        assert!(list_has_room(512.0, 272.0, 240.0));
        assert!(list_has_room(0.0, 272.0, 320.0));
    }

    #[test]
    fn the_list_over_the_messages_takes_the_wished_width_and_leaves_a_strip() {
        let over = |saved, window| {
            let list = SidePane {
                saved,
                default: 272.5,
                min: 200.0,
                max: 400.0,
                main_min: 320.0,
            };
            list_over_width(list, 70.0, window)
        };
        // Not the width cut to fit beside the messages: the saved one.
        assert_eq!(over(Some(340), 580.0), 340.0);
        assert_eq!(over(None, 580.0), 273.0);
        assert_eq!(over(Some(9000), 900.0), 400.0);
        assert_eq!(over(Some(340), 367.0), 249.0);
        assert_eq!(over(Some(340), 100.0), 200.0);
        // The default too, where nothing is saved.
        assert_eq!(over(None, 367.0), 249.0);
        assert_eq!(over(None, 320.0), 202.0);
    }

    fn widths(card: f32, sidebar: Option<u32>, open: bool, thread: Option<u32>) -> [f32; 2] {
        let s = SidePane {
            saved: sidebar,
            default: 272.5,
            min: 200.0,
            max: 400.0,
            main_min: 320.0,
        };
        let t = SidePane {
            saved: thread,
            default: 400.0,
            min: 320.0,
            max: 720.0,
            main_min: 387.5,
        };
        pane_widths(card, s, open, t)
    }

    #[test]
    fn a_saved_width_too_wide_is_limited_and_back_in_a_larger_window() {
        let at = |card| widths(card, Some(380), true, Some(600));
        assert_eq!(at(1500.0), [380.0, 600.0]);
        // The thread gets what the sidebar and the messages leave, in whole points.
        assert_eq!(at(1200.0), [380.0, 432.0]);
        // No room: both stay at their minimum.
        assert_eq!(at(500.0), [200.0, 320.0]);
        assert_eq!(at(1500.0), [380.0, 600.0]);
        // Before the first layout nothing is known to limit.
        assert_eq!(at(0.0), [380.0, 600.0]);
    }

    #[test]
    fn a_saved_width_cut_to_the_default_is_drawn_one_under_it() {
        // Room for a thread of exactly 400 beside the sidebar's 273 and the messages.
        let card = 273.0 + 400.0 + 387.5;
        assert_eq!(widths(card, None, true, Some(600))[1], 399.0);
        assert_eq!(widths(card, None, true, Some(400))[1], 400.0);
        assert_eq!(widths(card + 1.0, None, true, Some(600))[1], 401.0);
    }

    #[test]
    fn a_reset_the_split_cuts_short_saves_none() {
        let split = Some((716.0, 320.0));
        assert_eq!(saved_width(396.0, 400.0, split), None);
        // Short of the cut it is a width of its own, and so is one a drag left there.
        assert_eq!(saved_width(390.0, 400.0, split), Some(390));
        assert_eq!(saved_width(396.0, 400.0, None), Some(396));
        // Over the default, at the cut or not.
        assert_eq!(saved_width(480.0, 400.0, Some((800.0, 320.0))), Some(480));
        assert_eq!(saved_width(400.0, 400.0, None), None);
        // Before the first layout nothing is cut.
        assert_eq!(saved_width(396.0, 400.0, Some((0.0, 320.0))), Some(396));
    }

    #[test]
    fn a_closed_sidebar_leaves_its_room_to_the_thread() {
        assert_eq!(widths(1000.0, Some(380), false, Some(600))[1], 600.0);
    }

    #[test]
    fn nothing_saved_is_the_default_whatever_the_room() {
        assert_eq!(widths(500.0, None, true, None), [273.0, 400.0]);
    }

    #[test]
    fn a_saved_width_outside_the_range_is_clamped() {
        assert_eq!(widths(2000.0, Some(1), true, Some(9000)), [200.0, 720.0]);
    }
}
