//! Preferences > Notifications (slack-ui.md "Preferences > Notifications pane"): the global
//! level, Channel keywords, the notification schedule and "Mute all sounds from Slack". What
//! each control shows comes from core's `NotifyPane`; a pick sends its command, and a refused
//! write is reverted and toasted by core.

use super::{FIELD_H, FONT, PAD, Prefs, heading};
use crate::ui::{
    State,
    clickable::clickable,
    icons,
    menu::{Anchor, Item, Menu},
    theme::*,
};
use rune::{
    Color, El, Key, KeyEvent, Mods, ScrollSpec, TextEdit, TextStyle, Tx, col, edit_access_opt, el,
    icon, row, spacer, text, text_input,
};
use rune_kit::Placement;
use slack_core::{
    Command, DayMode, DaySchedule, Days, DndSchedule, Level, SCHEDULE_DAYS, half_hours,
};

/// Key of the Channel keywords field.
pub(in crate::ui) const KEYWORDS_KEY: &str = "prefs-keywords";

const RADIO: f32 = 18.0;
const ROW_H: f32 = 32.0;
const SELECT_W: f32 = 150.0;
const TIME_W: f32 = 110.0;
const DAY_W: f32 = 120.0;
const DAY_ROW_H: f32 = 36.0;
const DAY_GAP: f32 = 16.0;
const SWITCH_W: f32 = 36.0;
const SWITCH_H: f32 = 20.0;
const MENU_MAX_H: f32 = 260.0;

const LEVELS: [(Level, &str); 3] = [
    (Level::Everything, "notif-level-everything"),
    (Level::Mentions, "notif-level-mentions"),
    (Level::Nothing, "notif-level-nothing"),
];

impl State {
    /// Sends the keywords field's text, once per change (Enter, then the blur that follows).
    fn save_keywords(&mut self) {
        let Some(p) = &mut self.prefs else { return };
        let text = p.keywords.text.clone();
        if text == p.keywords_sent {
            return;
        }
        p.keywords_sent = text.clone();
        self.command(Command::SetKeywords { text });
    }

    /// The keywords core shows changed (Preferences opened before they loaded, or a refused write
    /// reverted): an untouched field follows them.
    pub(in crate::ui) fn keywords_view_taken(&mut self, next: &slack_core::ViewState) {
        let Some(p) = &mut self.prefs else { return };
        let shown = &next.notify_pane.keywords_text;
        if p.keywords.text == p.keywords_sent && *shown != p.keywords_sent {
            p.keywords = TextEdit::new(shown.clone());
            p.keywords_sent = shown.clone();
        }
    }

    /// Sends the schedule as `f` changes it from what core shows now.
    fn change_schedule(&mut self, f: impl FnOnce(&mut DndSchedule)) {
        let mut schedule = self.view_state().notify_pane.schedule.clone();
        f(&mut schedule);
        self.command(Command::SetSchedule(schedule));
    }
}

/// The section, scrolling inside the modal.
pub(super) fn pane(s: &State, p: &Prefs, t: &Theme) -> El {
    let pane = &s.view_state().notify_pane;
    col()
        .w_full()
        .h_full()
        .px(PAD)
        .py(PAD)
        .gap(22.0)
        .scroll(ScrollSpec::default())
        .child(level_section(pane.global, t))
        .child(keywords_section(p, t))
        .child(schedule_section(&pane.schedule, t))
        .child(sound_section(pane.mute_sounds, t))
}

fn section(title: &str, t: &Theme) -> El {
    col().w_full().gap(8.0).child(heading(t, title))
}

fn note(label: &str, t: &Theme) -> El {
    text(label.to_string())
        .font(TextStyle::new(FONT - 1.0, 400.0))
        .color(t.text_tertiary)
}

fn body_text(label: &str, t: &Theme) -> El {
    text(label.to_string())
        .font(TextStyle::new(FONT, 400.0))
        .color(t.text_strong)
}

// What to notify you about.

fn level_section(current: Level, t: &Theme) -> El {
    section("What to notify you about", t).children(LEVELS.map(|(level, key)| {
        let ring = if level == current {
            t.accent_blue
        } else {
            t.checkbox_border
        };
        let dot = el()
            .size(RADIO / 2.0, RADIO / 2.0)
            .radius(RADIO / 4.0)
            .fill(if level == current {
                t.accent_blue
            } else {
                Color::TRANSPARENT
            });
        clickable(
            row()
                .key(key)
                .role("radio")
                .label(level.pane_label())
                .checked(level == current)
                .w_full()
                .h(ROW_H)
                .px(8.0)
                .gap(12.0)
                .center_y()
                .radius(6.0)
                .child(
                    row()
                        .size(RADIO, RADIO)
                        .radius(RADIO / 2.0)
                        .border(1.5, ring)
                        .center()
                        .child(dot),
                )
                .child(body_text(level.pane_label(), t)),
            t.hover_pane,
            Some(move |s: &mut State| s.command(Command::SetGlobalLevel(level))),
        )
    }))
}

// Channel keywords.

fn keywords_section(p: &Prefs, t: &Theme) -> El {
    let field = text_input(&p.keywords, TextStyle::new(FONT + 1.0, 400.0))
        .key(KEYWORDS_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Add keywords, separated by commas", t.text_tertiary)
        .no_focus_ring()
        .label("Channel keywords")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.prefs.as_mut().map(|p| &mut p.keywords)
        }))
        .on_submit(|s: &mut State, _: &mut Tx| s.save_keywords())
        .on_focus_lost(|s: &mut State, _: &mut Tx| s.save_keywords())
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.mods == Mods::NONE && ev.key == Key::Escape {
                s.save_keywords();
                s.close_prefs();
                return true;
            }
            false
        });
    section("Channel keywords", t)
        .child(note(
            "You will be notified about messages that contain these words, in any case.",
            t,
        ))
        .child(
            row()
                .w_full()
                .h(FIELD_H)
                .px(10.0)
                .radius(6.0)
                .fill(t.pane_bg)
                .border(1.0, t.border_strong)
                .center_y()
                .child(field),
        )
}

// Notification schedule.

/// How the schedule is named in the select: off is "Any time".
fn days_label(sc: &DndSchedule) -> &'static str {
    match (sc.enabled, sc.days) {
        (false, _) => "Any time",
        (true, Days::Every) => "Every day",
        (true, Days::Weekdays) => "Weekdays",
        (true, Days::Custom) => "Custom",
    }
}

/// The select's label for a time of day: midnight at either end of it.
fn time_label(options: &[(u32, u32, String)], at: (u32, u32)) -> String {
    options
        .iter()
        .find(|(h, m, _)| (*h, *m) == at)
        .map_or_else(|| "Midnight".to_string(), |(_, _, l)| l.clone())
}

/// A box that shows `label` and opens `items` as a menu under it.
fn select(
    key: &str,
    label: &str,
    w: f32,
    t: &Theme,
    items: impl Fn() -> Vec<Item> + 'static,
) -> El {
    let menu_key = format!("{key}-menu");
    let anchor = key.to_string();
    clickable(
        row()
            .key(key.to_string())
            .role("button")
            .label(label.to_string())
            .w(w)
            .h(FIELD_H)
            .px(10.0)
            .gap(6.0)
            .radius(6.0)
            .fill(t.pane_bg)
            .border(1.0, t.border_strong)
            .center_y()
            .child(body_text(label, t))
            .child(spacer())
            .child(icon(&icons::CHEVRON_DOWN, 14.0).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(move |s: &mut State| {
            let anchor = Anchor::Element {
                key: anchor.clone(),
                placement: Placement::BottomStart,
                gap: MENU_GAP,
            };
            s.open_menu(
                Menu::new(&menu_key, anchor, items())
                    .width(w)
                    .max_height(MENU_MAX_H),
            );
        }),
    )
}

/// Every half hour as menu rows keyed `{key}-{h}-{m}`; `pick` sets the chosen one.
fn time_items(
    key: &str,
    current: Option<(u32, u32)>,
    pick: impl Fn(&mut DndSchedule, (u32, u32)) + Clone + 'static,
) -> Vec<Item> {
    half_hours()
        .into_iter()
        .map(|(h, m, label)| {
            let pick = pick.clone();
            Item::new(format!("{key}-{h}-{m}"), label)
                .checked(current == Some((h, m)))
                .on(move |s: &mut State, _: &mut Tx| s.change_schedule(|sc| pick(sc, (h, m))))
        })
        .collect()
}

fn schedule_section(sc: &DndSchedule, t: &Theme) -> El {
    let options = half_hours();
    let days = {
        let cur = (sc.enabled, sc.days);
        let row_of = move |key: &str, label: &str, on: (bool, Days)| {
            Item::new(key, label)
                .checked(cur == on || (!on.0 && !cur.0))
                .on(move |s: &mut State, _: &mut Tx| {
                    s.change_schedule(|sc| {
                        sc.enabled = on.0;
                        sc.days = on.1;
                    })
                })
        };
        select("notif-days", days_label(sc), SELECT_W, t, move || {
            vec![
                row_of("notif-days-any", "Any time", (false, Days::Every)),
                row_of("notif-days-every", "Every day", (true, Days::Every)),
                row_of("notif-days-weekdays", "Weekdays", (true, Days::Weekdays)),
                row_of("notif-days-custom", "Custom", (true, Days::Custom)),
            ]
        })
    };
    let mut c = section("Notification schedule", t)
        .child(note(
            "Notifications are held outside the hours you allow them.",
            t,
        ))
        .child(
            row()
                .gap(12.0)
                .center_y()
                .child(body_text("Allow notifications", t))
                .child(days),
        );
    if !sc.enabled {
        return c;
    }
    match sc.days {
        Days::Custom => {
            c = c.child(
                col().gap(DAY_GAP).children(
                    sc.week
                        .iter()
                        .enumerate()
                        .map(|(i, day)| day_row(i, day, &options, t)),
                ),
            );
        }
        Days::Every | Days::Weekdays => {
            let (start, end) = (sc.start, sc.end);
            c = c.child(
                row()
                    .key("notif-times")
                    .gap(12.0)
                    .center_y()
                    .child(body_text("from", t))
                    .child(select(
                        "notif-from",
                        &time_label(&options, end),
                        TIME_W,
                        t,
                        move || time_items("notif-from", Some(end), |sc, at| sc.end = at),
                    ))
                    .child(body_text("to", t))
                    .child(select(
                        "notif-to",
                        &time_label(&options, start),
                        TIME_W,
                        t,
                        move || time_items("notif-to", Some(start), |sc, at| sc.start = at),
                    )),
            );
            if sc.days == Days::Weekdays {
                c = c.child(note(
                    "You won't receive notifications on Saturday or Sunday.",
                    t,
                ));
            }
        }
    }
    c
}

/// A custom day: its name, then the hours notifications are allowed from and to, or "None" /
/// "All day" in the first select.
fn day_row(i: usize, day: &DaySchedule, options: &[(u32, u32, String)], t: &Theme) -> El {
    let key = format!("notif-day-{i}");
    let from_label = match day.mode {
        DayMode::AllDay => "None".to_string(),
        DayMode::Disabled => "All day".to_string(),
        DayMode::Partial => time_label(options, day.end),
    };
    let (mode, start, end) = (day.mode, day.start, day.end);
    let mode_item = move |key: String, label: &'static str, to: DayMode| {
        Item::new(key, label)
            .checked(mode == to)
            .on(move |s: &mut State, _: &mut Tx| s.change_schedule(|sc| sc.week[i].mode = to))
    };
    let from = {
        let key = format!("{key}-from");
        let k = key.clone();
        select(&key, &from_label, TIME_W, t, move || {
            let mut items = vec![
                mode_item(format!("{k}-none"), "None", DayMode::AllDay),
                mode_item(format!("{k}-all"), "All day", DayMode::Disabled),
            ];
            let current = (mode == DayMode::Partial).then_some(end);
            items.extend(time_items(&k, current, move |sc, at| {
                sc.week[i].mode = DayMode::Partial;
                sc.week[i].end = at;
            }));
            items
        })
    };
    let mut r = row()
        .key(key.clone())
        .h(DAY_ROW_H)
        .gap(12.0)
        .center_y()
        .child(el().w(DAY_W).child(body_text(SCHEDULE_DAYS[i], t)))
        .child(from);
    if mode == DayMode::Partial {
        let key = format!("{key}-to");
        let k = key.clone();
        r = r.child(body_text("to", t)).child(select(
            &key,
            &time_label(options, start),
            TIME_W,
            t,
            move || {
                time_items(&k, Some(start), move |sc, at| {
                    sc.week[i].start = at;
                })
            },
        ));
    }
    r
}

// Sound & appearance.

fn sound_section(muted: bool, t: &Theme) -> El {
    let knob = el()
        .size(SWITCH_H - 4.0, SWITCH_H - 4.0)
        .radius(SWITCH_H / 2.0 - 2.0)
        .fill(Color::WHITE);
    let mut track = row()
        .w(SWITCH_W)
        .h(SWITCH_H)
        .px(2.0)
        .radius(SWITCH_H / 2.0)
        .center_y()
        .fill(if muted {
            t.accent_blue
        } else {
            t.checkbox_border
        });
    track = if muted {
        track.child(spacer()).child(knob)
    } else {
        track.child(knob).child(spacer())
    };
    section("Sound & appearance", t).child(clickable(
        row()
            .key("notif-mute-sounds")
            .role("switch")
            .label("Mute all sounds from Slack")
            .checked(muted)
            .w_full()
            .h(ROW_H)
            .px(8.0)
            .gap(12.0)
            .center_y()
            .radius(6.0)
            .child(track)
            .child(body_text("Mute all sounds from Slack", t)),
        t.hover_pane,
        Some(move |s: &mut State| s.command(Command::SetMuteSounds(!muted))),
    ))
}
