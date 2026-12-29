//! Custom emoji in message text and reaction pills, and the animation pause, headless on demo data
//! (#design has `:demo-dance:` in text and a reaction on it).

use crate::support;
use rune::a11y::Role;
use rune::{Env, ImageCache, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State, theme::z};
use slack_core::{
    AddPhase, Command, CustomEmoji, DemoWorkspace, EmojiAddCommand, EmojiRef, MediaKey, Source,
    Span,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: &str = "CDEMODSN";

fn runtime() -> Runtime<State> {
    runtime_at(1.0)
}

fn runtime_at(scale: f32) -> Runtime<State> {
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, scale));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    let deadline = Instant::now() + support::scaled(Duration::from_secs(10));
    while !rt.state.images_settled() {
        assert!(Instant::now() < deadline, "timed out waiting for images");
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
    }
    rt.invalidate();
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
}

fn open_design(rt: &mut Runtime<State>) {
    rt.click(DESIGN);
    let deadline = Instant::now() + support::scaled(Duration::from_secs(10));
    while rt.state.view_state().selected.as_deref() != Some(DESIGN) {
        assert!(Instant::now() < deadline, "timed out opening #design");
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
    }
    rt.invalidate();
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
}

/// Scrolls message `ts` into view.
fn show(rt: &mut Runtime<State>, ts: &str) {
    rt.update(|_, tx| tx.scroll_into_view(ts.to_string()));
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

/// The element whose key is `key` plus the `-<position>` suffix of its box.
fn find(rt: &Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    let at = |k: &str| {
        k.strip_prefix(key).is_some_and(|r| {
            r.strip_prefix('-')
                .is_some_and(|n| n.parse::<usize>().is_ok())
        })
    };
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref().is_some_and(at) && !e.exiting)
}

/// The newest message with `:demo-dance:` in its text, and the newest with a reaction on it.
fn with_emoji(rt: &Runtime<State>) -> (String, String) {
    let v = rt.state.view_state();
    let text = v
        .messages
        .iter()
        .rev()
        .find(|m| {
            m.spans.iter().any(
                |s| matches!(s, Span::Emoji(e) if e.name == "demo-dance" && e.custom.is_some()),
            )
        })
        .expect("a message with :demo-dance:");
    let react = v
        .messages
        .iter()
        .rev()
        .find(|m| m.reactions.iter().any(|r| r.emoji.name == "demo-dance"))
        .expect("a message with a demo-dance reaction");
    (text.ts.clone(), react.ts.clone())
}

/// The message text element holding `:demo-dance:` (its bytes stay in the text under the image).
fn text_el(rt: &Runtime<State>) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| {
        e.role == "text"
            && e.text
                .as_deref()
                .is_some_and(|t| t.contains(":demo-dance:"))
    })
}

#[test]
fn custom_emoji_renders_image_when_ready() {
    let mut rt = runtime();
    open_design(&mut rt);
    let (text_ts, react_ts) = with_emoji(&rt);
    // The reaction pill is 16 (z() turns the 80% measure into 100% px).
    let size = z(12.8);
    let keys = |scope: &str| {
        (
            format!("emoji-box-{scope}-{react_ts}-demo-dance"),
            format!("emoji-image-{scope}-{react_ts}-demo-dance"),
        )
    };
    show(&mut rt, &react_ts);
    let box_key = keys("reaction").0;
    let was = find(&rt, &box_key).unwrap_or_else(|| panic!("no reserved box {box_key}"));
    assert!(
        (was.rect[2] - size).abs() < 0.6 && (was.rect[3] - size).abs() < 0.6,
        "pill box is {:?}, want {size}",
        was.rect
    );
    show(&mut rt, &text_ts);
    let text_was = text_el(&rt).expect("the text keeps :demo-dance: before load");
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    settle(&mut rt);
    show(&mut rt, &react_ts);
    let (box_key, img_key) = keys("reaction");
    let e = find(&rt, &img_key).unwrap_or_else(|| panic!("no image {img_key}"));
    assert!(find(&rt, &box_key).is_none(), "the box became the image");
    assert_eq!(
        (e.rect[0], e.rect[2], e.rect[3]),
        (was.rect[0], was.rect[2], was.rect[3]),
        "landing the image moves nothing"
    );
    // Centred on the pill's cross axis, like the standard glyph.
    let pill = find_exact(&rt, &format!("reaction-{react_ts}-demo-dance")).expect("the pill");
    let (img_mid, pill_mid) = (
        e.rect[1] + e.rect[3] / 2.0,
        pill.rect[1] + pill.rect[3] / 2.0,
    );
    assert!(
        (img_mid - pill_mid).abs() < 0.6,
        "image at {img_mid}, pill at {pill_mid}"
    );
    // The text element has the same x, width and height after the image lands.
    show(&mut rt, &text_ts);
    let text_now = text_el(&rt).expect("the text keeps :demo-dance: after load");
    assert_eq!(
        (text_was.rect[0], text_was.rect[2], text_was.rect[3]),
        (text_now.rect[0], text_now.rect[2], text_now.rect[3]),
        "landing the text image moves nothing"
    );
}

/// Copy, search and screen readers see `:name:` where the image is drawn.
#[test]
fn copying_custom_emoji_keeps_name() {
    let mut rt = runtime();
    open_design(&mut rt);
    let (ts, _) = with_emoji(&rt);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    settle(&mut rt);
    show(&mut rt, &ts);
    let e = text_el(&rt).expect("a text element with :demo-dance:");
    assert!(e.text.as_deref().unwrap().contains(":demo-dance:"));
    assert!(
        e.accessible_name
            .as_deref()
            .is_some_and(|n| n.contains(":demo-dance:")),
        "labelled for readers: {:?}",
        e.accessible_name
    );
    assert!(
        rt.elements().iter().all(|e| e
            .key
            .as_deref()
            .is_none_or(|k| !k.starts_with("emoji-image-text"))),
        "no separate box element holds the text image"
    );
}

fn find_exact(rt: &Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

#[test]
fn failed_custom_emoji_keeps_name_during_retry() {
    let mut rt = runtime();
    open_design(&mut rt);
    let (ts, _) = with_emoji(&rt);
    let bad = MediaKey("demo:corrupt".into());
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    // A refresh rebuilds the view from core, so the edit is made again before each draw.
    let draw = |rt: &mut Runtime<State>| {
        rt.state.edit_view(|v| {
            let m = v.messages.iter_mut().find(|m| m.ts == ts).unwrap();
            let m = std::sync::Arc::make_mut(m);
            m.spans = vec![Span::Emoji(EmojiRef {
                name: "broken".into(),
                unicode: None,
                custom: Some(bad.clone()),
            })];
        });
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        show(rt, &ts);
    };
    let shows_name = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|t| t.contains(":broken:")))
    };
    draw(&mut rt);
    let deadline = Instant::now() + support::scaled(Duration::from_secs(10));
    while rt.state.image_counts().1 == 0 {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the failure"
        );
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
        draw(&mut rt);
    }
    assert!(shows_name(&rt) && find(&rt, "emoji-box-text").is_none());
    // The retry is due: it runs (core still holds the bytes, so no new ask) while the name
    // stays, with no empty box in between.
    rt.state.expire_image_failures();
    for _ in 0..30 {
        draw(&mut rt);
        assert!(shows_name(&rt), "the name stays during the retry");
        assert!(
            find(&rt, &format!("emoji-box-text-{ts}-broken")).is_none(),
            "no empty box"
        );
        rt.state.refresh();
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn unknown_custom_emoji_shows_name() {
    let mut rt = runtime();
    open_design(&mut rt);
    let ts = with_emoji(&rt).0;
    rt.state.edit_view(|v| {
        let m = v.messages.iter_mut().find(|m| m.ts == ts).unwrap();
        let m = std::sync::Arc::make_mut(m);
        m.spans = vec![Span::Emoji(EmojiRef {
            name: "no-such-emoji".into(),
            unicode: None,
            custom: None,
        })];
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    show(&mut rt, &ts);
    assert!(
        rt.elements().iter().any(|e| e
            .text
            .as_deref()
            .is_some_and(|t| t.contains(":no-such-emoji:"))),
        "the :name: text is drawn"
    );
    assert!(find(&rt, &format!("emoji-box-text-{ts}-no-such-emoji")).is_none());
}

#[test]
fn window_hidden_pauses_animation() {
    let mut rt = runtime();
    assert!(!rt.animated_images_paused());
    rt.update(|s, tx| ui::on_visibility(s, false, tx));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.animated_images_paused(),
        "hidden window holds the frames"
    );
    rt.update(|s, tx| ui::on_visibility(s, true, tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.animated_images_paused(), "shown again plays on");
}

#[test]
fn picker_custom_emoji_cell_draws_image() {
    let mut rt = runtime();
    open_design(&mut rt);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    rt.click("composer-emoji");
    // Frames send the requests, refresh takes the answers.
    let deadline = Instant::now() + support::scaled(Duration::from_secs(10));
    while !rt
        .elements()
        .iter()
        .any(|e| e.key.as_deref() == Some("emoji-image-pick-demo-dance"))
    {
        assert!(Instant::now() < deadline, "the image never drew");
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
        rt.invalidate();
        rt.frame(0.05);
    }
    let all = rt.elements();
    let image = |k: &str| {
        all.iter()
            .any(|e| e.key.as_deref() == Some(k) && !e.exiting)
    };
    assert!(
        image("emoji-image-pick-demo-dance"),
        "the cell draws the image"
    );
    assert!(
        !all.iter()
            .any(|e| e.text.as_deref() == Some(":demo-dance:")),
        "no :name: text in the cell"
    );
    let cell = all
        .iter()
        .find(|e| e.key.as_deref() == Some("emoji-image-pick-demo-dance"))
        .unwrap();
    assert!((cell.rect[2] - z(16.0)).abs() < 0.6 && (cell.rect[3] - z(16.0)).abs() < 0.6);
}

/// A 64 px emoji (the demo's; a real one is 128) drawn at 22 pt is decoded for the pixels it covers: 44 on a 2x screen, 22 on a
/// 1x one. Zooming in decodes it again for the bigger draw (a zoom out keeps the sharp one).
#[test]
fn custom_emoji_decodes_for_what_is_drawn() {
    let key = MediaKey("demo:emoji-demo-dance".into());
    let held = |rt: &Runtime<State>| rt.state.image_held_size(&key).expect("decoded")[0];
    let mut one = runtime_at(1.0);
    open_design(&mut one);
    one.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    settle(&mut one);
    assert!((22..=23).contains(&held(&one)), "1x holds {}", held(&one));

    let mut rt = runtime_at(2.0);
    open_design(&mut rt);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    settle(&mut rt);
    assert!((44..=45).contains(&held(&rt)), "2x holds {}", held(&rt));
    for (k, want) in [('=', 48..=50), ('-', 48..=50)] {
        rt.key(KeyEvent {
            key: Key::Command(k),
            mods: Mods::CMD,
        });
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert!(want.contains(&held(&rt)), "{k}: holds {}", held(&rt));
    }
    // The window moves to a 3x screen: 66 px wanted, the demo's 64 px source is all there is,
    // and is not scaled up.
    rt.set_viewport((1200.0, 800.0), 3.0);
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    assert_eq!(held(&rt), 64, "3x");
}

// The "Add emoji" dialog.

/// A 64 px PNG.
fn picture() -> PathBuf {
    PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/tray-unread.png"
    ))
}

fn demo() -> Runtime<State> {
    let mut rt = support::demo_runtime_keys();
    support::wait_synced(&mut rt);
    rt
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    support::settle(rt);
}

fn open_from_composer(rt: &mut Runtime<State>) {
    click(rt, "composer-emoji");
    click(rt, "picker-add-emoji");
    assert!(support::has_key(rt, "emoji-add"));
}

fn choose_file(rt: &mut Runtime<State>, path: PathBuf) {
    click(rt, "emoji-add-file");
    rt.resolve_file_dialog(Some(path)).expect("a file dialog");
    // The answer runs on a later frame.
    support::settle(rt);
    support::wait(rt, "the file", |s| {
        let v = &s.view_state().emoji_add;
        v.picture.is_some() || v.picture_problem.is_some()
    });
}

fn name(rt: &mut Runtime<State>, typed: &str) {
    click(rt, "emoji-add-name");
    support::type_text(rt, typed);
    support::settle(rt);
}

fn adds(rt: &Runtime<State>) -> usize {
    support::count(rt, |c| {
        matches!(c, Command::EmojiAdd(EmojiAddCommand::Add { .. }))
    })
}

fn added(rt: &mut Runtime<State>, name: &str) {
    support::wait(rt, "the emoji", |s| {
        s.view_state().custom_emoji.named(name).is_some()
    });
    support::wait(rt, "the dialog to close", |s| {
        s.view_state().emoji_add.picture.is_none()
    });
    assert!(!support::has_key(rt, "emoji-add"), "the dialog closed");
}

/// The picker's search finds `name`; Enter picks it.
fn pick(rt: &mut Runtime<State>, name: &str) {
    assert_eq!(support::focused_key(rt).as_deref(), Some("emoji-search"));
    support::type_text(rt, name);
    support::settle(rt);
    assert!(support::has_key(rt, &format!("emoji-{name}")));
    support::press(rt, Key::Enter, Mods::NONE);
    support::settle(rt);
}

fn draft(rt: &Runtime<State>) -> String {
    rt.state.composer_text().to_string()
}

#[test]
fn an_added_picture_is_in_the_picker_and_the_draft_stays() {
    let mut rt = demo();
    click(&mut rt, "composer-input");
    support::type_text(&mut rt, "hello ");
    open_from_composer(&mut rt);
    assert_eq!(support::focused_key(&rt).as_deref(), Some("emoji-add-name"));
    choose_file(&mut rt, picture());
    support::type_text(&mut rt, "Party-Cat");
    support::settle(&mut rt);
    click(&mut rt, "emoji-add-save");
    added(&mut rt, "party-cat");
    pick(&mut rt, "party-cat");
    let text = draft(&rt);
    assert!(text.starts_with("hello "), "{text:?}");
    assert!(text.contains(":party-cat:"), "{text:?}");
}

#[test]
fn a_taken_name_and_a_picture_too_large_keep_save_off() {
    let tmp = tempfile::tempdir().unwrap();
    let mut rt = demo();
    open_from_composer(&mut rt);
    let large = tmp.path().join("large.png");
    std::fs::write(&large, vec![0; 129 * 1024]).unwrap();
    choose_file(&mut rt, large);
    assert!(support::has_text(&rt, "The picture is over 128 KB."));
    name(&mut rt, "fine");
    click(&mut rt, "emoji-add-save");
    assert_eq!(adds(&rt), 0);

    choose_file(&mut rt, picture());
    click(&mut rt, "emoji-add-name");
    support::press(&mut rt, Key::Command('a'), support::primary());
    support::type_text(&mut rt, "demo-dance");
    support::settle(&mut rt);
    assert!(support::has_text(&rt, "That name is already taken."));
    click(&mut rt, "emoji-add-save");
    support::press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(adds(&rt), 0);
}

#[test]
fn an_alias_is_added_for_a_chosen_emoji() {
    let mut rt = demo();
    open_from_composer(&mut rt);
    click(&mut rt, "emoji-add-alias");
    click(&mut rt, "emoji-add-choose");
    assert!(support::has_key(&rt, "emoji-picker"));
    assert!(!support::has_key(&rt, "picker-add-emoji"));
    support::type_text(&mut rt, "rocket");
    support::settle(&mut rt);
    support::press(&mut rt, Key::Enter, Mods::NONE);
    support::settle(&mut rt);
    assert!(support::has_key(&rt, "emoji-add-chosen"));
    // The focus is back in the dialog's name field.
    assert_eq!(support::focused_key(&rt).as_deref(), Some("emoji-add-name"));
    support::type_text(&mut rt, "liftoff");
    support::settle(&mut rt);
    support::press(&mut rt, Key::Enter, Mods::NONE);
    added(&mut rt, "liftoff");
}

#[test]
fn a_refusal_keeps_the_input() {
    let mut rt = demo();
    open_from_composer(&mut rt);
    choose_file(&mut rt, picture());
    name(&mut rt, "demo-refused");
    click(&mut rt, "emoji-add-save");
    support::wait(&mut rt, "the refusal", |s| {
        matches!(s.view_state().emoji_add.phase, AddPhase::Refused(_))
    });
    let AddPhase::Refused(why) = rt.state.view_state().emoji_add.phase.clone() else {
        unreachable!()
    };
    assert!(support::has_text(&rt, &why));
    assert!(rt.state.view_state().emoji_add.picture.is_some());
    let field = support::info(&rt, "emoji-add-name").expect("the field");
    assert_eq!(field.text.as_deref(), Some("demo-refused"));
    // A changed name is not the refused one.
    name(&mut rt, "2");
    assert!(!support::has_text(&rt, &why));
}

#[test]
fn nothing_changes_while_an_add_is_on_its_way() {
    let mut rt = demo();
    open_from_composer(&mut rt);
    name(&mut rt, "kept");
    rt.state.edit_view(|v| v.emoji_add.phase = AddPhase::Busy);
    rt.invalidate();
    support::settle(&mut rt);
    support::type_text(&mut rt, "x");
    support::settle(&mut rt);
    let text = support::info(&rt, "emoji-add-name").and_then(|f| f.text);
    assert_eq!(text.as_deref(), Some("kept"));
    click(&mut rt, "emoji-add-alias");
    assert!(!support::has_key(&rt, "emoji-add-choose"), "tabs are off");
    rt.state.edit_view(|v| v.emoji_add.phase = AddPhase::Idle);
    click(&mut rt, "emoji-add-alias");
    rt.state.edit_view(|v| v.emoji_add.phase = AddPhase::Busy);
    rt.invalidate();
    support::settle(&mut rt);
    click(&mut rt, "emoji-add-choose");
    assert!(!support::has_key(&rt, "emoji-picker"), "so are choices");
}

#[test]
fn a_capital_in_the_middle_keeps_the_caret() {
    let mut rt = demo();
    open_from_composer(&mut rt);
    name(&mut rt, "ac");
    support::press(&mut rt, Key::Left, Mods::NONE);
    support::type_text(&mut rt, "B");
    support::settle(&mut rt);
    support::type_text(&mut rt, "x");
    support::settle(&mut rt);
    let text = support::info(&rt, "emoji-add-name").and_then(|f| f.text);
    assert_eq!(text.as_deref(), Some("abxc"));
}

#[test]
fn escape_in_the_alias_picker_goes_back_to_its_button() {
    let mut rt = demo();
    open_from_composer(&mut rt);
    click(&mut rt, "emoji-add-alias");
    click(&mut rt, "emoji-add-choose");
    support::press(&mut rt, Key::Escape, Mods::NONE);
    support::settle(&mut rt);
    assert!(!support::has_key(&rt, "emoji-picker"));
    assert_eq!(
        support::focused_key(&rt).as_deref(),
        Some("emoji-add-choose")
    );
}

#[test]
fn the_previews_say_when_they_hold_a_picture() {
    let mut rt = demo();
    open_from_composer(&mut rt);
    let label = |rt: &Runtime<State>| support::info(rt, "emoji-add-light").unwrap().label;
    assert_eq!(label(&rt).as_deref(), Some("Preview on light"));
    choose_file(&mut rt, picture());
    assert_eq!(
        label(&rt).as_deref(),
        Some("Preview on light, picture added")
    );
}

/// From a reaction: closing brings the picker back for the same message.
#[test]
fn a_reaction_keeps_its_message() {
    let mut rt = demo();
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    support::hover(&mut rt, &format!("line-{ts}"));
    support::settle(&mut rt);
    click(&mut rt, &format!("react-{ts}"));
    click(&mut rt, "picker-add-emoji");
    support::pointer_away(&mut rt);
    choose_file(&mut rt, picture());
    name(&mut rt, "thanks-cat");
    click(&mut rt, "emoji-add-save");
    added(&mut rt, "thanks-cat");
    pick(&mut rt, "thanks-cat");
    support::wait(&mut rt, "the reaction", |s| {
        let row = s.view_state().messages.iter().find(|m| m.ts == ts);
        row.is_some_and(|m| m.reactions.iter().any(|r| r.emoji.name == "thanks-cat"))
    });
}

#[test]
fn escape_goes_back_to_the_status_dialog() {
    let mut rt = demo();
    let shift_cmd = Mods {
        shift: true,
        ..support::primary()
    };
    support::press(&mut rt, Key::Command('y'), shift_cmd);
    support::settle(&mut rt);
    support::type_text(&mut rt, "Away");
    click(&mut rt, "status-emoji-button");
    click(&mut rt, "picker-add-emoji");
    assert!(support::has_key(&rt, "emoji-add"));
    support::press(&mut rt, Key::Escape, Mods::NONE);
    support::settle(&mut rt);
    assert!(!support::has_key(&rt, "emoji-add"));
    assert!(support::has_key(&rt, "emoji-picker"));
    support::press(&mut rt, Key::Escape, Mods::NONE);
    support::settle(&mut rt);
    assert!(!support::has_key(&rt, "emoji-picker"));
    assert!(support::has_key(&rt, "status-modal"));
    let (text, ..) = rt.state.status_modal_fields().unwrap();
    assert_eq!(text, "Away");
}

#[test]
fn no_add_emoji_where_it_cannot_be_added() {
    let mut rt = demo();
    rt.state.edit_view(|v| v.emoji_add.available = false);
    click(&mut rt, "composer-emoji");
    assert!(support::has_key(&rt, "emoji-footer"));
    assert!(!support::has_key(&rt, "picker-add-emoji"));
}

// Custom emoji that change under the open picker's arrows.

fn set_custom(rt: &mut Runtime<State>, names: &[&str]) {
    let pairs = names
        .iter()
        .map(|n| (n.to_string(), format!("demo:emoji-{n}")));
    let custom = Arc::new(CustomEmoji::from_pairs(pairs));
    rt.state.edit_view(|v| v.custom_emoji = custom);
    rt.invalidate();
    rt.frame(1.0 / 60.0);
}

/// The names of the selected options.
fn selected(rt: &Runtime<State>) -> Vec<String> {
    let nodes = rt.accessibility_tree().nodes;
    let on = nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::ListBoxOption && n.is_selected() == Some(true));
    on.map(|(_, n)| n.label().unwrap_or_default().to_string())
        .collect()
}

/// The composer's picker searching "qqx", the second of two custom matches active.
fn second_match_active() -> Runtime<State> {
    let mut rt = demo();
    click(&mut rt, "composer-emoji");
    set_custom(&mut rt, &["qqx_b", "qqx_c"]);
    support::type_text(&mut rt, "qqx");
    for _ in 0..2 {
        support::press(&mut rt, Key::Down, Mods::NONE);
        support::press(&mut rt, Key::Right, Mods::NONE);
    }
    support::settle(&mut rt);
    assert_eq!(selected(&rt), ["qqx c"]);
    rt
}

#[test]
fn the_active_emoji_is_followed_when_the_results_shift() {
    let mut rt = second_match_active();
    set_custom(&mut rt, &["qqx_a", "qqx_b", "qqx_c"]);
    assert_eq!(selected(&rt), ["qqx c"]);
    support::press(&mut rt, Key::Left, Mods::NONE);
    support::settle(&mut rt);
    assert_eq!(selected(&rt), ["qqx b"]);
    support::press(&mut rt, Key::Enter, Mods::NONE);
    support::settle(&mut rt);
    assert!(draft(&rt).contains(":qqx_b:"), "{:?}", draft(&rt));
}

#[test]
fn a_removed_active_emoji_is_dropped() {
    let mut rt = second_match_active();
    set_custom(&mut rt, &["qqx_b"]);
    assert!(selected(&rt).is_empty());
    set_custom(&mut rt, &[]);
    for key in [Key::Down, Key::Up, Key::Left, Key::Right] {
        support::press(&mut rt, key, Mods::NONE);
    }
    support::settle(&mut rt);
    assert!(selected(&rt).is_empty());
    set_custom(&mut rt, &["qqx_b"]);
    support::press(&mut rt, Key::Down, Mods::NONE);
    support::settle(&mut rt);
    assert_eq!(selected(&rt), ["qqx b"]);
}

/// As core would publish it: the open picker takes the change.
fn publish_custom(rt: &mut Runtime<State>, names: &[&str]) {
    let mut view = rt.state.view_state().clone();
    let pairs = names
        .iter()
        .map(|n| (n.to_string(), format!("demo:emoji-{n}")));
    view.custom_emoji = Arc::new(CustomEmoji::from_pairs(pairs));
    // No "Frequently used", so "Custom" is the first section.
    view.frequent_emoji = Default::default();
    rt.state.publish_view(Arc::new(view));
    rt.invalidate();
    support::settle(rt);
}

#[test]
fn an_emoji_removed_under_the_open_picker_cannot_be_picked() {
    let mut rt = demo();
    publish_custom(&mut rt, &["qqx_b", "qqx_c"]);
    // The custom section is the first one on show.
    click(&mut rt, "composer-emoji");
    support::press(&mut rt, Key::Down, Mods::NONE);
    support::settle(&mut rt);
    assert_eq!(selected(&rt), ["qqx b"]);
    publish_custom(&mut rt, &["qqx_c"]);
    assert!(!support::has_key(&rt, "emoji-qqx_b"));
    assert!(support::has_key(&rt, "emoji-qqx_c"));
    assert!(selected(&rt).is_empty());
    support::press(&mut rt, Key::Enter, Mods::NONE);
    support::settle(&mut rt);
    assert!(!draft(&rt).contains("qqx_b"), "{:?}", draft(&rt));
}
