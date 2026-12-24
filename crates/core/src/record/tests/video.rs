//! What differs for a video.

use super::*;

/// A video recording "a" in composer C1, three seconds in.
fn filming() -> Records {
    let mut r = Records::default();
    assert!(r.begin(&target("C1"), RecordKind::Video, "a".into()));
    r.step("a", RecordEvent::Started);
    r.step("a", RecordEvent::Elapsed(3.0));
    r
}

#[test]
fn a_video_that_stops_early_is_kept_with_its_note() {
    let text = "Recording stopped early. What was recorded is kept.";
    let mut stopped = filming();
    stopped.step("a", RecordEvent::Stop);
    for mut r in [filming(), stopped] {
        let effects = r.step("a", RecordEvent::Interrupted { duration: 2.0 });
        assert!(!effects.contains(&RecordEffect::DeleteFiles));
        assert!(effects.contains(&RecordEffect::Announce(text.into())));
        let view = r.view(&target("C1")).unwrap();
        assert_eq!(view.phase, RecordPhase::Preview);
        assert_eq!(view.note.as_deref(), Some(text));
        assert_eq!(view.time, "0:02");
    }
}

#[test]
fn a_camera_that_ends_at_the_limit_says_so() {
    let note = |mut r: Records, duration| {
        let effects = r.step("a", RecordEvent::Finished { duration });
        let view = r.view(&target("C1")).unwrap();
        assert_eq!(view.phase, RecordPhase::Preview);
        let said = view.note.clone().map(RecordEffect::Announce);
        assert_eq!(effects, Vec::from_iter(said));
        view.note
    };
    let limit = Some("Reached the 5 minute limit".to_string());
    assert_eq!(note(filming(), 299.5), limit);
    assert_eq!(note(filming(), 299.4), None);
    // The user was just in time.
    let mut stopped = filming();
    stopped.step("a", RecordEvent::Stop);
    assert_eq!(note(stopped, 299.8), None);
}

#[test]
fn video_is_off_on_a_real_account() {
    assert!(!video_available(false));
    assert!(video_available(true));
}
