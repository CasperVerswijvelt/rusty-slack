//! Mentions and message links that open in the app. Headless, on demo data: the newest message of
//! #announcements is given the link under test.

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Span, TextStyle};
use std::sync::Arc;
use support::{count, demo_runtime_keys, has_key, info, press, settle, wait};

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
    wait(&mut rt, "the message", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(ENGINEERING)
            && v.highlight.as_ref().is_some_and(|h| h.1 == ts)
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
