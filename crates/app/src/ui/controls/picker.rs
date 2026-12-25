//! The popover of an app's date, time or date-time picker: typed fields over a calendar, the
//! quarter hours of the schedule dialog, or both. Core reads what is typed. A date or a time goes
//! at its pick or at Enter, a date with a time at "Set". The caller names the element it hangs
//! from and the message that owns it, so a dialog can use it too.

use super::PendingOwner;
use crate::ui::{
    State, bounds, clickable::clickable, day_jump, icons, menu, modal, pick_list,
    switcher::appear_now, theme::*,
};
use chrono::Timelike;
use rune::{
    El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, edit_access_opt, icon, row, spacer,
    text, text_input,
};
use rune_kit::{DatePicker, DatePickerState, FloatingPlacement, Placement};
use slack_core::interact::control::{Control, Kind};
use slack_core::interact::time::{step_time, typed_choice, typed_date, typed_fields, typed_time};
use slack_core::{HourClock, quarter_hours};

/// Keys of the fields: the first one is focused on open.
const DATE_KEY: &str = "app-picker-date";
const TIME_KEY: &str = "app-picker-time";
/// Where the list of times starts when none is typed: 9:00.
const FIRST_SHOWN: usize = 36;

/// What the UI keeps of an app's picker, per workspace.
#[derive(Default)]
pub(crate) struct Pickers {
    pub open: Option<Picker>,
    calendar: DatePickerState,
}

/// The open popover.
pub(crate) struct Picker {
    pub owner: PendingOwner,
    /// The key of the element it hangs from.
    pub anchor: String,
    pub control: Control,
    date: TextEdit,
    time: TextEdit,
    /// Why what is typed cannot be sent.
    error: Option<&'static str>,
}

impl Picker {
    fn has_date(&self) -> bool {
        self.control.kind != Kind::Time
    }

    fn has_time(&self) -> bool {
        self.control.kind != Kind::Date
    }
}

fn field(text: String) -> TextEdit {
    let mut e = TextEdit::new(text);
    e.set_caret(e.text.len());
    e
}

/// Puts `text` in the field being typed in, which keeps the keys.
fn refill(edit: &mut TextEdit, text: String) {
    let focused = edit.focused;
    *edit = field(text);
    edit.focused = focused;
}

fn time_key(i: usize) -> String {
    format!("app-picker-time-{i}")
}

impl State {
    /// Opens the picker of `control` under the element keyed `anchor`.
    pub(crate) fn open_app_picker(
        &mut self,
        owner: PendingOwner,
        anchor: &str,
        control: &Control,
        tx: &mut Tx,
    ) {
        self.drop_app_popups();
        self.menu = None;
        self.picker = None;
        let choice = control.selected.as_ref().map(|s| &s.choice);
        let (date, time) = typed_fields(choice, self.tz, self.settings.clock);
        self.show_in_calendar(&date);
        let p = Picker {
            owner,
            anchor: anchor.to_string(),
            control: control.clone(),
            date: field(date),
            time: field(time),
            error: None,
        };
        tx.focus(if p.has_date() { DATE_KEY } else { TIME_KEY }, true);
        self.app_picker.open = Some(p);
    }

    /// The calendar opens on the day typed, else on today.
    fn show_in_calendar(&mut self, date: &str) {
        let day = typed_date(date, self.today).ok().map(day_jump::value);
        let focus = day.unwrap_or(day_jump::value(self.today));
        self.app_picker.calendar = DatePickerState::with_focus(day, focus);
    }

    fn close_app_picker(&mut self) {
        self.app_picker.open = None;
    }

    /// Sends what the fields say, or shows why it cannot.
    fn app_picker_send(&mut self) {
        let (today, tz) = (self.today, self.tz);
        let Some(p) = &mut self.app_picker.open else {
            return;
        };
        match typed_choice(p.control.kind, &p.date.text, &p.time.text, today, tz) {
            Err(why) => p.error = Some(why),
            Ok(choice) => {
                if let Some(p) = self.app_picker.open.take() {
                    self.use_control(p.owner, &p.anchor, &p.control, choice);
                }
            }
        }
    }

    /// Enter in a field. A date still without its time moves on to it.
    fn app_picker_enter(&mut self, tx: &mut Tx) {
        match &self.app_picker.open {
            Some(p) if p.control.kind == Kind::DateTime && p.time.text.trim().is_empty() => {
                tx.focus(TIME_KEY, true);
            }
            _ => self.app_picker_send(),
        }
    }

    fn app_picker_typed(&mut self) {
        let Some(p) = &mut self.app_picker.open else {
            return;
        };
        p.error = None;
        let date = p.date.text.clone();
        if p.has_date() {
            self.show_in_calendar(&date);
        }
    }

    /// A day of the calendar: it is the choice of a date picker, and the date of the other.
    fn app_picker_day(&mut self, day: rune_kit::DateValue, tx: &mut Tx) {
        let Some(day) = day_jump::date(day) else {
            return;
        };
        let Some(p) = &mut self.app_picker.open else {
            return;
        };
        p.date = field(day.format("%Y-%m-%d").to_string());
        p.error = None;
        if p.has_time() {
            tx.focus(TIME_KEY, true);
        } else {
            self.app_picker_send();
        }
    }

    /// A row of the times: it is the choice of a time picker, and the time of the other.
    fn app_picker_time(&mut self, label: &str) {
        let Some(p) = &mut self.app_picker.open else {
            return;
        };
        refill(&mut p.time, label.to_string());
        p.error = None;
        if !p.has_date() {
            self.app_picker_send();
        }
    }

    fn app_picker_key(&mut self, ev: &KeyEvent, time: bool, tx: &mut Tx) -> bool {
        if ev.mods != Mods::NONE {
            return false;
        }
        match ev.key {
            Key::Escape => self.close_app_picker(),
            Key::Up | Key::Down if time => {
                let clock = self.settings.clock;
                if let Some(p) = &mut self.app_picker.open {
                    let (i, label) = step_time(&p.time.text, ev.key == Key::Down, clock);
                    refill(&mut p.time, label);
                    p.error = None;
                    tx.scroll_into_view(time_key(i));
                }
            }
            _ => return false,
        }
        true
    }
}

/// The popover, while open.
pub(crate) fn view(s: &State, t: &Theme, dark: bool) -> Option<El> {
    let p = s.app_picker.open.as_ref()?;
    let mut fields = row().w_full().gap(MENU_PAD);
    if p.has_date() {
        fields = fields.child(input(&p.date, false, s.settings.clock, t));
    }
    if p.has_time() {
        fields = fields.child(input(&p.time, true, s.settings.clock, t));
    }
    let mut body = row().items_start().gap(MENU_PAD);
    if p.has_date() {
        let calendar = DatePicker::new(&s.app_picker.calendar)
            .first_day_of_week(day_jump::week_start())
            .key("app-calendar")
            .label(p.control.label.clone())
            .today(day_jump::value(s.today))
            .on_edit(|s: &mut State| &mut s.app_picker.calendar)
            .on_select_tx(|s: &mut State, d, tx: &mut Tx| s.app_picker_day(d, tx))
            .on_escape(|s: &mut State, _: &mut Tx| s.close_app_picker());
        body = body.child(calendar.build(&day_jump::kit(t, dark)));
    }
    if p.has_time() {
        body = body.child(times(&p.time, s.settings.clock, t));
    }
    let mut surface = menu::surface("app-picker", t)
        .role("dialog")
        .label(p.control.label.clone())
        .padding(APP_PICKER_PAD)
        .gap(MENU_PAD)
        .child(fields)
        .children(p.error.map(|why| {
            text(why)
                .key("app-picker-error")
                .role("alert")
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.danger)
        }))
        // A short window scrolls the calendar and times, and "Set" stays.
        .child(bounds::scrolling(col().key("app-picker-body").child(body)));
    if p.control.kind == Kind::DateTime {
        let set = modal::button(
            "app-picker-set",
            "Set",
            modal::Kind::Primary,
            modal::SMALL,
            t,
            |s: &mut State, _: &mut Tx| s.app_picker_send(),
        );
        surface = surface.child(row().w_full().child(spacer()).child(set));
    }
    let surface = bounds::surface(surface).modal(true, |s: &mut State| s.close_app_picker());
    let placed = FloatingPlacement::new(Placement::BottomStart)
        .gap(MENU_GAP)
        .apply(surface, &p.anchor);
    Some(appear_now(placed))
}

/// The date or the time field.
fn input(edit: &TextEdit, time: bool, clock: HourClock, t: &Theme) -> El {
    let (key, label, hint) = if time {
        (TIME_KEY, "Time", clock.unpadded(9, 30))
    } else {
        (DATE_KEY, "Date", "2026-12-24".to_string())
    };
    let input = text_input(edit, TextStyle::new(SIDEBAR_FONT, 400.0))
        .key(key)
        .min_w(0.0)
        .grow(1.0)
        .color(t.text_body)
        .placeholder(hint, t.text_tertiary)
        .no_focus_ring()
        .label(label)
        .on_edit_opt(edit_access_opt(move |s: &mut State| {
            let p = s.app_picker.open.as_mut()?;
            Some(if time { &mut p.time } else { &mut p.date })
        }))
        .on_input_change(|s: &mut State, _: &mut Tx| s.app_picker_typed())
        .on_key_preview(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            s.app_picker_key(ev, time, tx)
        })
        .on_submit(|s: &mut State, tx: &mut Tx| s.app_picker_enter(tx));
    row()
        .w(if time { APP_TIME_W } else { APP_DATE_W })
        .h(MENU_ITEM_H)
        .px(MENU_ITEM_PAD_X)
        .radius(MENU_ITEM_RADIUS)
        .border(CONTROL_BORDER, t.composer_border)
        .center_y()
        .focus_within_ring(CONTROL_BORDER, 0.0, t.focus_ring)
        .child(input)
}

/// The quarter hours, the typed one checked.
fn times(field: &TextEdit, clock: HourClock, t: &Theme) -> El {
    let typed = typed_time(&field.text).ok();
    let hours = quarter_hours(clock);
    let at = |h: u32, m: u32| typed.is_some_and(|t| (t.hour(), t.minute()) == (h, m));
    let shown = hours
        .iter()
        .position(|(h, m, _)| at(*h, *m))
        .unwrap_or(FIRST_SHOWN);
    let rows = hours.into_iter().enumerate().map(|(i, (h, m, label))| {
        let line = row()
            .key(time_key(i))
            .role("option")
            .label(label.clone())
            .w_full()
            .h(MENU_ITEM_H)
            .px(MENU_ITEM_PAD_X)
            .radius(MENU_ITEM_RADIUS)
            .center_y()
            .child(
                text(label.clone())
                    .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                    .color(t.text_strong),
            )
            .child(spacer())
            .children(at(h, m).then(|| icon(&icons::CHECK, z(12.0)).color(t.text_strong)));
        let line = clickable(
            pick_list::active_option(line, at(h, m), field.focused),
            t.hover_pane,
            Some(move |s: &mut State| s.app_picker_time(&label)),
        )
        // The field keeps the focus: its arrows step through these.
        .focusable(false);
        if i == shown {
            line.on_mount(move |_: &mut State, tx: &mut Tx| tx.scroll_key_to(time_key(i), 0.0))
        } else {
            line
        }
    });
    let list = col()
        .key("app-picker-times")
        .role("listbox")
        .label("Times")
        .w(APP_TIME_W)
        .max_h(APP_TIMES_H)
        .children(rows);
    col().child(bounds::scrolling(list))
}
