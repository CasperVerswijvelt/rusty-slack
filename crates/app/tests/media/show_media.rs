//! Preferences > Messages > "Show pictures and previews". Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{FoldAll, Settings};
use std::sync::Arc;
use support::{demo_runtime_keys, info, launch, press, settle, type_text, wait, wait_state};

const LINKS: &str = "CDEMOLNK";

fn open(rt: &mut Runtime<State>, channel: &str) {
    rt.click(channel);
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(channel)
    });
    settle(rt);
}

/// Flips the switch and closes Preferences again.
fn flip(rt: &mut Runtime<State>) {
    press(rt, Key::Command(','), Mods::CMD);
    settle(rt);
    rt.click("prefs-nav-messages");
    settle(rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-show-media"));
    settle(rt);
    rt.click("prefs-show-media");
    settle(rt);
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

/// The keys of the last message's GIF: its image and its caret.
fn gif(rt: &Runtime<State>) -> (String, String) {
    let ts = &rt.state.view_state().messages.last().unwrap().ts;
    (format!("preview-pic-{ts}-a1"), format!("fold-pic-{ts}-a1"))
}

#[test]
fn off_starts_pictures_folded_and_a_caret_or_expand_opens_them() {
    let dir = std::env::temp_dir().join(format!("rs-show-media-{}", std::process::id()));
    let mut rt = demo_runtime_keys();
    rt.state.set_settings_dir(dir.clone());
    open(&mut rt, LINKS);
    let (image, caret) = gif(&rt);
    let shown = |rt: &Runtime<State>| info(rt, &image).is_some();
    assert!(shown(&rt));

    flip(&mut rt);
    assert!(!shown(&rt), "applied to what is open");
    assert!(!Settings::load(&dir).show_media, "saved");

    open(&mut rt, "CDEMOGEN");
    open(&mut rt, LINKS);
    assert!(!shown(&rt), "opened again");
    rt.click(&caret);
    settle(&mut rt);
    assert!(shown(&rt), "one opens");
    flip(&mut rt);
    flip(&mut rt);
    assert!(!shown(&rt), "a new setting forgets the caret");

    type_text(&mut rt, "/expand ");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the fold", |s| s.view_state().fold_all.is_some());
    settle(&mut rt);
    assert!(shown(&rt), "/expand wins");
    flip(&mut rt);
    flip(&mut rt);
    assert!(shown(&rt), "and keeps winning");
    assert!(!Settings::load(&dir).show_media);
}

#[test]
fn a_command_of_one_workspace_leaves_the_same_conversation_of_another() {
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    wait_state(&mut state, "the demo", |s| {
        s.view_state().selected.is_some()
    });
    let (teams, _) = state.workspace_teams();
    let mut view = state.view_state().clone();
    let channel = view.selected.clone().unwrap();
    let ts = view.messages.last().unwrap().ts.clone();
    Arc::make_mut(view.messages.last_mut().unwrap())
        .attachments
        .push(picture());
    let collapse = |view: &slack_core::ViewState, folded| {
        let mut v = view.clone();
        v.fold_all = Some(FoldAll {
            seq: 1,
            channel: channel.clone(),
            folded,
        });
        Arc::new(v)
    };
    // The second workspace shows the same conversation id and numbers its command the same.
    let mut other = view.clone();
    other.team_id = teams[1].clone();
    state.publish_view_in(&teams[0], collapse(&view, true));
    state.publish_view_in(&teams[1], collapse(&other, false));
    let key = format!("preview-pic-{ts}-a1");
    let mut rt = launch(state, false);
    settle(&mut rt);
    assert!(info(&rt, &key).is_none(), "folded in the first");
    let at = |rt: &mut Runtime<State>, team: &str| {
        rt.state.notification_clicked_in(team, &channel, None);
        rt.invalidate();
        settle(rt);
    };
    at(&mut rt, &teams[1]);
    rt.state.publish_view_in(&teams[1], collapse(&other, false));
    rt.invalidate();
    settle(&mut rt);
    assert!(info(&rt, &key).is_some(), "open in the second");
}

/// An app's picture card, keyed `preview-pic-<ts>-a1`.
fn picture() -> slack_core::AttachmentRow {
    slack_core::AttachmentRow {
        id: 1,
        kind: slack_core::AttachmentKind::Unfurl,
        bar_color: None,
        pretext: Vec::new(),
        service: None,
        author: None,
        title: None,
        text: Vec::new(),
        text_long: false,
        fields: Vec::new(),
        image: None,
        thumb: None,
        footer: None,
        footer_icon: None,
        time_label: None,
        can_hide: false,
        forward: None,
        blocks: Vec::new(),
        picture: Some(slack_core::Picture {
            title: None,
            link: None,
            alt: None,
            natural: None,
            preview: slack_core::ImagePreview {
                key: slack_core::MediaKey("demo:image-wide".into()),
                display_w: 200,
                display_h: 100,
            },
        }),
    }
}
