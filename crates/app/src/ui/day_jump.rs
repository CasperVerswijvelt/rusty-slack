//! The day chip's "Jump to" menu, the scroll after a day jump, and the midnight that moves
//! "Today". What a jump means (which message, which window) is `slack_core` (`JumpToDate`); this
//! opens the menu, scrolls the day's chip to the top of the list once core says so, and wakes at
//! local midnight so the chips' words follow the date.

use super::{
    Pane, Slot, State, bounds, day_chip,
    menu::{Anchor, Item, Menu},
    messages::LIST_KEY,
    switcher::appear_now,
    theme::*,
};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use rune::{El, Tx, WakeKey, Weekday, col};
use rune_kit::{DatePicker, DatePickerState, DateValue, FloatingPlacement, Kit, Placement};
use slack_core::{Command, DayScroll, JumpTarget, ViewState, day_in, next_midnight};

/// The wake at the next local midnight.
const MIDNIGHT: WakeKey = WakeKey::new(1);
const MENU_W: f32 = z(300.0);

/// What the UI keeps of a day jump, per workspace.
#[derive(Default)]
pub struct DayJump {
    /// The last `DayScroll::seq` taken from the view.
    seen: u64,
    /// A scroll to do on the next wake-up.
    pending: Option<DayScroll>,
    /// The calendar's month, focus and selection.
    calendar: DatePickerState,
    /// The key of the chip the open calendar hangs under.
    calendar_at: Option<String>,
}

impl State {
    /// The view changed: a new day scroll waits for the commit that draws its rows. One of a
    /// workspace that is not shown is dropped: it would fire when the workspace comes back.
    pub(super) fn day_scroll_taken(&mut self, next: &ViewState) {
        if let Some(d) = next
            .day_scroll
            .as_ref()
            .filter(|d| d.seq != self.open.day_jump.seen)
        {
            self.open.day_jump.seen = d.seq;
            self.open.day_jump.pending = (!self.taking_hidden).then(|| d.clone());
        }
    }

    /// Whether End's scroll waits, which moves the message focus to the newest of the page
    /// that came: the focused one is not there any more, and that is no delete.
    pub(super) fn end_focus_waits(&self) -> bool {
        self.open.day_jump.pending.as_ref().is_some_and(|p| p.focus)
    }

    /// Another conversation opened: a scroll still waiting was for the old one.
    pub(super) fn day_scroll_dropped(&mut self) {
        self.open.day_jump.pending = None;
    }

    /// Whether a day scroll waits for its commit.
    #[cfg(feature = "test-support")]
    pub fn day_scroll_pending(&self) -> bool {
        self.open.day_jump.pending.is_some()
    }

    /// Whether the day calendar is open.
    pub(super) fn day_calendar_open(&self) -> bool {
        self.open.day_jump.calendar_at.is_some()
    }

    /// Does the scroll the last view asked for. The jumped rows are in this commit, so the chip
    /// lands at the top in the frame that first draws them, at once. True when it scrolled.
    pub(super) fn apply_day_scroll(&mut self, tx: &mut Tx) -> bool {
        let pending = self.open.day_jump.pending.take();
        let jumped = pending.is_some();
        match pending.map(|p| (p.to, p.row, p.focus)) {
            Some((Some(ts), row, _)) => {
                // A list that sticks to its end would take the row back down.
                tx.release_stick_bottom(LIST_KEY);
                // The unread bar lies over the top of the list.
                let cover = self.unread_bar_cover_at(&ts);
                if row {
                    tx.scroll_key_to(ts, day_chip::CLEAR_OF_CHIP + cover);
                } else {
                    let day = (self.view.messages.iter()).find(|m| m.ts == ts);
                    if let Some(day) = day.and_then(|m| m.day) {
                        tx.scroll_key_to(day_chip::key(self.pane(Slot::Channel), day), cover);
                    }
                }
            }
            Some((None, _, focus)) => {
                tx.scroll_to_bottom_instant(LIST_KEY);
                // End: the newest message of the page that came takes the focus, unless it
                // moved off the messages meanwhile.
                let pane = self.pane(Slot::Channel);
                let held = self.conv_ui(pane).msg_focus.is_some() && tx.focused().is_none();
                if focus && held {
                    self.focus_newest_message(pane, tx);
                }
            }
            None => {}
        }
        jumped
    }

    /// Opens the jump menu under the chip keyed `anchor`, the chip of `day`.
    pub(super) fn open_day_menu(&mut self, pane: Pane, anchor: String, day: NaiveDate) {
        let Some(channel) = self.conv(pane).selected.clone() else {
            return;
        };
        let entry = |key: &str, label: &str, target: JumpTarget| {
            let channel = channel.clone();
            Item::new(format!("day-jump-{key}"), label).on(move |s: &mut State, tx: &mut Tx| {
                s.command(Command::JumpToDate {
                    channel: channel.clone(),
                    target,
                    now: wall_now(tx),
                    tz: s.tz,
                })
            })
        };
        let items = vec![
            Item::header("Jump to..."),
            entry("today", "Today", JumpTarget::Today),
            entry("yesterday", "Yesterday", JumpTarget::Yesterday),
            entry("last-week", "Last week", JumpTarget::LastWeek),
            entry("last-month", "Last month", JumpTarget::LastMonth),
            entry("beginning", "The very beginning", JumpTarget::Beginning),
            Item::separator(),
            Item::new("day-jump-date", "Jump to a specific date").on({
                let anchor = anchor.clone();
                move |s: &mut State, tx: &mut Tx| s.open_day_calendar(pane, anchor.clone(), day, tx)
            }),
        ];
        self.open_menu(
            Menu::new(
                "day-menu",
                Anchor::Element {
                    key: anchor,
                    placement: Placement::BottomStart,
                    gap: MENU_GAP,
                },
                items,
            )
            .width(MENU_W),
        );
    }

    /// Opens the calendar under the chip keyed `anchor`, on the chip's day.
    fn open_day_calendar(&mut self, pane: Pane, anchor: String, day: NaiveDate, tx: &mut Tx) {
        let day = value(day.min(self.today));
        let jump = &mut self.conv_ui_mut(pane).day_jump;
        jump.calendar = DatePickerState::with_focus(Some(day), day);
        jump.calendar_at = Some(anchor);
        tx.focus(cell_key("day-calendar", day), true);
    }

    pub(super) fn close_day_calendar(&mut self, pane: Pane) {
        self.conv_ui_mut(pane).day_jump.calendar_at = None;
    }

    /// A day picked in the calendar: close it and jump there.
    fn day_picked(&mut self, pane: Pane, day: DateValue, tx: &mut Tx) {
        self.close_day_calendar(pane);
        let (Some(channel), Some(day)) = (self.conv(pane).selected.clone(), date(day)) else {
            return;
        };
        self.command(Command::JumpToDate {
            channel,
            target: JumpTarget::Day(day),
            now: wall_now(tx),
            tz: self.tz,
        });
    }

    /// Wakes at the next local midnight, also after sleep (a wall-clock wake, no polling).
    pub(super) fn arm_midnight(&self, tx: &mut Tx) {
        tx.wake_at_wall_time_key(MIDNIGHT, next_midnight(wall_now(tx), self.tz).into());
    }
}

fn wall_now(tx: &Tx) -> DateTime<Utc> {
    tx.wall_time().into()
}

/// `AppSpec.poll`: the local day changed, so "Today" and "Yesterday" are redrawn, and the next
/// midnight is armed. True when the day moved.
pub fn poll(s: &mut State, _clock: f64, tx: &mut Tx) -> bool {
    let today = day_in(wall_now(tx), s.tz);
    let moved = today != s.today;
    s.today = today;
    s.arm_midnight(tx);
    moved
}

const CAL_GAP: f32 = z(4.0);
const CAL_PAD: f32 = z(12.0);
const CAL_RADIUS: f32 = z(8.0);

/// The calendar under the chip, while it is open. It shows at once and fades out; Esc or a press
/// outside closes it. Future days, and days before the channel existed when that is known, are
/// out of reach.
pub(super) fn calendar(s: &State, t: &Theme, pane: Pane, dark: bool) -> Option<El> {
    let at = s.conv_ui(pane).day_jump.calendar_at.as_deref()?;
    let today = value(s.today);
    let mut picker = DatePicker::new(&s.conv_ui(pane).day_jump.calendar)
        .first_day_of_week(week_start())
        .key("day-calendar")
        .label("Jump to a date")
        .today(today)
        .max(today)
        .on_edit(move |s: &mut State| &mut s.conv_ui_mut(pane).day_jump.calendar)
        .on_select_tx(move |s: &mut State, d, tx: &mut Tx| s.day_picked(pane, d, tx))
        .on_escape(move |s: &mut State, _: &mut Tx| s.close_day_calendar(pane));
    if let Some(created) = s
        .conv(pane)
        .channel_created
        .and_then(|c| DateTime::from_timestamp(c, 0))
    {
        picker = picker.min(value(day_in(created, s.tz)));
    }
    let surface = calendar_surface(
        "day-calendar-surface",
        "Jump to a date",
        picker.build(&kit(t, dark)),
        t,
        move |s: &mut State| s.close_day_calendar(pane),
    );
    Some(under(surface, at))
}

/// A calendar's popover, to be placed by [`under`] or by the caller.
pub(super) fn calendar_surface(
    key: &'static str,
    label: &'static str,
    picker: El,
    t: &Theme,
    close: impl Fn(&mut State) + 'static,
) -> El {
    bounds::surface(col().key(key))
        .role("dialog")
        .label(label)
        .padding(CAL_PAD)
        .radius(CAL_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .shadow(8.0, 24.0, t.modal_shadow)
        .child(bounds::scrolling(col().child(picker)))
        .modal(true, close)
}

/// The popover under the element keyed `anchor`.
pub(super) fn under(surface: El, anchor: &str) -> El {
    appear_now(
        FloatingPlacement::new(Placement::BottomStart)
            .gap(CAL_GAP)
            .apply(surface, anchor),
    )
}

/// The calendar's first column here.
pub(super) fn week_start() -> Weekday {
    first_weekday(system_locale().as_deref())
}

/// The locale tag of the process environment, as POSIX ranks it. Empty on a macOS app started
/// from the Finder: the calendar then starts on Monday.
fn system_locale() -> Option<String> {
    ["LC_ALL", "LC_TIME", "LANG"]
        .into_iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
}

/// The calendar's first column: the weekday the locale's region starts its week on, Monday when
/// there is no locale or no region in it (only a region known to start on Sunday, Saturday or
/// another day moves it).
fn first_weekday(locale: Option<&str>) -> Weekday {
    locale
        .and_then(Weekday::try_first_day_from_locale)
        .unwrap_or(Weekday::Monday)
}

/// The calendar's colours from the app's theme (the kit's own are Rune's neutral ones).
pub(super) fn kit(t: &Theme, dark: bool) -> Kit {
    let base = Kit::neutral(dark);
    // The selected day keeps the unpicked blue: a picked light colour is lost on the popup.
    let plain = Theme::new(dark);
    let c = rune_kit::Palette {
        bg_base: t.popup_bg,
        bg_contrast: plain.sidebar_selected_bg,
        text_contrast: plain.sidebar_selected_text,
        text_base: t.text_strong,
        text_muted: t.text_secondary,
        text_faint: t.text_tertiary,
        icon_base: t.text_strong,
        icon_muted: t.text_secondary,
        icon_faint: t.text_tertiary,
        border_focus: t.link,
        hover: t.hover_pane,
        ..base.c
    };
    Kit { c, ..base }
}

pub(super) fn value(d: NaiveDate) -> DateValue {
    DateValue::new(d.year(), d.month() as u8, d.day() as u8).expect("a calendar date")
}

pub(super) fn date(d: DateValue) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(d.year(), u32::from(d.month()), u32::from(d.day()))
}

/// The key of the day `d` in the calendar keyed `calendar`.
pub(super) fn cell_key(calendar: &str, d: DateValue) -> String {
    format!(
        "{calendar}-day-{:04}-{:02}-{:02}",
        d.year(),
        d.month(),
        d.day()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_week_starts_on_monday_unless_the_region_says_otherwise() {
        assert_eq!(first_weekday(Some("nl_BE.UTF-8")), Weekday::Monday);
        assert_eq!(first_weekday(Some("en_US.UTF-8")), Weekday::Sunday);
        assert_eq!(first_weekday(Some("C")), Weekday::Monday);
        assert_eq!(first_weekday(Some("")), Weekday::Monday);
        assert_eq!(first_weekday(None), Weekday::Monday);
    }
}
