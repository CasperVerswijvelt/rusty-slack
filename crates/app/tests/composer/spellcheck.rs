//! Spell check in the message boxes. A stand-in checker marks every "zzz", so no dictionary of
//! the machine is involved. Headless, on demo data.

use crate::support;
use rune::runtime::paint::build::snapshot::types::PaintCommand;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::Settings;
use support::{demo_runtime, demo_runtime_keys, has_key, info, press, settle, type_text};

fn every_zzz(text: &str) -> Vec<(usize, usize)> {
    text.match_indices("zzz")
        .map(|(at, w)| (at, at + w.len()))
        .collect()
}

/// The red lines drawn under field `key`.
fn marks(rt: &mut Runtime<State>, key: &str) -> usize {
    let frame = rt.frame_snapshot(1.0 / 60.0);
    frame
        .snapshot
        .commands
        .iter()
        .filter(|c| {
            matches!(c, PaintCommand::Fill { role: "spelling", key: Some(k), .. } if k.as_ref() == key)
        })
        .count()
}

#[test]
fn composer_marks_words_but_not_code_or_addresses() {
    let _checker = rune::spell::with_test_misspelled(every_zzz);
    let mut rt = demo_runtime();
    type_text(&mut rt, "one zzz see https://a.example/zzz ");
    settle(&mut rt);
    assert_eq!(marks(&mut rt, "composer-input"), 1);
    // The whole text as code: nothing is checked.
    press(&mut rt, Key::Command('a'), Mods::CMD);
    rt.click("format-code");
    settle(&mut rt);
    assert_eq!(marks(&mut rt, "composer-input"), 0, "inline code");
    rt.click("format-code");
    rt.click("format-code-block");
    settle(&mut rt);
    assert_eq!(marks(&mut rt, "composer-input"), 0, "code block");
}

#[test]
fn right_click_on_a_marked_word_offers_the_dictionary() {
    let _checker = rune::spell::with_test_misspelled(every_zzz);
    let mut rt = demo_runtime();
    type_text(&mut rt, "zzz and more");
    press(&mut rt, Key::Command('a'), Mods::CMD);
    press(&mut rt, Key::Command('b'), Mods::CMD);
    press(&mut rt, Key::End, Mods::NONE);
    settle(&mut rt);
    let r = info(&rt, "composer-input").expect("the field").rect;
    let (x, y) = (r[0] + 6.0, r[1] + r[3] / 2.0);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    let menu = rt.popup_menu().expect("the field menu");
    assert!(menu.find("learn-spelling").is_some(), "{menu:?}");
}

#[test]
fn message_edit_marks_words() {
    let _checker = rune::spell::with_test_misspelled(every_zzz);
    let mut rt = demo_runtime();
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert!(
        rt.state.editing().is_some(),
        "Up edits the last own message"
    );
    type_text(&mut rt, " zzz now ");
    settle(&mut rt);
    assert_eq!(marks(&mut rt, "edit-input"), 1);
}

#[test]
fn switched_off_no_box_marks_words() {
    let _checker = rune::spell::with_test_misspelled(every_zzz);
    let mut rt = demo_runtime();
    type_text(&mut rt, "one zzz ");
    settle(&mut rt);
    assert_eq!(marks(&mut rt, "composer-input"), 1);
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    rt.click("prefs-nav-messages");
    settle(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-spell-check".to_string()));
    settle(&mut rt);
    rt.click("prefs-spell-check");
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(marks(&mut rt, "composer-input"), 0, "the composer");
    press(&mut rt, Key::Command('a'), Mods::CMD);
    press(&mut rt, Key::Backspace, Mods::NONE);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    type_text(&mut rt, " zzz ");
    settle(&mut rt);
    assert_eq!(marks(&mut rt, "edit-input"), 0, "the edit box");
}

#[test]
fn a_picked_language_is_saved_and_no_installed_list_hides_the_choice() {
    let (_tmp, dir) = support::scratch();
    let mut rt = demo_runtime_keys();
    rt.state.set_settings_dir(dir.clone());
    let open = |rt: &mut Runtime<State>| {
        press(rt, Key::Command(','), Mods::CMD);
        settle(rt);
        rt.click("prefs-nav-messages");
        settle(rt);
    };
    rt.state.set_spell_installed(Vec::new());
    open(&mut rt);
    assert!(has_key(&rt, "prefs-spell-check"));
    assert!(!has_key(&rt, "prefs-spell-auto"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);

    rt.state
        .set_spell_installed(vec!["en_US".into(), "nl_NL".into()]);
    open(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-spell-nl_NL".to_string()));
    settle(&mut rt);
    // While it is the state, "Automatic" has nothing to do.
    let auto = |rt: &Runtime<State>| support::info(rt, "prefs-spell-auto").expect("the box");
    assert!(auto(&rt).disabled);
    rt.click("prefs-spell-nl_NL");
    settle(&mut rt);
    assert_eq!(Settings::load(&dir).spell_languages, ["nl_NL"]);
    assert!(!auto(&rt).disabled);
    rt.update(|_, tx| tx.focus("prefs-spell-auto", true));
    settle(&mut rt);
    support::space(&mut rt);
    settle(&mut rt);
    assert!(Settings::load(&dir).spell_languages.is_empty());
    assert!(auto(&rt).disabled);
    assert_eq!(
        support::focused_key(&rt).as_deref(),
        Some("prefs-spell-en_US")
    );
}
