//! The send button's schedule menu and the custom date and time modal (slack-ui.md "Send-button
//! menu and custom schedule modal"), also behind Remind me's "Custom...". The rows, defaults,
//! parsing and limits are `slack_core::schedule`; this draws them and sends the command. The
//! modal shows at once and fades out over `Motion::SHORT`, like every modal.

use super::edit_flow::Return;
use super::{Pane, State, clickable::clickable, icons, menu, modal, pane_info, theme::*};
use rune::{
    El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, edit_access_opt, icon, row, spacer,
    text, text_input,
};
use rune_kit::Placement;
use slack_core::{
    Command, Doc, Purpose, ScheduledCommand, check_custom_now, custom_default_now,
    date_choices_now, date_field_label, quarter_hours, schedule_options_now,
};

const DATE_KEY: &str = "schedule-date";
const TIME_KEY: &str = "schedule-time";
const DATE_SELECT_KEY: &str = "schedule-date-select";

/// Pixels at 100% (slack-ui.md "Send-button menu and custom schedule modal").
const MENU_WIDTH: f32 = 260.0;
const MODAL_WIDTH: f32 = 520.0;
const FIELD_H: f32 = 44.0;
const FIELD_RADIUS: f32 = 8.0;
const FIELD_GAP: f32 = 12.0;
const TEXT_SIZE: f32 = 15.0;
const NOTE_SIZE: f32 = 13.0;
/// The quarter-hour menu scrolls inside this height.
const TIME_MENU_H: f32 = 264.0;

/// What the modal sets a time for.
enum Target {
    /// Schedule `doc` as a message of `channel` (a reply under `thread_ts`).
    Message {
        channel: String,
        thread_ts: Option<String>,
        doc: Doc,
    },
    /// Remind about message `ts` of `channel`.
    Remind { channel: String, ts: String },
    /// Move scheduled message `id` of `channel` to another time.
    Reschedule { channel: String, id: String },
    /// Pause notifications until the time (Pause notifications > Custom).
    Pause,
}

impl Target {
    fn purpose(&self) -> Purpose {
        match self {
            Target::Message { .. } | Target::Reschedule { .. } => Purpose::Schedule,
            Target::Remind { .. } | Target::Pause => Purpose::Remind,
        }
    }
}

/// The open modal.
pub(super) struct ScheduleModal {
    target: Target,
    date: TextEdit,
    /// "Other date...": the date field is the typed text input, not the select.
    typing: bool,
    time: (u32, u32),
    /// The field that had the focus: it gets it back on close.
    from: Return,
}

impl ScheduleModal {
    /// The unix time the fields say, or what to tell the person.
    fn check(&self, tz: chrono_tz::Tz) -> Result<i64, &'static str> {
        check_custom_now(&self.date.text, self.time, self.target.purpose(), tz)
    }
}

impl State {
    /// The send chevron: the menu of times over the composer of `pane`. Scheduling is text only
    /// (D22), so nothing opens without text or with files pending.
    pub(super) fn open_schedule_menu(&mut self, pane: Pane) {
        let Some(target) = self.schedule_target(pane) else {
            return;
        };
        let Target::Message {
            channel,
            thread_ts,
            doc,
        } = target
        else {
            return;
        };
        let send = |post_at: i64| {
            let c = Command::Scheduled(ScheduledCommand::ScheduleDoc {
                conversation: channel.clone(),
                thread: thread_ts.clone(),
                doc: doc.clone(),
                post_at,
            });
            move |s: &mut State, _: &mut Tx| s.command(c.clone())
        };
        let mut items = vec![menu::Item::header("Schedule message")];
        for (i, o) in schedule_options_now(self.tz, self.settings.clock)
            .into_iter()
            .enumerate()
        {
            items
                .push(menu::Item::new(format!("schedule-option-{i}"), o.label).on(send(o.post_at)));
        }
        items.push(menu::Item::separator());
        items.push(menu::Item::new("schedule-custom", "Custom time").on(
            move |s: &mut State, _: &mut Tx| {
                if let Some(t) = s.schedule_target(pane) {
                    s.open_schedule_modal(t);
                }
            },
        ));
        self.open_menu(
            menu::Menu::new(
                "schedule-menu",
                menu::Anchor::Element {
                    key: format!("{}composer-send-options", pane.prefix()),
                    placement: Placement::TopEnd,
                    gap: MENU_GAP,
                },
                items,
            )
            .width(MENU_WIDTH),
        );
    }

    /// Whether the channel composer has a message to schedule. The chevron itself stays off
    /// while scheduling is unavailable (#70).
    #[cfg(feature = "test-support")]
    pub fn channel_schedulable(&self) -> bool {
        self.schedule_target(Pane::Channel).is_some()
    }

    /// What the channel composer would schedule. For tests: scheduling is off (#70).
    #[cfg(feature = "test-support")]
    pub fn channel_schedule_doc(&self) -> Option<slack_core::Doc> {
        match self.schedule_target(Pane::Channel)? {
            Target::Message { doc, .. } => Some(doc),
            _ => None,
        }
    }

    /// The message the composer of `pane` would schedule: `None` without text.
    fn schedule_target(&self, pane: Pane) -> Option<Target> {
        let p = pane_info(&self.view, pane)?;
        let doc = super::richtext_edit::doc_from_edit(self.composers.get(&p.id)?);
        let doc = super::emoticons::sent(self.settings.emoticons, doc);
        let open = self.record_can_schedule(&p.id, !doc.is_empty());
        open.then(|| Target::Message {
            channel: p.channel.to_string(),
            thread_ts: p.thread_ts.map(str::to_string),
            doc,
        })
    }

    /// Remind me's "Custom...": the modal for message `ts` of `channel`.
    pub(super) fn open_remind_modal(&mut self, channel: String, ts: String, _tx: &mut Tx) {
        self.open_schedule_modal(Target::Remind { channel, ts });
    }

    /// The Scheduled view's Reschedule: the modal for message `id` of `channel`.
    pub(super) fn open_reschedule_modal(&mut self, channel: String, id: String, _tx: &mut Tx) {
        self.open_schedule_modal(Target::Reschedule { channel, id });
    }

    /// Pause notifications > Custom: the modal for the end of the pause.
    pub(super) fn open_pause_modal(&mut self) {
        self.open_schedule_modal(Target::Pause);
    }

    fn open_schedule_modal(&mut self, target: Target) {
        let Some(from) = self.begin_modal() else {
            return;
        };
        let (date, time) = custom_default_now(target.purpose(), self.tz);
        let mut date = TextEdit::new(date);
        date.set_caret(date.text.len());
        self.schedule_modal = Some(ScheduleModal {
            target,
            date,
            typing: false,
            time,
            from,
        });
    }

    /// The days menu under the date field: the next 14 days and "Other date...".
    fn open_date_menu(&mut self) {
        let Some(current) = self.schedule_modal.as_ref().map(|m| m.date.text.clone()) else {
            return;
        };
        let mut items: Vec<menu::Item> = date_choices_now(self.tz)
            .into_iter()
            .enumerate()
            .map(|(i, (text, label))| {
                menu::Item::new(format!("schedule-date-menu-{i}"), label)
                    .checked(text == current)
                    .on(move |s: &mut State, _: &mut Tx| {
                        if let Some(m) = &mut s.schedule_modal {
                            m.date = TextEdit::new(text.clone());
                        }
                    })
            })
            .collect();
        items.push(menu::Item::separator());
        items.push(menu::Item::new("schedule-date-other", "Other date...").on(
            |s: &mut State, tx: &mut Tx| {
                if let Some(m) = &mut s.schedule_modal {
                    m.typing = true;
                    m.date.set_caret(m.date.text.len());
                }
                tx.focus(DATE_KEY, true);
            },
        ));
        self.open_menu(
            menu::Menu::new(
                "schedule-date-menu",
                menu::Anchor::Element {
                    key: DATE_SELECT_KEY.into(),
                    placement: Placement::BottomStart,
                    gap: 4.0,
                },
                items,
            )
            .width(field_widths().0),
        );
    }

    /// Closes the modal; the focus goes back to the composer it came from.
    fn close_schedule_modal(&mut self) {
        self.menu = None;
        if let Some(m) = self.schedule_modal.take() {
            self.restore_focus(m.from);
        }
    }

    /// Enter or the primary button: sends the command when the fields are valid.
    fn save_schedule(&mut self) {
        let Some((post_at, target)) = self
            .schedule_modal
            .as_ref()
            .and_then(|m| Some((m.check(self.tz).ok()?, &m.target)))
        else {
            return;
        };
        let cmd = match target {
            Target::Message {
                channel,
                thread_ts,
                doc,
            } => Command::Scheduled(ScheduledCommand::ScheduleDoc {
                conversation: channel.clone(),
                thread: thread_ts.clone(),
                doc: doc.clone(),
                post_at,
            }),
            Target::Remind { channel, ts } => Command::SetDue {
                channel: channel.clone(),
                ts: ts.clone(),
                due: Some(post_at),
            },
            Target::Pause => Command::Snooze {
                pause: slack_core::PauseFor::At(post_at),
            },
            Target::Reschedule { channel, id } => {
                Command::Scheduled(ScheduledCommand::Reschedule {
                    channel: channel.clone(),
                    id: id.clone(),
                    post_at,
                })
            }
        };
        self.command(cmd);
        self.close_schedule_modal();
    }

    /// The quarter-hour menu under the time field.
    fn open_time_menu(&mut self) {
        let Some(current) = self.schedule_modal.as_ref().map(|m| m.time) else {
            return;
        };
        let items = quarter_hours(self.settings.clock)
            .into_iter()
            .enumerate()
            .map(|(i, (hour, minute, label))| {
                menu::Item::new(format!("schedule-time-menu-{i}"), label)
                    .checked((hour, minute) == current)
                    .on(move |s: &mut State, _: &mut Tx| {
                        if let Some(m) = &mut s.schedule_modal {
                            m.time = (hour, minute);
                        }
                    })
            })
            .collect();
        let width = self.schedule_time_width();
        self.open_menu(
            menu::Menu::new(
                "schedule-time-menu",
                menu::Anchor::Element {
                    key: TIME_KEY.into(),
                    placement: Placement::BottomStart,
                    gap: 4.0,
                },
                items,
            )
            .width(width)
            .max_height(TIME_MENU_H),
        );
    }

    fn schedule_time_width(&self) -> f32 {
        field_widths().1
    }
}

/// The date and time fields' widths: 60% and 40% of the row less the gap.
fn field_widths() -> (f32, f32) {
    let free = MODAL_WIDTH - 2.0 * MODAL_PAD_X - FIELD_GAP;
    (free * 0.6, free * 0.4)
}

/// The modal and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let m = s.schedule_modal.as_ref()?;
    let (title, primary) = match m.target {
        Target::Remind { .. } => ("Remind me", "Save"),
        Target::Reschedule { .. } => ("Reschedule message", "Reschedule"),
        Target::Message { .. } => ("Schedule message", "Schedule Message"),
        Target::Pause => ("Pause notifications", "Pause"),
    };
    let close = clickable(
        row()
            .key("schedule-close")
            .role("button")
            .label("Close")
            .help("Close")
            .size(THREAD_CLOSE_BUTTON, THREAD_CLOSE_BUTTON)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(icon(&icons::CLOSE, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(|s: &mut State| s.close_schedule_modal()),
    )
    // The date field keeps the focus a modal gives its first control.
    .focusable(false);
    let title_col = col()
        .grow(1.0)
        .gap(2.0)
        .child(
            text(title)
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(
            text(format!("Time zone: {}", s.tz.name()))
                .key("schedule-zone")
                .font(TextStyle::new(NOTE_SIZE, 400.0))
                .color(t.content_pry_70),
        );
    let heading = row().w_full().items_start().child(title_col).child(close);
    let (date_w, time_w) = field_widths();
    let date = text_input(&m.date, TextStyle::new(TEXT_SIZE, 400.0))
        .key(DATE_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Date", t.text_tertiary)
        .no_focus_ring()
        .label("Date")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.schedule_modal.as_mut().map(|m| &mut m.date)
        }))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Escape && ev.mods == Mods::NONE {
                s.close_schedule_modal();
                return true;
            }
            false
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.save_schedule());
    let date_field = if m.typing {
        row()
            .w(date_w)
            .h(FIELD_H)
            .px(12.0)
            .radius(FIELD_RADIUS)
            .border(z(0.8), t.composer_border)
            .center_y()
            .focus_within_ring(z(0.8), 0.0, t.accent_blue)
            .child(date)
    } else {
        let label = date_field_label(&m.date.text, s.tz).unwrap_or_else(|| m.date.text.clone());
        select_field(
            DATE_SELECT_KEY,
            "Date",
            label,
            date_w,
            t,
            |s: &mut State| s.open_date_menu(),
        )
    };
    let time_label = quarter_hours(s.settings.clock)
        .into_iter()
        .find(|(h, mi, _)| (*h, *mi) == m.time)
        .map(|(_, _, l)| l)
        .unwrap_or_default();
    let time_field = select_field(TIME_KEY, "Time", time_label, time_w, t, |s: &mut State| {
        s.open_time_menu()
    });
    let mut body = col().w_full().gap(8.0).child(
        row()
            .w_full()
            .gap(FIELD_GAP)
            .child(date_field)
            .child(time_field),
    );
    let checked = m.check(s.tz);
    if let Err(reason) = checked {
        body = body.child(
            text(reason)
                .key("schedule-error")
                .role("alert")
                .font(TextStyle::new(NOTE_SIZE, 400.0))
                .color(t.danger),
        );
    }
    let save = checked
        .is_ok()
        .then_some(|s: &mut State, _: &mut Tx| s.save_schedule());
    let footer = row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .child(spacer())
        .child(modal::button(
            "schedule-cancel",
            "Cancel",
            modal::Kind::Outline,
            modal::MEDIUM,
            t,
            |s: &mut State, _: &mut Tx| s.close_schedule_modal(),
        ))
        .child(modal::button_opt(
            "schedule-save",
            primary,
            modal::Kind::Primary,
            modal::MEDIUM,
            t,
            save,
        ));
    Some(modal::scrim(
        modal::Frame {
            key: "schedule-modal".into(),
            scrim_key: "schedule-scrim".into(),
            role: "dialog",
            label: title.into(),
            w: MODAL_WIDTH,
            gap: z(16.0),
            shadow: true,
        },
        t,
        [heading, body, footer],
        |s| s.close_schedule_modal(),
    ))
}

/// A select-style field: the value and a chevron, opening a menu on a click.
fn select_field(
    key: &'static str,
    label: &'static str,
    value: String,
    w: f32,
    t: &Theme,
    open: fn(&mut State),
) -> El {
    clickable(
        row()
            .key(key)
            .role("button")
            .has_popup(rune::HasPopup::Menu)
            .label(label)
            .w(w)
            .h(FIELD_H)
            .px(12.0)
            .radius(FIELD_RADIUS)
            .border(z(0.8), t.composer_border)
            .center_y()
            .child(
                text(value)
                    .font(TextStyle::new(TEXT_SIZE, 400.0))
                    .color(t.text_strong),
            )
            .child(spacer())
            .child(icon(&icons::CHEVRON_DOWN, z(12.0)).color(t.text_tertiary)),
        t.hover_pane,
        Some(open),
    )
}
