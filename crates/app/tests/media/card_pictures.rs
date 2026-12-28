//! The pictures of an app's cards in the demo's #app-controls: they press, open with Enter,
//! carry a name and keep their row's height while loading.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use support::{demo_state, info, press, settle, wait};

const APPS: &str = "CDEMOAPP";

/// #app-controls tall enough for all of it, and the ts of the card holding `text`.
fn open(text: &str) -> (Runtime<State>, String) {
    let env = Env::new(true, 1.0);
    let mut rt = Runtime::new(demo_state(), ui::view, (1200.0, 4000.0), env);
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.click(APPS);
    wait(&mut rt, "#app-controls", |s| {
        s.view_state().selected.as_deref() == Some(APPS)
    });
    let rows = &rt.state.view_state().messages;
    let holds = |title: &str| {
        let m = rows.iter().find(|m| {
            (m.attachments.iter()).any(|a| a.title.as_ref().is_some_and(|t| t.0 == title))
        });
        m.expect("the card").ts.clone()
    };
    let ts = holds(text);
    settle(&mut rt);
    (rt, ts)
}

fn label(rt: &Runtime<State>, key: &str) -> Option<String> {
    info(rt, key).and_then(|e| e.label)
}

fn close(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
    assert_eq!(rt.state.viewer_file(), None);
}

#[test]
fn a_card_image_opens_by_press_and_enter_and_keeps_its_height() {
    let (mut rt, ts) = open("Traffic this week");
    let id = format!("pic-{ts}-i1");
    let open_key = format!("preview-open-{id}");
    assert_eq!(
        label(&rt, &open_key).as_deref(),
        Some("Open Traffic this week")
    );
    let card = format!("attachment-{ts}-1");
    let height = |rt: &Runtime<State>| info(rt, &card).expect("card").rect[3];
    let before = height(&rt);
    rt.click(&open_key);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(id.as_str()));
    close(&mut rt);
    assert_eq!(height(&rt), before, "the picture is in by now");
    rt.update(|_, tx| tx.focus(open_key.clone(), true));
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(id.as_str()));
}

#[test]
fn thumbs_and_block_images_open_and_an_unsized_image_is_only_named() {
    let (mut rt, ts) = open("A new dashboard");
    let thumb = format!("preview-open-pic-{ts}-t1");
    assert_eq!(label(&rt, &thumb).as_deref(), Some("Open A new dashboard"));
    rt.click(&thumb);
    settle(&mut rt);
    assert_eq!(
        rt.state.viewer_file(),
        Some(format!("pic-{ts}-t1").as_str())
    );
    close(&mut rt);
    // The report's chart, a block inside a card, and its context and accessory images.
    let named = |rt: &Runtime<State>, name: &str| {
        let found = rt.elements().into_iter();
        found.filter(|e| e.label.as_deref() == Some(name)).count()
    };
    assert!(named(&rt, "Open Error rate over a week") == 1);
    assert!(named(&rt, "Report logo") == 1);
    assert!(named(&rt, "Grace") >= 1, "context image");
    let unsized_ = |e: &rune::ElementInfo| {
        e.role == "img" && e.label.as_deref() == Some("Screenshot of the failure")
    };
    assert!(rt.elements().iter().any(unsized_));
    assert_eq!(named(&rt, "Open Screenshot of the failure"), 0);
    // The forwarded message's image block is a picture too.
    assert_eq!(named(&rt, "Open A rolling ball"), 1);
}
