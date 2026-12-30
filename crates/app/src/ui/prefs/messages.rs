//! Preferences > Messages: how messages are written.

use super::{
    Prefs, Section, emoji,
    notifications::{note, section},
    page,
    rows::{radio_group, radio_row, switch_row},
};
use crate::ui::{State, theme::*};
use rune::{El, Tx};
use slack_core::clip::ClipSpeed;
use slack_core::shortcuts::{self, Action, BoxAction, Platform};
use slack_core::{Command, EnterKey, HourClock, MessageLayout, NameForm, Settings, UpArrow};
use std::sync::LazyLock;

/// The newline choice, naming the send chord as this platform does.
static NEW_LINE_LABEL: LazyLock<String> = LazyLock::new(|| {
    let send = shortcuts::label(Platform::here(), Action::Box(BoxAction::Send));
    format!("Start a new line (use {send} to send)")
});

pub(super) const SECTION: Section = Section {
    label: "Messages",
    nav: "prefs-nav-messages",
    body: "prefs-messages",
    pane,
};

impl State {
    /// A pick of how labels are written: saved, and every workspace writes them again.
    fn set_display(&mut self, pick: impl FnOnce(&mut Settings)) {
        self.change_settings(pick);
        let display = self.settings.display();
        for w in &self.workspaces {
            w.core.send(Command::SetDisplay(display));
        }
    }
}

fn pane(s: &State, _: &Prefs, t: &Theme, _: bool) -> El {
    let name = |key, label, form: NameForm| {
        let pick = move |s: &mut State| s.set_display(|set| set.names = form);
        radio_row(key, label, s.settings.names == form, pick, t)
    };
    let on = s.settings.clock == HourClock::TwentyFour;
    let other = if on {
        HourClock::Twelve
    } else {
        HourClock::TwentyFour
    };
    let enter = |key, label, mode: EnterKey| {
        let pick = move |s: &mut State| s.change_settings(|set| set.enter = mode);
        radio_row(key, label, s.settings.enter == mode, pick, t)
    };
    let media = s.settings.show_media;
    let animations = s.animations_play.get();
    let layout = |key, label, picked: MessageLayout| {
        let pick = move |s: &mut State, tx: &mut Tx| s.set_layout(picked, tx);
        radio_row(key, label, s.settings.layout == picked, pick, t)
    };
    let messages = section("Messages", t).child(radio_group(
        "Messages",
        [
            layout("prefs-layout-clean", "Clean", MessageLayout::Clean),
            layout("prefs-layout-compact", "Compact", MessageLayout::Compact),
        ],
    ));
    let names = section("Names", t).child(radio_group(
        "Names",
        [
            name("prefs-names-full", "Full names", NameForm::Full),
            name("prefs-names-display", "Display names", NameForm::Display),
        ],
    ));
    let time = section("Time", t).child(switch_row(
        "prefs-clock",
        "Show times with a 24-hour clock",
        on,
        Some(move |s: &mut State| s.set_display(|set| set.clock = other)),
        None,
        t,
    ));
    let keys = section("When writing a message, press Enter to…", t).child(radio_group(
        "When writing a message, press Enter to",
        [
            enter("prefs-enter-send", "Send the message", EnterKey::Sends),
            enter(
                "prefs-enter-newline",
                NEW_LINE_LABEL.as_str(),
                EnterKey::NewLine,
            ),
        ],
    ));
    let up = |key, label, choice: UpArrow| {
        let pick = move |s: &mut State| s.change_settings(|set| set.up_arrow = choice);
        radio_row(key, label, s.settings.up_arrow == choice, pick, t)
    };
    let arrow = section("In an empty message box, press Up to…", t).child(radio_group(
        "In an empty message box, press Up to",
        [
            up("prefs-up-edit", "Edit your last message", UpArrow::EditLast),
            up(
                "prefs-up-list",
                "Move to the message list",
                UpArrow::MessageList,
            ),
        ],
    ));
    let emoticons = s.settings.emoticons;
    let typed = switch_row(
        "prefs-emoticons",
        "Convert typed emoticons to emoji",
        emoticons,
        Some(move |s: &mut State| s.change_settings(|set| set.emoticons = !emoticons)),
        None,
        t,
    );
    let spell = s.settings.spell_check;
    let spelling = switch_row(
        "prefs-spell-check",
        "Check spelling",
        spell,
        Some(move |s: &mut State| s.change_settings(|set| set.spell_check = !spell)),
        None,
        t,
    );
    let remind = s.settings.alt_reminder;
    let described = switch_row(
        "prefs-alt-reminder",
        "Remind me to describe pictures",
        remind,
        Some(move |s: &mut State| s.change_settings(|set| set.alt_reminder = !remind)),
        None,
        t,
    );
    let speed = |choice: ClipSpeed| {
        let (key, label) = match choice {
            ClipSpeed::Normal => ("prefs-clip-speed-1", "1x"),
            ClipSpeed::Faster => ("prefs-clip-speed-15", "1.5x"),
            ClipSpeed::Double => ("prefs-clip-speed-2", "2x"),
        };
        let pick = move |s: &mut State| s.set_clip_speed(choice);
        radio_row(key, label, s.settings.clip_speed == choice, pick, t)
    };
    let clips = section("Play audio clips at", t)
        .child(radio_group(
            "Play audio clips at",
            ClipSpeed::ALL.map(speed),
        ))
        .child(note("A clip whose speed you change keeps its own.", t));
    let (links, files) = (s.settings.link_previews, s.settings.file_previews);
    let pictures = section("Pictures and previews", t)
        .child(switch_row(
            "prefs-link-previews",
            "Show link previews",
            links,
            Some(move |s: &mut State, tx: &mut Tx| {
                s.change_row_heights(move |set| set.link_previews = !links, tx)
            }),
            None,
            t,
        ))
        .child(switch_row(
            "prefs-file-previews",
            "Show file and picture previews",
            files,
            Some(move |s: &mut State, tx: &mut Tx| {
                s.change_row_heights(move |set| set.file_previews = !files, tx)
            }),
            (!files).then_some("Files are plain cards. Pictures in app messages stay."),
            t,
        ))
        .child(switch_row(
            "prefs-show-media",
            "Show pictures unfolded",
            media,
            Some(move |s: &mut State, tx: &mut Tx| s.set_show_media(!media, tx)),
            None,
            t,
        ))
        .child(note(
            "Type /collapse or /expand to fold or show them in one conversation.",
            t,
        ))
        .child(switch_row(
            "prefs-animations",
            "Automatically play animations",
            animations,
            Some(move |s: &mut State| s.set_play_animations(!animations)),
            None,
            t,
        ));
    page(22.0)
        .child(messages)
        .child(names)
        .child(time)
        .children(emoji::sections(s, t))
        .child(keys)
        .child(arrow)
        .child(typed)
        .child(spelling)
        .child(described)
        .child(pictures)
        .child(clips)
}
