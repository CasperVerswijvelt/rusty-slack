//! A recording in a conversation window beside the main one.

use super::*;
use support::windows::{self, in_window, is_open};

const RANDOM: &str = "CDEMORND";

#[test]
fn closing_its_window_keeps_it() {
    let (_tmp, dir) = scratch();
    let mut rt = windows::launch();
    set_recording(&mut rt.state, Box::new(FakeDevices::default()), &dir);
    ready(&mut rt);
    let key = windows::open(&mut rt, RANDOM);
    in_window(&mut rt, &key, |w| {
        let mic = |w: &Runtime<State>| info(w, MIC).map(|i| (i.rect, i.visible, i.disabled));
        let before = mic(w);
        click(w, MIC);
        run(w, 1.0, 0.05);
        let shown: Vec<_> = w
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.contains("record") || k.contains("composer-"))
            .collect();
        assert!(
            has_key(w, STOP),
            "mic {before:?} then {:?}, shown {shown:?}",
            mic(w)
        );
    });
    assert!(rt.request_close_window(&key));
    settle(&mut rt);
    assert!(!is_open(&rt, &key));
    let sidecar = fs::read_to_string(&files(&dir, "json")[0]).unwrap();
    assert!(sidecar.contains("\"finished\":true"));
    assert_eq!(files(&dir, "wav").len(), 1);

    rt.click(RANDOM);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(RANDOM)
    });
    assert!(has_key(&rt, PLAY), "it waits in the main window");
}
