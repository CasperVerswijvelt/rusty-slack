//! Mentions and message links that open in the app. Headless, on demo data: the newest message of
//! #announcements is given the link under test.

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Span, TextStyle};
use std::sync::Arc;
use support::{count, demo_runtime_keys, has_key, press, settle, wait};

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
