//! Scenes of the Messages and Sidebar settings and of what they change.

use super::*;

/// Preferences on the section whose nav row is `nav`.
fn prefs_at(rt: &mut Runtime<State>, nav: &'static str) {
    cmd(rt, ',');
    rt.click(nav);
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

pub fn close(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::NONE,
    });
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

pub fn prefs_messages(rt: &mut Runtime<State>) {
    prefs_at(rt, "prefs-nav-messages");
}

/// The Messages section in the smallest window.
pub fn prefs_messages_small(rt: &mut Runtime<State>) {
    rt.set_viewport(slack_core::MIN_WINDOW, 1.0);
    rt.frame(1.0 / 60.0);
    prefs_messages(rt);
}

/// A long list of installed dictionaries in the smallest window.
pub fn prefs_spelling_small(rt: &mut Runtime<State>) {
    let tags = [
        "cs_CZ", "da_DK", "de_AT", "de_CH", "de_DE", "en_AU", "en_CA", "en_GB", "en_US", "es_ES",
        "es_MX", "fr_CA", "fr_FR", "it_IT", "nl_BE", "nl_NL", "pl_PL", "pt_BR", "pt_PT", "sv_SE",
    ];
    rt.state
        .set_spell_installed(tags.map(str::to_string).to_vec());
    prefs_messages_small(rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-spell-auto".to_string()));
    rt.frame(1.0 / 60.0);
}

pub fn prefs_mark_read(rt: &mut Runtime<State>) {
    prefs_at(rt, "prefs-nav-mark-read");
}

/// The Mark as read section in the smallest window.
pub fn prefs_mark_read_small(rt: &mut Runtime<State>) {
    rt.set_viewport(slack_core::MIN_WINDOW, 1.0);
    rt.frame(1.0 / 60.0);
    prefs_mark_read(rt);
}

/// Shift+Esc with the confirm switched on.
pub fn mark_all_confirm(rt: &mut Runtime<State>) {
    prefs_mark_read(rt);
    rt.click("prefs-confirm-mark-all");
    close(rt);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::SHIFT,
    });
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

/// A quit held by a draft the disk refused.
pub fn quit_unsaved(rt: &mut Runtime<State>) {
    // A slow runner answers in time.
    rt.state.set_quit_wait(std::time::Duration::from_secs(60));
    rt.state.refuse_writes(true);
    rt.key(KeyEvent {
        key: Key::Text("See you at ten".into()),
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        ui::on_quit_request(s, rune::QuitReason::User, tx);
    });
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

pub fn prefs_sidebar(rt: &mut Runtime<State>) {
    prefs_at(rt, "prefs-nav-sidebar");
}

/// The window with the rail's captions switched off.
pub fn rail_icons(rt: &mut Runtime<State>) {
    prefs_at(rt, "prefs-nav-navigation");
    rt.click("prefs-rail-icons");
    rt.state
        .edit_view(|v| (v.activity_unread, v.later_due) = (2, 1));
    close(rt);
}

/// A conversation on a 12-hour clock with full names.
pub fn twelve_hour_full_names(rt: &mut Runtime<State>) {
    prefs_messages(rt);
    rt.click("prefs-names-full");
    rt.click("prefs-clock");
    close(rt);
    open_channel(rt, "CDEMOENG");
    let twelve = |s: &State| {
        s.view_state()
            .messages
            .iter()
            .any(|m| m.time_label.ends_with('M'))
    };
    wait(rt, "the new labels", twelve);
}

/// Pictures folded by the setting.
pub fn pictures_folded(rt: &mut Runtime<State>) {
    prefs_messages(rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-show-media"));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt.click("prefs-show-media");
    close(rt);
    design_images(rt);
}

/// File previews off: every file a plain card.
pub fn files_as_cards(rt: &mut Runtime<State>) {
    prefs_messages(rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-file-previews"));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt.click("prefs-file-previews");
    close(rt);
    design_images(rt);
}

/// The list of shortcuts over the conversation.
pub fn shortcut_list(rt: &mut Runtime<State>) {
    cmd(rt, '/');
}
