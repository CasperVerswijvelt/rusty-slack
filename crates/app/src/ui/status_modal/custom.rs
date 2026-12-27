//! The end of a status chosen by date and time, its calendar and time menu, and the pause that
//! goes with a status. What the fields say is `slack_core::StatusDialog`.

use super::super::day_jump::{calendar_surface, cell_key, date, kit, under, value, week_start};
use super::super::switcher::{appear_now, fade_through_slot};
use super::super::time_field::{select_field, time_label, time_menu};
use super::super::{
    State, checkbox,
    clickable::DISABLED,
    clickable::{roomy, tall},
    theme::*,
};
use super::TEXT_SIZE;
use chrono::NaiveDate;
use rune::{Color, El, HasPopup, TextStyle, Tx, col, row, text};
use rune_kit::{DatePicker, DatePickerState, DateValue};

const DATE_KEY: &str = "status-date";
const TIME_KEY: &str = "status-time";
const CALENDAR_KEY: &str = "status-calendar";
pub(super) const PAUSE_KEY: &str = "status-pause";
const TIME_W: f32 = 180.0;
const NOTE_SIZE: f32 = 13.0;
/// From this window height the calendar (262 high) fits above or below the field wherever the
/// field is; a lower window has it in the middle.
const ROOM_FOR_CALENDAR: f32 = 600.0;

/// "Choose date and time": the fields under the select.
pub(super) struct Custom {
    /// As `StatusDialog::custom_end` reads it.
    pub(super) date: String,
    pub(super) time: (u32, u32),
    pub(super) calendar_open: bool,
}

impl State {
    /// The "Clear after" menu's last item.
    pub(super) fn choose_custom_end(&mut self, tx: &mut Tx) {
        let (date, time) = self.view.status_dialog.custom_default();
        if let Some(m) = &mut self.status_modal
            && m.custom.is_none()
        {
            m.custom = Some(Custom {
                date,
                time,
                calendar_open: false,
            });
        }
        // A low window has the fields below what it shows.
        tx.scroll_into_view(PAUSE_KEY.to_string());
    }

    fn open_status_calendar(&mut self, tx: &mut Tx) {
        let today = self.view.status_dialog.today();
        let Some(c) = self.status_modal.as_mut().and_then(|m| m.custom.as_mut()) else {
            return;
        };
        let day = NaiveDate::parse_from_str(&c.date, "%Y-%m-%d").map_or(today, |d| d.max(today));
        let day = value(day);
        c.calendar_open = true;
        self.status_calendar = DatePickerState::with_focus(Some(day), day);
        tx.focus(cell_key(CALENDAR_KEY, day), true);
    }

    /// Closes the calendar; whether it was open.
    pub(super) fn close_status_calendar(&mut self) -> bool {
        let custom = self.status_modal.as_mut().and_then(|m| m.custom.as_mut());
        custom.is_some_and(|c| std::mem::replace(&mut c.calendar_open, false))
    }

    fn status_day_picked(&mut self, day: DateValue) {
        self.close_status_calendar();
        let custom = self.status_modal.as_mut().and_then(|m| m.custom.as_mut());
        if let (Some(c), Some(day)) = (custom, date(day)) {
            c.date = day.format("%Y-%m-%d").to_string();
        }
    }

    fn open_status_time_menu(&mut self, tx: &mut Tx) {
        let custom = self.status_modal.as_ref().and_then(|m| m.custom.as_ref());
        let Some(current) = custom.map(|c| c.time) else {
            return;
        };
        let menu = time_menu(
            "status-time-menu",
            TIME_KEY,
            current,
            self.settings.clock,
            TIME_W,
            |s, time| {
                let custom = s.status_modal.as_mut().and_then(|m| m.custom.as_mut());
                if let Some(c) = custom {
                    c.time = time;
                }
            },
        );
        self.open_menu_at_choice(menu, tx);
    }
}

/// The date and time fields.
pub(super) fn fields(s: &State, c: &Custom, t: &Theme) -> El {
    let tz = s.view.status_dialog.tz;
    let day = slack_core::date_field_label(&c.date, tz).unwrap_or_else(|| c.date.clone());
    let date = select_field(
        DATE_KEY,
        "Date",
        day,
        HasPopup::Dialog,
        t,
        |s: &mut State, tx: &mut Tx| s.open_status_calendar(tx),
    );
    let time = select_field(
        TIME_KEY,
        "Time",
        time_label(s.settings.clock, c.time),
        HasPopup::Menu,
        t,
        |s: &mut State, tx: &mut Tx| s.open_status_time_menu(tx),
    );
    row()
        .w_full()
        .pt(z(12.0))
        .gap(z(12.0))
        .child(date.grow(1.0).min_w(0.0))
        .child(time.w(TIME_W))
}

/// "Pause notifications" and the line under it. Without an end it is off and says why.
pub(super) fn pause_row(on: bool, endless: bool, hint: Option<&str>, t: &Theme) -> El {
    let on = on && !endless;
    let label = "Pause notifications";
    let color = if endless {
        t.text_tertiary
    } else {
        t.text_strong
    };
    let target = row()
        .key(PAUSE_KEY)
        .role("checkbox")
        .label(label)
        .checked(on);
    let line = row()
        .gap(CHECKBOX_GAP)
        .center_y()
        .child(checkbox::checkbox(on, z(14.0), t))
        .child(
            text(label)
                .font(TextStyle::new(TEXT_SIZE, 400.0))
                .color(color),
        );
    // The box is the control: no hover fill.
    let line = if endless {
        roomy(target, line, tall(), Color::TRANSPARENT, DISABLED)
    } else {
        roomy(
            target,
            line,
            tall(),
            Color::TRANSPARENT,
            Some(|s: &mut State| {
                if let Some(m) = &mut s.status_modal {
                    m.pause = !m.pause;
                }
            }),
        )
        .press_on_return()
    };
    let note = match endless {
        true => Some("Choose when to clear the status first"),
        false => hint.filter(|_| on),
    };
    let hint = note.map(|n| note_line("status-pause-hint", n, t.text_secondary, 4.0));
    col()
        .w_full()
        .child(row().w_full().child(line))
        .child(fade_through_slot(hint).w_full())
}

/// What is wrong with the chosen end, under the fields.
pub(super) fn error(reason: Option<&'static str>, t: &Theme) -> El {
    let line = reason.map(|r| note_line("status-error", r, t.danger, 8.0));
    fade_through_slot(line.map(|(key, l)| (key, l.role("alert")))).w_full()
}

/// A small line `gap` under what it is about, for a slot.
fn note_line(key: &str, words: &str, color: Color, gap: f32) -> (String, El) {
    let line = text(words)
        .font(TextStyle::new(NOTE_SIZE, 400.0))
        .color(color)
        .wrap()
        .w_full()
        .min_w(0.0);
    (key.to_string(), line.pt(z(gap)))
}

/// The calendar under the date field, over the dialog.
pub(in super::super) fn calendar(s: &State, t: &Theme, dark: bool, window_h: f32) -> Option<El> {
    let c = s.status_modal.as_ref()?.custom.as_ref()?;
    if !c.calendar_open {
        return None;
    }
    let dialog = &s.view.status_dialog;
    let (today, last) = (dialog.today(), dialog.last_day());
    let picker = DatePicker::new(&s.status_calendar)
        .first_day_of_week(week_start())
        .key(CALENDAR_KEY)
        .label("Date")
        .today(value(today))
        .min(value(today))
        .max(value(last))
        .on_edit(|s: &mut State| &mut s.status_calendar)
        .on_select_tx(|s: &mut State, d, _: &mut Tx| s.status_day_picked(d))
        .on_escape(|s: &mut State, _: &mut Tx| {
            s.close_status_calendar();
        });
    let surface = calendar_surface(
        "status-calendar-surface",
        "Date",
        picker.build(&kit(t, dark)),
        t,
        |s: &mut State| {
            s.close_status_calendar();
        },
    );
    if window_h >= ROOM_FOR_CALENDAR {
        return Some(under(surface, DATE_KEY));
    }
    let layer = col()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .child(surface);
    Some(appear_now(layer))
}
