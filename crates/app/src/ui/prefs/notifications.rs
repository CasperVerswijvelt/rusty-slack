//! Preferences > Notifications (slack-ui.md "Preferences > Notifications pane"): the global
//! level, Channel keywords, the notification schedule and "Mute all sounds from Slack". What
//! each control shows comes from core's `NotifyPane`; a pick sends its command, and a refused
//! write is reverted and toasted by core.

use super::{
    FIELD_H, FONT, Prefs, Section, exceptions, heading, notify_here, page,
    rows::{escape_closes_prefs, input_box, radio_row, switch_row},
};
use crate::ui::{
    State,
    clickable::clickable,
    icons,
    menu::{Anchor, Item, Menu},
    theme::*,
};
use rune::{
    El, FocusGroupAxis, TextEdit, TextStyle, Tx, col, edit_access_opt, el, icon, row, spacer, text,
    text_input,
};
use rune_kit::Placement;
use slack_core::{
    Choice, Command, DayFrom, DayMode, DayRowView, DndSchedule, FormKey, FormText, Level,
    ScheduleView, Settings, TimeSelect, menu_value_label, schedule_time_name,
};

pub(super) const SECTION: Section = Section {
    label: "Notifications",
    nav: "prefs-nav-notifications",
    body: "prefs-notifications",
    pane,
};

/// Key of the Channel keywords field.
const KEYWORDS_KEY: &str = "prefs-keywords";
/// Key of the schedule section.
const SCHEDULE_KEY: &str = "notif-schedule";
const SOUND_KEY: &str = "notif-sound";

pub(super) const SELECT_W: f32 = 150.0;
const TIME_W: f32 = 110.0;
const DAY_W: f32 = 120.0;
const DAY_ROW_H: f32 = 36.0;
const DAY_GAP: f32 = 16.0;
const MENU_MAX_H: f32 = 260.0;

pub(super) const LEVELS: [(Level, &str); 3] = [
    (Level::Everything, "notif-level-everything"),
    (Level::Mentions, "notif-level-mentions"),
    (Level::Nothing, "notif-level-nothing"),
];

impl State {
    /// Sends the keywords field's text, once per change (Enter, then the blur that follows).
    pub(super) fn save_keywords(&mut self) {
        let Some(p) = &mut self.prefs else { return };
        let text = p.keywords.text.clone();
        if text == p.keywords_sent || p.keywords_held.as_ref() == Some(&text) {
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
        let refused = matches!(
            next.refused_form(&FormKey::Keywords),
            Some(FormText::Text(typed)) if *typed == p.keywords.text
        );
        if refused && *shown != p.keywords.text {
            p.keywords_sent = shown.clone();
            p.keywords_held = Some(p.keywords.text.clone());
        } else if p.keywords.text == p.keywords_sent && *shown != p.keywords_sent {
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

fn pane(s: &State, p: &Prefs, t: &Theme, _: bool) -> El {
    let pane = &s.view_state().notify_pane;
    page(22.0)
        .child(note(
            "Saved to Slack for the active workspace only, except under \"On this computer\".",
            t,
        ))
        .child(level_section(pane.global, t))
        .child(exceptions::view(s, t))
        .child(keywords_section(p, t))
        .child(schedule_section(&pane.schedule_view, t))
        .child(sound_section(
            pane.mute_sounds,
            s.settings.send_sound,
            p.show_schedule,
            t,
        ))
        .child(notify_here::view(s, t))
}

pub(super) fn section(title: &str, t: &Theme) -> El {
    col().w_full().gap(8.0).child(heading(t, title))
}

pub(super) fn note(label: &str, t: &Theme) -> El {
    text(label.to_string())
        .font(TextStyle::new(FONT - 1.0, 400.0))
        .color(t.text_tertiary)
        .wrap()
}

pub(super) fn body_text(label: &str, t: &Theme) -> El {
    text(label.to_string())
        .font(TextStyle::new(FONT, 400.0))
        .color(t.text_strong)
}

// What to notify you about.

fn level_section(current: Level, t: &Theme) -> El {
    // Tab enters on the checked one.
    let checked = LEVELS.iter().find(|(level, _)| *level == current);
    let rows = LEVELS.map(|(level, key)| {
        radio_row(
            key,
            level.pane_label(),
            level == current,
            move |s: &mut State| s.command(Command::SetGlobalLevel(level)),
            t,
        )
    });
    // One Tab stop. The arrows only move: a choice goes to Slack at once.
    let group = col()
        .role("radiogroup")
        .label("What to notify you about")
        .w_full()
        .gap(8.0)
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Vertical)
        .no_focus_follows()
        .focus_group_active(checked.map_or("", |(_, key)| *key))
        .children(rows);
    section("What to notify you about", t).child(group)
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
        .on_submit(|s: &mut State, _: &mut Tx| {
            if let Some(p) = &mut s.prefs {
                p.keywords_held = None;
            }
            s.save_keywords()
        })
        .on_focus_lost(|s: &mut State, _: &mut Tx| s.save_keywords())
        .on_key_preview(escape_closes_prefs);
    section("Channel keywords", t)
        .child(note(
            "You will be notified about messages that contain these words, in any case.",
            t,
        ))
        .child(input_box(false, t).w_full().child(field))
}

// Notification schedule.

/// A box that shows `label` and opens `items` as a menu under it. `what` names what it sets.
pub(super) fn select(
    key: &str,
    label: &str,
    what: &str,
    w: f32,
    enabled: bool,
    t: &Theme,
    items: impl Fn() -> Vec<Item> + 'static,
) -> El {
    let menu_key = format!("{key}-menu");
    let anchor = key.to_string();
    let field = clickable(
        row()
            .key(key.to_string())
            .role("button")
            .has_popup(rune::HasPopup::Menu)
            .label(menu_value_label(label, what))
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
            .child(icon(&icons::CHEVRON_DOWN_14, 14.0).color(t.toolbar_glyph)),
        t.hover_pane,
        enabled.then_some(move |s: &mut State, tx: &mut Tx| {
            let anchor = Anchor::Element {
                key: anchor.clone(),
                placement: Placement::BottomStart,
                gap: MENU_GAP,
            };
            let menu = Menu::new(&menu_key, anchor, items())
                .width(w)
                .max_height(MENU_MAX_H);
            s.open_menu_at_choice(menu, tx);
        }),
    );
    field.press_on_return()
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
    what: &str,
    t: &Theme,
    pick: fn(&mut DndSchedule, (u32, u32)),
) -> El {
    let (k, options) = (key.to_string(), sel.options.clone());
    select(key, &sel.label, what, TIME_W, true, t, move || {
        time_items(&k, &options, pick)
    })
}

fn schedule_section(v: &ScheduleView, t: &Theme) -> El {
    let days = {
        let options = v.days_options.clone();
        let what = "Allow notifications";
        select(
            "notif-days",
            &v.days_label,
            what,
            SELECT_W,
            true,
            t,
            move || {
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
            },
        )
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
                .child(time_select(
                    "notif-from",
                    &h.from,
                    &schedule_time_name(None, false),
                    t,
                    |sc, at| sc.end = at,
                ))
                .child(body_text("to", t))
                .child(time_select(
                    "notif-to",
                    &h.to,
                    &schedule_time_name(None, true),
                    t,
                    |sc, at| sc.start = at,
                )),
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
        let what = schedule_time_name(Some(day.name), false);
        select(&key, &day.from_label, &what, TIME_W, true, t, move || {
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
        r = r.child(body_text("to", t)).child(select(
            &key,
            &to.label,
            &schedule_time_name(Some(day.name), true),
            TIME_W,
            true,
            t,
            move || {
                time_items(&k, &options, move |sc, at| {
                    sc.week[i].start = at;
                })
            },
        ));
    }
    r
}

// Sounds.

/// The pane below the schedule: scrolling it into view shows the whole schedule above it
/// (`scroll_to` is the one shot of "Set a notification schedule").
fn sound_section(muted: bool, on_send: bool, scroll_to: bool, t: &Theme) -> El {
    let mut c = section("Sounds", t).key(SOUND_KEY);
    if scroll_to {
        c = c.on_layout_tx(|s: &mut State, _: [f32; 4], tx: &mut Tx| {
            if let Some(p) = &mut s.prefs
                && std::mem::take(&mut p.show_schedule)
            {
                tx.scroll_into_view(SOUND_KEY);
            }
        });
    }
    c.child(switch_row(
        "notif-mute-sounds",
        "Mute all sounds from Slack",
        muted,
        Some(move |s: &mut State| s.command(Command::SetMuteSounds(!muted))),
        None,
        t,
    ))
    .child(switch_row(
        "notif-send-sound",
        "Play a sound when you send a message",
        on_send,
        (!muted).then_some(move |s: &mut State| {
            s.change_settings(|s: &mut Settings| s.send_sound = !on_send)
        }),
        None,
        t,
    ))
}
