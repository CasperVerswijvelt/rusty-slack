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
    Choice, Command, DayFrom, DayMode, DayRowView, DndSchedule, Level, ScheduleView, TimeSelect,
};

/// Key of the Channel keywords field.
pub(in crate::ui) const KEYWORDS_KEY: &str = "prefs-keywords";
/// Key of the schedule section.
const SCHEDULE_KEY: &str = "notif-schedule";
const SOUND_KEY: &str = "notif-sound";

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
    pub(super) fn save_keywords(&mut self) {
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
        .child(schedule_section(&pane.schedule_view, t))
        .child(sound_section(pane.mute_sounds, p.show_schedule, t))
}

fn section(title: &str, t: &Theme) -> El {
    col().w_full().gap(8.0).child(heading(t, title))
}

fn note(label: &str, t: &Theme) -> El {
    text(label.to_string())
        .font(TextStyle::new(FONT - 1.0, 400.0))
        .color(t.text_tertiary)
        .wrap()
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
                .focus_visible_within_ring(z(0.8), 0.0, t.accent_blue)
                .child(field),
        )
}

// Notification schedule.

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
            .has_popup(rune::HasPopup::Menu)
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

/// Menu rows keyed `{key}-{h}-{m}` from core's options; `pick` sets the chosen time.
fn time_items(
    key: &str,
    options: &[Choice<(u32, u32)>],
    pick: impl Fn(&mut DndSchedule, (u32, u32)) + Clone + 'static,
) -> Vec<Item> {
    options
        .iter()
        .map(|c| {
            let (h, m) = c.value;
            let (pick, at) = (pick.clone(), c.value);
            Item::new(format!("{key}-{h}-{m}"), c.label.clone())
                .checked(c.checked)
                .on(move |s: &mut State, _: &mut Tx| s.change_schedule(|sc| pick(sc, at)))
        })
        .collect()
}

/// A select of times.
fn time_select(
    key: &str,
    sel: &TimeSelect,
    t: &Theme,
    pick: fn(&mut DndSchedule, (u32, u32)),
) -> El {
    let (k, options) = (key.to_string(), sel.options.clone());
    select(key, &sel.label, TIME_W, t, move || {
        time_items(&k, &options, pick)
    })
}

fn schedule_section(v: &ScheduleView, t: &Theme) -> El {
    let days = {
        let options = v.days_options.clone();
        select("notif-days", &v.days_label, SELECT_W, t, move || {
            let keys = ["any", "every", "weekdays", "custom"];
            options
                .iter()
                .zip(keys)
                .map(|(c, k)| {
                    let (enabled, days) = c.value;
                    Item::new(format!("notif-days-{k}"), c.label.clone())
                        .checked(c.checked)
                        .on(move |s: &mut State, _: &mut Tx| {
                            s.change_schedule(|sc| {
                                sc.enabled = enabled;
                                sc.days = days;
                            })
                        })
                })
                .collect()
        })
    };
    let mut c = section("Notification schedule", t)
        .key(SCHEDULE_KEY)
        .child(note(
            "Notifications are held outside the hours you allow them.",
            t,
        ))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .flex_wrap()
                .center_y()
                .child(body_text("Allow notifications", t))
                .child(days),
        );
    if !v.custom_days.is_empty() {
        c = c.child(
            col().gap(DAY_GAP).children(
                v.custom_days
                    .iter()
                    .enumerate()
                    .map(|(i, day)| day_row(i, day, t)),
            ),
        );
    }
    if let Some(h) = &v.hours {
        c = c.child(
            row()
                .key("notif-times")
                .w_full()
                .gap(12.0)
                .flex_wrap()
                .center_y()
                .child(body_text("from", t))
                .child(time_select("notif-from", &h.from, t, |sc, at| sc.end = at))
                .child(body_text("to", t))
                .child(time_select("notif-to", &h.to, t, |sc, at| sc.start = at)),
        );
    }
    if v.weekend_note {
        c = c.child(note(
            "You won't receive notifications on Saturday or Sunday.",
            t,
        ));
    }
    c
}

/// A custom day: its name, then the hours notifications are allowed from and to, or "None" /
/// "All day" in the first select.
fn day_row(i: usize, day: &DayRowView, t: &Theme) -> El {
    let key = format!("notif-day-{i}");
    let from = {
        let key = format!("{key}-from");
        let k = key.clone();
        let options = day.from_options.clone();
        select(&key, &day.from_label, TIME_W, t, move || {
            options
                .iter()
                .map(|c| {
                    let value = c.value;
                    let item_key = match value {
                        DayFrom::Mode(DayMode::AllDay) => format!("{k}-none"),
                        DayFrom::Mode(_) => format!("{k}-all"),
                        DayFrom::Time((h, m)) => format!("{k}-{h}-{m}"),
                    };
                    Item::new(item_key, c.label.clone()).checked(c.checked).on(
                        move |s: &mut State, _: &mut Tx| {
                            s.change_schedule(|sc| match value {
                                DayFrom::Mode(mode) => sc.week[i].mode = mode,
                                DayFrom::Time(at) => {
                                    sc.week[i].mode = DayMode::Partial;
                                    sc.week[i].end = at;
                                }
                            })
                        },
                    )
                })
                .collect()
        })
    };
    let mut r = row()
        .key(key.clone())
        .w_full()
        .min_h(DAY_ROW_H)
        .gap(12.0)
        .flex_wrap()
        .center_y()
        .child(el().w(DAY_W).child(body_text(day.name, t)))
        .child(from);
    if let Some(to) = &day.to {
        let key = format!("{key}-to");
        let (k, options) = (key.clone(), to.options.clone());
        r = r
            .child(body_text("to", t))
            .child(select(&key, &to.label, TIME_W, t, move || {
                time_items(&k, &options, move |sc, at| {
                    sc.week[i].start = at;
                })
            }));
    }
    r
}

// Sound & appearance.

/// The pane below the schedule: scrolling it into view shows the whole schedule above it
/// (`scroll_to` is the one shot of "Set a notification schedule").
fn sound_section(muted: bool, scroll_to: bool, t: &Theme) -> El {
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
    let mut c = section("Sound & appearance", t).key(SOUND_KEY);
    if scroll_to {
        c = c.on_layout_tx(|s: &mut State, _: [f32; 4], tx: &mut Tx| {
            if let Some(p) = &mut s.prefs
                && std::mem::take(&mut p.show_schedule)
            {
                tx.scroll_into_view(SOUND_KEY);
            }
        });
    }
    c.child(clickable(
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
