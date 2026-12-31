//! Preferences > Messages: how messages are written.

use super::{
    FONT, Prefs, Section, advanced, emoji,
    notifications::{note, section},
    page,
    rows::{check_row, radio_group, radio_row, switch_row},
};
use crate::ui::{State, attachments::words, clickable::clickable, theme::*};
use rune::{Color, El, TextStyle, Tx, row};
use slack_core::clip::ClipSpeed;
use slack_core::{
    Command, HourClock, MessageLayout, NameForm, Settings, UpArrow, spell_applied, spell_automatic,
    spell_toggled,
};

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
    let typing = s.settings.show_typing;
    let who = switch_row(
        "prefs-show-typing",
        "Display information about who is currently typing a message",
        typing,
        Some(move |s: &mut State| s.set_choices(|set| set.show_typing = !typing)),
        None,
        t,
    );
    let swatches = s.settings.color_swatches;
    let colors = switch_row(
        "prefs-color-swatches",
        "Display color swatches next to hexadecimal values",
        swatches,
        Some(move |s: &mut State, tx: &mut Tx| {
            s.change_row_heights(move |set| set.color_swatches = !swatches, tx)
        }),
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
        .child(enter_link(s, t))
        .child(arrow)
        .child(typed)
        .child(who)
        .child(colors)
        .child(spelling)
        .children(spell_languages(s, t))
        .child(described)
        .child(pictures)
        .child(clips)
}

/// Automatic or a pick of the installed dictionaries, where the system lists any.
fn spell_languages(s: &State, t: &Theme) -> Option<El> {
    let installed = s.spell_installed.as_deref().filter(|l| !l.is_empty())?;
    let applied = spell_applied(&s.settings.spell_languages, installed);
    let on = s.settings.spell_check;
    let automatic = check_row(
        "prefs-spell-auto",
        "Automatic",
        applied.is_empty(),
        // Disabled while it is the state: there is nothing to untick it for.
        (on && !applied.is_empty()).then_some(|s: &mut State, tx: &mut Tx| {
            let installed = s.spell_installed.as_deref().unwrap_or_default();
            // By its own press it is disabled now: the keyboard goes on to the languages.
            if tx.focus_visible()
                && let Some(first) = installed.first()
            {
                tx.focus(format!("prefs-spell-{first}"), true);
            }
            let next = spell_automatic(&s.settings.spell_languages, installed);
            s.set_spell_languages(next);
        }),
        t,
    );
    let rows = installed.iter().map(|tag| {
        let picked = tag.clone();
        check_row(
            &format!("prefs-spell-{tag}"),
            &rune::spell::language_name(tag),
            applied.contains(tag),
            on.then_some(move |s: &mut State| {
                let next = spell_toggled(&s.settings.spell_languages, &picked);
                s.set_spell_languages(next);
            }),
            t,
        )
    });
    let title = "Spell check languages";
    Some(
        section(title, t)
            .role("group")
            .label(title)
            .child(automatic)
            .children(rows),
    )
}

/// Where the Enter choice was: a link to the section that has it now.
fn enter_link(s: &State, t: &Theme) -> El {
    let label = "The Enter key setting is in Advanced";
    let words = words(label, s.underline_links.get().then_some(t.link))
        .font(TextStyle::new(FONT, 400.0))
        .color(t.link)
        .wrap()
        .min_w(0.0);
    let link = clickable(
        row()
            .key("prefs-advanced-link")
            .role("link")
            .label(label)
            .max_w_full()
            .min_h(24.0)
            .px(8.0)
            .radius(6.0)
            .center_y()
            .child(words),
        Color::TRANSPARENT,
        Some(|s: &mut State, tx: &mut Tx| {
            s.show_prefs_section(advanced::SECTION);
            tx.focus(advanced::SECTION.nav, true);
            tx.scroll_into_view(advanced::SECTION.nav);
        }),
    );
    row().w_full().child(link)
}
