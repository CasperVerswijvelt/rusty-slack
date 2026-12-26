//! Mentions and message links that open in the app. Headless, on demo data: the newest message of
//! #announcements is given the link under test.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{
    AttachmentKind, AttachmentRow, BlockRow, Command, FieldRow, IconLabel, Span, TextStyle,
};
use std::sync::Arc;
use support::{count, demo_runtime_keys, has_key, info, pointer_away, press, settle, wait};

const ANNOUNCEMENTS: &str = "CDEMOANN";
const ENGINEERING: &str = "CDEMOENG";
const BARBARA: &str = "UDEMO6";

fn open_announcements() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click(ANNOUNCEMENTS);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(ANNOUNCEMENTS)
    });
    settle(&mut rt);
    rt
}

/// Makes `spans` the text of the newest message.
fn put(rt: &mut Runtime<State>, spans: Vec<Span>) {
    rt.state.edit_view(|v| {
        let m = v.messages.last_mut().expect("a message");
        Arc::make_mut(m).spans = spans;
    });
    rt.invalidate();
    settle(rt);
}

fn mentions() -> Vec<Span> {
    vec![
        Span::UserMention {
            id: BARBARA.into(),
            name: "Barbara".into(),
            is_self: false,
            style: TextStyle::default(),
        },
        Span::Text {
            text: " in ".into(),
            style: TextStyle::default(),
        },
        Span::ChannelMention {
            id: ENGINEERING.into(),
            name: "engineering".into(),
            style: TextStyle::default(),
        },
    ]
}

#[test]
fn a_mention_opens_the_profile_and_a_channel_mention_the_channel() {
    let mut rt = open_announcements();
    put(&mut rt, mentions());
    rt.click(&slack_core::user_link(BARBARA));
    assert_eq!(
        count(
            &rt,
            |c| matches!(c, Command::OpenProfile { user_id } if user_id == BARBARA)
        ),
        1
    );
    wait(&mut rt, "the profile", |s| s.view_state().profile.is_some());
    settle(&mut rt);
    assert!(has_key(&rt, "profile-popover"));

    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "the profile to close", |s| {
        s.view_state().profile.is_none()
    });
    settle(&mut rt);
    // The core's publishes replaced the edited view.
    put(&mut rt, mentions());
    rt.click(&slack_core::channel_link(ENGINEERING));
    wait(&mut rt, "#engineering", |s| {
        s.view_state().selected.as_deref() == Some(ENGINEERING)
    });
}

#[test]
fn a_message_link_to_another_channel_lands_on_the_message() {
    let mut rt = open_announcements();
    // A message of #engineering to aim at, by the link "Copy link" would give.
    rt.click(ENGINEERING);
    wait(&mut rt, "#engineering", |s| {
        s.view_state().selected.as_deref() == Some(ENGINEERING)
            && !s.view_state().messages.is_empty()
    });
    settle(&mut rt);
    let v = rt.state.view_state();
    let ts = v.messages[0].ts.clone();
    let url = slack_core::permalink(&v.workspace_url, ENGINEERING, &ts, None);
    rt.click(ANNOUNCEMENTS);
    wait(&mut rt, "#announcements", |s| {
        s.view_state().selected.as_deref() == Some(ANNOUNCEMENTS)
    });
    settle(&mut rt);
    put(
        &mut rt,
        vec![Span::Link {
            url: url.clone(),
            text: "that message".into(),
            style: TextStyle::default(),
        }],
    );
    rt.click(&url);
    // The jump first publishes the highlight with no rows: the history around the message
    // comes after.
    wait(&mut rt, "the message", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(ENGINEERING)
            && v.highlight.as_ref().is_some_and(|h| h.1 == ts)
            && v.messages.iter().any(|m| m.ts == ts)
    });
    settle(&mut rt);
    assert!(has_key(&rt, &ts));
}

#[test]
fn a_link_of_another_workspace_switches_to_it() {
    let mut rt = open_announcements();
    rt.state.add_second_demo();
    rt.invalidate();
    wait(&mut rt, "the second workspace", |s| {
        s.view_in("TDEMO2").is_some_and(|v| v.selected.is_some())
    });
    let there = rt.state.view_in("TDEMO2").unwrap();
    let channel = there.selected.clone().unwrap();
    let url = format!("https://{}/archives/{channel}", there.workspace_url);
    put(
        &mut rt,
        vec![Span::Link {
            url: url.clone(),
            text: "over there".into(),
            style: TextStyle::default(),
        }],
    );
    rt.click(&url);
    wait(&mut rt, "the other workspace", |s| {
        s.view_state().team_id == "TDEMO2" && s.view_state().selected.as_deref() == Some(&channel)
    });
}

fn right_click(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

#[test]
fn right_click_opens_the_message_menu_and_a_link_keeps_its_own() {
    let mut rt = open_announcements();
    let url = "https://example.com/".to_string();
    put(
        &mut rt,
        vec![
            Span::Text {
                text: "Selectable words, then ".into(),
                style: TextStyle::default(),
            },
            Span::Link {
                url: url.clone(),
                text: "a site".into(),
                style: TextStyle::default(),
            },
        ],
    );
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    // Twice on the first word selects it.
    let row = info(&rt, &ts).expect("the row").rect;
    let text = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some("Selectable words, then a site") && !e.exiting)
        .expect("the text")
        .rect;
    let word = (text[0] + 20.0, text[1] + text[3] / 2.0);
    for _ in 0..2 {
        rt.pointer_down(word.0, word.1);
        rt.pointer_up(word.0, word.1);
    }
    settle(&mut rt);
    let selected = rt.selected_text();
    assert!(selected.is_some(), "a word is selected");

    // Beside the text, on the row.
    right_click(&mut rt, (row[0] + row[2] / 2.0, word.1));
    assert!(has_key(&rt, "message-menu"));
    assert!(has_key(&rt, "menu-copy-link"));
    assert_eq!(rt.selected_text(), selected);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);

    let at = rt.find(&url).expect("the link");
    right_click(&mut rt, at);
    assert!(has_key(&rt, "menu-link-copy"));
    assert!(!has_key(&rt, "menu-copy-link"));
}

fn plain(text: &str) -> Span {
    Span::Text {
        text: text.into(),
        style: TextStyle::default(),
    }
}

fn site(url: &str, text: &str) -> Span {
    Span::Link {
        url: url.into(),
        text: text.into(),
        style: TextStyle::default(),
    }
}

/// An attachment with a titled link, a text with a link and a field with a link.
fn card() -> AttachmentRow {
    AttachmentRow {
        id: 1,
        kind: AttachmentKind::Bot,
        bar_color: None,
        pretext: vec![],
        service: None,
        author: None,
        title: Some(("A title".into(), Some("https://example.com/title".into()))),
        text: vec![site("https://example.com/text", "in the text")],
        text_long: false,
        fields: vec![FieldRow {
            title: "Field".into(),
            spans: vec![site("https://example.com/field", "in a field")],
            short: false,
        }],
        image: None,
        thumb: None,
        footer: None,
        footer_icon: None,
        time_label: None,
        can_hide: false,
        forward: None,
        blocks: vec![],
        picture: None,
    }
}

/// The text element that reads `words`.
fn text_rect(rt: &Runtime<State>, words: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(words) && !e.exiting)
        .unwrap_or_else(|| panic!("no text {words:?}"))
        .rect
}

/// A point on the first word of the text that reads `words`.
fn first_word(rt: &Runtime<State>, words: &str) -> (f32, f32) {
    let r = text_rect(rt, words);
    (r[0] + 8.0, r[1] + r[3] / 2.0)
}

fn double_click(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    settle(rt);
}

fn close_menu(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

#[test]
fn a_web_link_under_a_message_has_the_link_menu() {
    let mut rt = open_announcements();
    rt.state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().expect("a message"));
        m.attachments = vec![card()];
        m.blocks = vec![BlockRow::Section {
            spans: vec![site("https://example.com/block", "in a block")],
            fields: vec![],
            image: None,
            accessory: None,
        }];
    });
    rt.invalidate();
    settle(&mut rt);
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    for name in ["block", "title", "text", "field"] {
        let url = format!("https://example.com/{name}");
        let at = match name {
            "title" => rt.find(&format!("title-{ts}-1")),
            _ => rt.find(&url),
        };
        right_click(&mut rt, at.unwrap_or_else(|| panic!("no {name} link")));
        assert!(!has_key(&rt, "menu-copy-link"), "{name}");
        rt.click("menu-link-copy");
        assert_eq!(rt.take_copy_request().as_deref(), Some(url.as_str()));
        settle(&mut rt);
    }
}

#[test]
fn copy_comes_first_while_text_of_the_message_is_selected() {
    let mut rt = open_announcements();
    let url = "https://example.com/";
    put(
        &mut rt,
        vec![plain("Selectable words, then "), site(url, "a site")],
    );
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    let words = "Selectable words, then a site";
    let at = first_word(&rt, words);
    let row = info(&rt, &ts).expect("the row").rect;
    let beside = (row[0] + row[2] / 2.0, at.1);

    // Nothing selected: no Copy.
    right_click(&mut rt, beside);
    assert!(has_key(&rt, "message-menu"));
    assert!(!has_key(&rt, "menu-copy"));
    close_menu(&mut rt);

    for (click, menu, next) in [
        (beside, "message-menu", "menu-remind"),
        (at, "message-menu", "menu-remind"),
        (
            rt.find(url).expect("the link"),
            "link-menu",
            "menu-link-open",
        ),
    ] {
        double_click(&mut rt, at);
        // Windows' double-click takes the space after the word along.
        let selected = rt.selected_text().expect("a selection");
        assert_eq!(selected.trim_end(), "Selectable");
        right_click(&mut rt, click);
        assert!(has_key(&rt, menu));
        let y = |k: &str| info(&rt, k).unwrap_or_else(|| panic!("no {k}")).rect[1];
        assert!(y("menu-copy") < y(next));
        rt.click("menu-copy");
        assert_eq!(rt.take_copy_request().as_deref(), Some(selected.as_str()));
        settle(&mut rt);
    }
}

/// macOS picks the word under the pointer; elsewhere a right-click selects nothing, and Copy
/// keeps to what was selected in the message.
#[test]
fn a_right_click_outside_the_selection_selects_the_word_there_on_macos_only() {
    let default = open_announcements().state.right_click_picks_word;
    assert_eq!(default, cfg!(target_os = "macos"));
    for picks in [true, false] {
        let mut rt = open_announcements();
        put(&mut rt, vec![plain("Selectable words to pick from")]);
        let words = "Selectable words to pick from";
        let at = first_word(&rt, words);
        double_click(&mut rt, at);
        let r = text_rect(&rt, words);
        // On the last word.
        let end = r[0]
            + rt.elements()
                .into_iter()
                .find_map(|e| {
                    (e.text.as_deref() == Some(words)).then(|| e.text_size.expect("a size")[0])
                })
                .unwrap()
            - 8.0;
        rt.state.right_click_picks_word = picks;
        let selected = rt.selected_text().expect("a selection");
        right_click(&mut rt, (end, at.1));
        let expected = if picks { "from" } else { &selected };
        assert_eq!(rt.selected_text().as_deref(), Some(expected), "{picks}");
        rt.click("menu-copy");
        assert_eq!(rt.take_copy_request().as_deref(), Some(expected), "{picks}");
    }
}

/// With nothing selected, the menu off macOS offers no Copy.
#[test]
fn a_right_click_on_a_word_selects_nothing_off_macos() {
    let mut rt = open_announcements();
    put(&mut rt, vec![plain("Selectable words")]);
    rt.state.right_click_picks_word = false;
    let at = first_word(&rt, "Selectable words");
    right_click(&mut rt, at);
    assert!(has_key(&rt, "message-menu"));
    assert!(!has_key(&rt, "menu-copy"));
    assert_eq!(rt.selected_text(), None);
}

#[test]
fn a_selection_in_another_message_is_not_offered() {
    let mut rt = open_announcements();
    put(&mut rt, vec![plain("Selectable words")]);
    let at = first_word(&rt, "Selectable words");
    double_click(&mut rt, at);
    let messages = rt.state.view_state().messages.clone();
    let other = messages[messages.len() - 2].ts.clone();
    let row = info(&rt, &other).expect("the row above").rect;
    right_click(&mut rt, (row[0] + row[2] - 40.0, row[1] + row[3] / 2.0));
    assert!(has_key(&rt, "message-menu"));
    assert!(!has_key(&rt, "menu-copy"));
}

/// The painted pixels under `key`.
fn painted(rt: &mut Runtime<State>, key: &str) -> Vec<u8> {
    pointer_away(rt);
    settle(rt);
    let shot = rt.capture_subtree_pixels(key).expect("pixels");
    shot.to_rgba().expect("rgba").2
}

#[test]
fn underline_links_reaches_message_and_attachment_links() {
    let mut rt = open_announcements();
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    let dress = |rt: &mut Runtime<State>| {
        rt.state.edit_view(|v| {
            let m = Arc::make_mut(v.messages.last_mut().expect("a message"));
            m.spans = vec![site("https://example.com/", "a site")];
            let mut card = card();
            card.author = Some(IconLabel {
                icon: None,
                name: "An author".into(),
                link: Some("https://example.com/author".into()),
            });
            m.attachments = vec![card];
        });
        rt.invalidate();
        settle(rt);
    };
    dress(&mut rt);
    let title = format!("title-{ts}-1");
    let author = format!("author-{ts}-1-link");
    let words = |rt: &mut Runtime<State>| {
        let r = text_rect(rt, "a site");
        let row = info(rt, &ts).expect("the row").rect;
        let shot = painted(rt, &ts);
        // The message's own line: the rows of pixels its text covers.
        let line = shot.len() / row[3].round() as usize;
        let top = (r[1] - row[1]).round() as usize;
        shot[top * line..(top + r[3].round() as usize) * line].to_vec()
    };
    let before = (
        words(&mut rt),
        painted(&mut rt, &title),
        painted(&mut rt, &author),
    );
    press(&mut rt, Key::Command(','), Mods::CMD);
    rt.click("prefs-nav-accessibility");
    settle(&mut rt);
    rt.click("prefs-underline-links");
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    dress(&mut rt);
    assert_ne!(words(&mut rt), before.0, "the link in the message");
    assert_ne!(painted(&mut rt, &title), before.1, "the attachment title");
    assert_ne!(painted(&mut rt, &author), before.2, "the attachment author");
}

#[test]
fn links_are_underlined_when_the_system_asks_to_tell_without_colour() {
    let mut rt = open_announcements();
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    rt.state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().expect("a message"));
        m.spans = vec![site("https://example.com/", "a site")];
    });
    rt.invalidate();
    settle(&mut rt);
    let before = painted(&mut rt, &ts);
    rt.set_differentiate_without_color(true);
    settle(&mut rt);
    assert_ne!(painted(&mut rt, &ts), before);
    rt.set_differentiate_without_color(false);
    settle(&mut rt);
    assert_eq!(painted(&mut rt, &ts), before);
}
