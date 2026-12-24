//! The popovers of the search filters: the From and In lists with their search box, and the
//! calendar of "On", "Before" and "After". Who and where they list is `slack_core`.

use super::{
    State, avatar, bounds, day_jump, emoji_picker, icons, menu, pick_list,
    search_controls::chip_key, switcher::appear_now, theme::*,
};
use chrono::NaiveDate;
use rune::{
    El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, edit_access_opt, icon, row, spacer,
    text, text_input,
};
use rune_kit::{DatePicker, DatePickerState, FloatingPlacement, Placement};
use slack_core::{Command, DateChoice, FilterEdit, FilterKind, JumpKind, PickOption, today_in};
use std::sync::Arc;

const FIELD_KEY: &str = "search-pick-field";
const CALENDAR_KEY: &str = "search-calendar";

/// The filter a picked day makes.
pub(super) type DayChoice = fn(NaiveDate) -> DateChoice;

/// The open popover.
pub(super) enum Open {
    /// From or In.
    Pick {
        kind: FilterKind,
        /// Boxed: much larger than a calendar.
        field: Box<TextEdit>,
        /// The row the arrows are on.
        sel: usize,
    },
    Calendar {
        title: &'static str,
        choice: DayChoice,
        /// The latest day offered.
        last: NaiveDate,
        days: DatePickerState,
    },
}

impl State {
    /// Opens the picker of `kind` under its chip, the search box focused.
    pub(super) fn open_search_pick(&mut self, kind: FilterKind, tx: &mut Tx) {
        self.menu = None;
        self.search.controls.open = Some(Open::Pick {
            kind,
            field: Box::default(),
            sel: 0,
        });
        // The In picker reads its direct message people from the same answer.
        self.command(Command::SearchPeopleOptions {
            text: String::new(),
        });
        tx.focus(FIELD_KEY, true);
    }

    /// The calendar under the Date chip, on today.
    pub(super) fn open_search_calendar(
        &mut self,
        title: &'static str,
        choice: DayChoice,
        tx: &mut Tx,
    ) {
        let today = today_in(self.tz);
        let last = choice(today).latest_day(today);
        let focus = day_jump::value(last);
        self.search.controls.open = Some(Open::Calendar {
            title: title.trim_end_matches('.'),
            choice,
            last,
            days: DatePickerState::with_focus(None, focus),
        });
        tx.focus(day_jump::cell_key(CALENDAR_KEY, focus), true);
    }

    /// What the open picker lists. `typed`: only what answers the text in its box, which Enter
    /// picks from.
    fn search_options(&self, typed: bool) -> Arc<Vec<PickOption>> {
        let Some(Open::Pick { kind, field, .. }) = &self.search.controls.open else {
            return Arc::default();
        };
        if *kind == FilterKind::In {
            return Arc::new(self.view.place_options(&field.text));
        }
        (self.view.search.as_ref())
            .and_then(|v| v.people_options.as_ref())
            .filter(|p| !typed || p.text == field.text)
            .map_or_else(Arc::default, |p| p.options.clone())
    }

    fn search_pick_typed(&mut self) {
        let Some(Open::Pick { kind, field, sel }) = &mut self.search.controls.open else {
            return;
        };
        *sel = 0;
        if *kind == FilterKind::From {
            let text = field.text.clone();
            self.command(Command::SearchPeopleOptions { text });
        }
    }

    fn search_pick_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.mods != Mods::NONE {
            return false;
        }
        let len = self.search_options(false).len();
        match ev.key {
            Key::Escape => {
                self.search.controls.close();
            }
            Key::Up | Key::Down => {
                if let Some(Open::Pick { sel, .. }) = &mut self.search.controls.open
                    && len > 0
                {
                    let step = if ev.key == Key::Down { 1 } else { len - 1 };
                    *sel = (*sel + step) % len;
                    let at = *sel;
                    if let Some(o) = self.search_options(false).get(at) {
                        tx.scroll_into_view(option_key(&o.id));
                    }
                }
            }
            _ => return false,
        }
        true
    }

    fn search_pick_enter(&mut self) {
        let Some(Open::Pick { sel, .. }) = self.search.controls.open else {
            return;
        };
        if let Some(o) = self.search_options(true).get(sel) {
            self.search_edit(o.edit.clone());
        }
    }

    /// A day picked in the calendar.
    fn search_day(&mut self, day: rune_kit::DateValue) {
        let Some(Open::Calendar { choice, .. }) = self.search.controls.open else {
            return;
        };
        if let Some(day) = day_jump::date(day) {
            self.search_edit(FilterEdit::Date(choice(day)));
        }
    }
}

fn option_key(id: &str) -> String {
    format!("search-opt-{id}")
}

/// The popover, while open.
pub(super) fn view(s: &State, t: &Theme, dark: bool) -> Option<El> {
    s.view_state().search.as_ref()?;
    let (surface, anchor) = match s.search.controls.open.as_ref()? {
        Open::Pick { kind, field, sel } => (pick(s, *kind, field, *sel, t), chip_key(*kind)),
        Open::Calendar {
            title, last, days, ..
        } => (
            calendar(s, title, *last, days, t, dark),
            chip_key(FilterKind::Date),
        ),
    };
    let surface = bounds::surface(surface).modal(true, |s: &mut State| {
        s.search.controls.close();
    });
    Some(appear_now(
        FloatingPlacement::new(Placement::BottomStart)
            .gap(MENU_GAP)
            .apply(surface, anchor),
    ))
}

fn calendar(
    s: &State,
    title: &str,
    last: NaiveDate,
    days: &DatePickerState,
    t: &Theme,
    dark: bool,
) -> El {
    let today = day_jump::value(today_in(s.tz));
    let label = format!("{title} date");
    let picker = DatePicker::new(days)
        .first_day_of_week(day_jump::week_start())
        .key(CALENDAR_KEY)
        .label(label.clone())
        .today(today)
        .max(day_jump::value(last))
        .on_edit(|s: &mut State| {
            let c = &mut s.search.controls;
            match &mut c.open {
                Some(Open::Calendar { days, .. }) => days,
                // Gone: the calendar is leaving.
                _ => &mut c.spare,
            }
        })
        .on_select_tx(|s: &mut State, d, _: &mut Tx| s.search_day(d))
        .on_escape(|s: &mut State, _: &mut Tx| {
            s.search.controls.close();
        });
    menu::surface("search-calendar-surface", t)
        .role("dialog")
        .label(label.clone())
        .padding(MENU_ITEM_PAD_X)
        .gap(MENU_PAD)
        .child(
            text(label)
                .font(TextStyle::new(SIDEBAR_FONT, 700.0))
                .color(t.text_strong),
        )
        .child(picker.build(&day_jump::kit(t, dark)))
}

fn pick(s: &State, kind: FilterKind, field: &TextEdit, sel: usize, t: &Theme) -> El {
    let (label, hint) = if kind == FilterKind::From {
        ("From filter", "Search people")
    } else {
        ("In filter", "Search channels and people")
    };
    let input = text_input(field, TextStyle::new(PICKER_SEARCH_FONT, 400.0))
        .key(FIELD_KEY)
        .single_line()
        .min_w(0.0)
        .grow(1.0)
        .color(t.text_body)
        .placeholder(hint, t.text_tertiary)
        .no_focus_ring()
        .label(hint)
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            match &mut s.search.controls.open {
                Some(Open::Pick { field, .. }) => Some(field),
                _ => None,
            }
        }))
        .on_input_change(|s: &mut State, _: &mut Tx| s.search_pick_typed())
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| s.search_pick_key(ev, tx))
        .on_submit(|s: &mut State, _: &mut Tx| s.search_pick_enter());
    let options = s.search_options(false);
    let mut list = col()
        .key("search-pick-list")
        .role("listbox")
        .label(label)
        .w_full()
        .max_h(SEARCH_PICKER_LIST_H)
        .children(
            options
                .iter()
                .enumerate()
                .map(|(i, o)| option(s, kind, o, i == sel, t)),
        );
    if options.is_empty() {
        // People not answered yet show nothing rather than "No matches".
        let answered = kind == FilterKind::In
            || (s.view_state().search.as_ref())
                .and_then(|v| v.people_options.as_ref())
                .is_some_and(|p| p.text == field.text);
        if answered {
            list = list.child(
                row().w_full().h(pick_list::ROW_H).center().child(
                    text("No matches")
                        .font(TextStyle::new(SECONDARY_FONT, 400.0))
                        .color(t.text_tertiary),
                ),
            );
        }
    }
    menu::surface("search-picker", t)
        .role("dialog")
        .label(label)
        .w(SEARCH_PICKER_W)
        .gap(MENU_PAD)
        .child(emoji_picker::search_box(input, t))
        .child(bounds::scrolling(list))
}

fn option(s: &State, kind: FilterKind, o: &PickOption, current: bool, t: &Theme) -> El {
    let mark_kind = match (o.prefix, o.private) {
        ("#", _) => JumpKind::Channel,
        (_, true) => JumpKind::PrivateChannel,
        _ => JumpKind::Dm,
    };
    let lead = if kind == FilterKind::From {
        avatar::tile(
            s,
            o.avatar.as_ref(),
            o.tile.clone(),
            pick_list::ROW_AVATAR,
            MENU_ITEM_RADIUS,
            SECONDARY_FONT,
            (t.badge_text, t.badge_bg),
        )
    } else {
        pick_list::mark(
            s,
            mark_kind,
            o.avatar.as_ref(),
            &o.tile,
            ("search-mark", &o.id),
            pick_list::ROW_AVATAR,
            t,
        )
    };
    let line = pick_list::row_line(option_key(&o.id))
        .label(o.name.clone())
        .checked(o.checked)
        .child(lead)
        .child(
            text(o.name.clone())
                .font(TextStyle::new(pick_list::TEXT_SIZE, 400.0))
                .color(t.text_strong)
                .truncate()
                .min_w(0.0)
                .shrink(),
        )
        .child(spacer())
        .children(
            o.checked
                .then(|| icon(&icons::CHECK, z(12.0)).color(t.text_strong)),
        );
    let edit = o.edit.clone();
    pick_list::option(
        line,
        current,
        Some(move |s: &mut State| s.search_edit(edit.clone())),
        t,
    )
}
