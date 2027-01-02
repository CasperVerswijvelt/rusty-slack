//! Preferences > Notifications, "On this computer": what notifies here, what it shows and how
//! it sounds. Saved on this computer and followed by every workspace.

use super::{
    notifications::{SELECT_W, body_text, note, section, select},
    rows::switch_row,
};
use crate::sound::SoundPlayer;
use crate::ui::{State, menu::Item, theme::*};
use rune::{El, Tx, col, el, row};
use slack_core::{NotifyKind, RemindTime, Sound};
use std::sync::Arc;

const LABEL_W: f32 = 180.0;
/// Wide enough for "Same as other messages".
const VIP_SELECT_W: f32 = 210.0;

const MENUS: [(NotifyKind, &str, &str); 3] = [
    (NotifyKind::Direct, "here-sound-direct", "Direct messages"),
    (
        NotifyKind::Mention,
        "here-sound-mention",
        "Mentions and keywords",
    ),
    (NotifyKind::Other, "here-sound-other", "Everything else"),
];

impl State {
    /// Where our own notification sounds go from now on.
    pub fn set_sound_player(&mut self, player: Arc<dyn SoundPlayer>) {
        self.sound_player = player;
    }

    /// A sound chosen from a menu: saved, and ours is heard once.
    fn pick_sound(&mut self, kind: NotifyKind, sound: Sound) {
        self.set_choices(|set| set.notifications.sounds.set(kind, sound));
        self.hear(sound);
    }

    /// The same for a VIP's messages; `None`: the same as other messages.
    fn pick_vip_sound(&mut self, sound: Option<Sound>) {
        self.set_choices(|set| set.notifications.sounds.vip = sound);
        if let Some(sound) = sound {
            self.hear(sound);
        }
    }

    fn hear(&self, sound: Sound) {
        if sound.is_own() {
            self.sound_player.play(sound);
        }
    }
}

pub(super) fn view(s: &State, t: &Theme) -> El {
    let slack = &s.view_state().notify_pane;
    let here = &s.settings.notifications;
    let (replies, text) = (here.thread_replies, here.show_text);
    let muted = slack.mute_sounds;
    let mut c = section("On this computer", t)
        .child(note("Saved on this computer, for every workspace.", t))
        .child(switch_row(
            "here-thread-replies",
            "Notify me about replies in threads I follow",
            replies,
            (!slack.threads_off).then_some(move |s: &mut State| {
                s.set_choices(|set| set.notifications.thread_replies = !replies)
            }),
            slack
                .threads_off
                .then_some("Turned off in your Slack preferences"),
            t,
        ))
        .child(switch_row(
            "here-show-text",
            "Show the message text in notifications",
            text,
            Some(move |s: &mut State| s.set_choices(|set| set.notifications.show_text = !text)),
            (!text).then_some("Only who wrote and where"),
            t,
        ));
    if let Some(label) = slack_core::flash_switch(cfg!(windows)) {
        let flash = here.flash_taskbar;
        c = c.child(switch_row(
            "here-flash-taskbar",
            label,
            flash,
            Some(move |s: &mut State| {
                s.set_choices(|set| set.notifications.flash_taskbar = !flash)
            }),
            None,
            t,
        ));
    }
    for (kind, key, label) in MENUS {
        c = c.child(menu_row(kind, key, label, here.sounds.of(kind), !muted, t));
    }
    c = c.child(vip_row(here.sounds.vip, !muted, t));
    let focused = here.focused_sound;
    c = c.child(switch_row(
        "here-focused-sound",
        "Play a sound for messages in the conversation you have open",
        focused,
        (!muted).then_some(move |s: &mut State| {
            s.set_choices(|set| set.notifications.focused_sound = !focused)
        }),
        Some("Only the sound, with no notification"),
        t,
    ));
    if muted {
        c = c.child(note("All sounds are muted", t).key("here-muted").px(8.0));
    }
    c.child(note(
        "Sounds other than the system default also play while your computer is on Do not disturb.",
        t,
    ))
    .child(remind_row(s, t))
}

/// The time "Tomorrow" and "Next week" of "Remind me" go by.
fn remind_row(s: &State, t: &Theme) -> El {
    const LABEL: &str = "Default reminder time";
    let (clock, current) = (s.settings.clock, s.settings.reminder_time);
    let items = move || {
        RemindTime::choices(clock, current)
            .into_iter()
            .map(|c| {
                let at = c.value;
                let key = format!("here-remind-{}", String::from(at).replace(':', "-"));
                Item::new(key, c.label)
                    .checked(c.checked)
                    .on(move |s: &mut State, _: &mut Tx| {
                        s.change_settings(|set| set.reminder_time = at)
                    })
            })
            .collect()
    };
    let label = current.label(clock);
    row()
        .w_full()
        .px(8.0)
        .gap(12.0)
        .flex_wrap()
        .center_y()
        .child(el().w(LABEL_W).child(body_text(LABEL, t)))
        .child(select(
            "here-remind",
            &label,
            LABEL,
            SELECT_W,
            true,
            t,
            items,
        ))
}

/// A menu row's key: `{key}-{sound}`.
fn sound_key(key: &str, sound: Sound) -> String {
    format!("{key}-{}", sound.label().to_lowercase().replace(' ', "-"))
}

/// The sound of a VIP's notifications: first the one their kind has anyway.
fn vip_row(current: Option<Sound>, enabled: bool, t: &Theme) -> El {
    const KEY: &str = "here-sound-vip";
    const SAME: &str = "Same as other messages";
    let items = move || {
        let choices = [None].into_iter().chain(Sound::ALL.map(Some));
        choices
            .map(|sound| {
                let name = sound.map_or_else(|| format!("{KEY}-same"), |v| sound_key(KEY, v));
                Item::new(name, sound.map_or(SAME, Sound::label))
                    .checked(sound == current)
                    .on(move |s: &mut State, _: &mut Tx| s.pick_vip_sound(sound))
            })
            .collect()
    };
    sound_row(
        KEY,
        "Notification sound (VIP messages only)",
        current.map_or(SAME, Sound::label),
        VIP_SELECT_W,
        enabled,
        t,
        items,
    )
}

/// The name of a kind of notification and the menu of its sound.
fn menu_row(
    kind: NotifyKind,
    key: &'static str,
    label: &str,
    current: Sound,
    enabled: bool,
    t: &Theme,
) -> El {
    let items = move || {
        Sound::ALL
            .iter()
            .map(|&sound| {
                Item::new(sound_key(key, sound), sound.label())
                    .checked(sound == current)
                    .on(move |s: &mut State, _: &mut Tx| s.pick_sound(kind, sound))
            })
            .collect()
    };
    sound_row(key, label, current.label(), SELECT_W, enabled, t, items)
}

/// A label and the menu of sounds beside it, showing `value`.
fn sound_row(
    key: &str,
    label: &str,
    value: &str,
    w: f32,
    enabled: bool,
    t: &Theme,
    items: impl Fn() -> Vec<Item> + 'static,
) -> El {
    row()
        .w_full()
        .px(8.0)
        .gap(12.0)
        .flex_wrap()
        .center_y()
        .child(col().w(LABEL_W).child(body_text(label, t).w_full().wrap()))
        .child(select(key, value, label, w, enabled, t, items))
}
