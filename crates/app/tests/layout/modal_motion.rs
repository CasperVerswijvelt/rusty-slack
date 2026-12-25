//! A modal that core shows or hides arrives in a wake-up commit no input caused, which Rune
//! mounts and unmounts at once unless the commit asks to animate (`State::wake_refresh`).

use crate::support;
use rune::{Key, Mods, Runtime, Tx};
use rusty_slack::ui::State;
use std::time::{Duration, Instant};
use support::{demo_runtime_keys, press, settle, type_text, wait};

/// Rename from the details: the form closes on core's answer while the details stay open.
#[test]
fn a_form_closing_over_the_open_details_arrives_in_an_animated_commit() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.click("CDEMORND");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    settle(&mut rt);
    press(
        &mut rt,
        Key::Command('i'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    wait(&mut rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.loaded)
    });
    rt.click("details-edit-name");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.form_open());
    type_text(&mut rt, "2");
    press(&mut rt, Key::Enter, Mods::NONE);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let mut tx = Tx::at(10.0);
        rt.state.wake_refresh(&mut tx, false);
        if !rt.state.form_open() {
            assert!(rt.state.view_state().details.is_some(), "details stay");
            assert!(tx.requested().animated(), "the form closes animated");
            break;
        }
        assert!(Instant::now() < deadline, "the form never closed");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Wakes the UI as core does, until the details modal is `shown`; says whether that commit
/// asked for animation.
fn wake_until(rt: &mut Runtime<State>, shown: bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let mut tx = Tx::at(10.0);
        let was = rt.state.view_state().details.is_some();
        rt.state.wake_refresh(&mut tx, false);
        if rt.state.view_state().details.is_some() == shown && was != shown {
            return tx.requested().animated();
        }
        assert!(Instant::now() < deadline, "the details never changed");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_modal_core_opens_or_closes_arrives_in_an_animated_commit() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.click("CDEMORND");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    settle(&mut rt);
    press(
        &mut rt,
        Key::Command('i'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    assert!(wake_until(&mut rt, true), "opening is animated");
    rt.invalidate();
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    assert!(wake_until(&mut rt, false), "closing is animated");
}
