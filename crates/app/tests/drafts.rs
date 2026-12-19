//! Drafts: a new composer is prefilled from the view, every edit is saved, a send is not.
//! Headless, on demo data (its #general has a draft).

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, DemoWorkspace, Source};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn demo_runtime() -> Runtime<State> {
    let mut state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    state.record_commands();
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

fn type_text(rt: &mut Runtime<State>, s: &str) {
    key(rt, Key::Text(s.into()), Mods::NONE);
}

fn wait_selected(rt: &mut Runtime<State>, id: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while rt.state.view_state().selected.as_deref() != Some(id) {
        assert!(Instant::now() < deadline, "timed out opening {id}");
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
    }
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

#[test]
fn draft_prefills_new_composer_only() {
    let mut rt = demo_runtime();
    // #general has the demo draft: its composer is created with it.
    rt.click("CDEMOGEN");
    wait_selected(&mut rt, "CDEMOGEN");
    assert!(rt.state.composer_text().starts_with("Notes for Friday"));

    // Live typing is never overwritten by a newer draft in the view.
    type_text(&mut rt, "!");
    let mut v = rt.state.view_state().clone();
    v.drafts = Arc::new([("CDEMOGEN".to_string(), "other".to_string())].into());
    rt.state.publish_view(Arc::new(v));
    assert!(rt.state.composer_text().ends_with("bench!"));

    // A composer that does not exist yet takes its draft.
    let mut v = rt.state.view_state().clone();
    v.selected = Some("CDEMOENG".into());
    v.drafts = Arc::new([("CDEMOENG".to_string(), "half a thought".to_string())].into());
    rt.state.publish_view(Arc::new(v));
    assert_eq!(rt.state.composer_text(), "half a thought");
}

#[test]
fn draft_saved_on_edit() {
    let mut rt = demo_runtime();
    let channel = rt.state.view_state().selected.clone().unwrap();
    type_text(&mut rt, "abc");
    assert_eq!(
        rt.state.sent_drafts().last(),
        Some(&Command::SaveDraft {
            key: channel,
            text: "abc".into()
        })
    );
}

#[test]
fn send_does_not_send_empty_draft() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "hello");
    key(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.composer_text(), "");
    assert!(
        rt.state
            .sent_commands()
            .iter()
            .any(|c| matches!(c, Command::Send { .. }))
    );
    let drafts = rt.state.sent_drafts();
    assert!(!drafts.is_empty());
    assert!(
        drafts
            .iter()
            .all(|c| matches!(c, Command::SaveDraft { text, .. } if !text.is_empty())),
        "{drafts:?}"
    );
}
