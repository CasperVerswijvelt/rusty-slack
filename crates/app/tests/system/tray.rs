//! The tray icon follows the state and is applied only on change; the Preferences toggle takes
//! it away at once. A recording sink only: no real tray.

use rusty_slack::tray::RecordingTray;
use rusty_slack::ui::State;
use slack_core::{TrayGlyph, TrayView};
use std::sync::Arc;

fn demo() -> (State, RecordingTray) {
    let mut s = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let tray = RecordingTray::default();
    s.set_tray_sink(Arc::new(tray.clone()));
    (s, tray)
}

fn last(t: &RecordingTray) -> Option<TrayView> {
    t.history().last().cloned().flatten()
}

#[test]
fn tray_appears_when_the_shell_is_ready_and_updates_only_on_change() {
    let (mut s, tray) = demo();
    s.update_tray();
    assert!(tray.history().is_empty(), "nothing before the shell is up");
    s.tray_ready();
    assert_eq!(tray.history().len(), 1);
    let first = last(&tray).unwrap();
    assert_eq!(first.glyph, TrayGlyph::Mentions, "the demo has mentions");
    s.update_tray();
    s.update_badge();
    assert_eq!(tray.history().len(), 1);
    s.edit_view_in("TDEMO", |v| {
        if let Some(row) = v.sections.iter_mut().flat_map(|s| &mut s.rows).next() {
            row.mentions += 100;
        }
    });
    s.update_badge();
    assert_eq!(tray.history().len(), 2);
    assert_eq!(last(&tray).unwrap().count.as_deref(), Some("99+"));
}

#[test]
fn turning_the_setting_off_removes_the_tray_and_on_brings_it_back() {
    let (mut s, tray) = demo();
    s.tray_ready();
    s.set_tray_icon_for_test(false);
    assert_eq!(tray.history().last(), Some(&None));
    s.set_tray_icon_for_test(true);
    assert!(last(&tray).is_some());
    assert_eq!(tray.history().len(), 3);
}

#[test]
fn a_tray_that_goes_away_reopens_only_a_closed_window() {
    let (mut s, _) = demo();
    assert!(!s.tray_lost_window(false, false), "the window is open");
    s.window_closed();
    assert!(s.tray_lost_window(false, false));
    assert!(!s.tray_lost_window(false, true), "the tray is back");
    assert!(!s.tray_lost_window(true, false), "macOS has the Dock");
}

/// Writes the icon bitmaps for the preview sheet: `TRAY_PREVIEW_DIR=<dir> cargo nextest run -p rusty-slack
/// --test system tray:: --run-ignored only`.
#[test]
#[ignore]
fn dump_icons() {
    let dir = std::env::var("TRAY_PREVIEW_DIR").expect("TRAY_PREVIEW_DIR");
    for (name, g) in [
        ("plain", TrayGlyph::Plain),
        ("unread", TrayGlyph::Unread),
        ("mentions", TrayGlyph::Mentions),
    ] {
        // 1x, the 2x the menu bar shows, and 8x for a close look.
        for d in [1, 2, 8] {
            let p = rusty_slack::tray_icon::pixels(g, d, [255; 3]);
            std::fs::write(format!("{dir}/{name}-{d}x.rgba"), p).unwrap();
        }
    }
}
