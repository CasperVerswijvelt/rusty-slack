//! Pins and bookmarks (D13, D14). Headless, on demo data: #general has pins and three bookmarks
//! (a link with an emoji, a link with an icon, and a file without a link).

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::Command;
use support::{count, demo_runtime_keys, has_key, has_text, info, press, settle, type_text, wait};

const GENERAL: &str = "CDEMOGEN";

fn open_general() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click(GENERAL);
    wait(&mut rt, "the channel", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(GENERAL) && !v.bookmarks.is_empty()
    });
    settle(&mut rt);
    rt
}

/// Up from the empty composer focuses the newest message.
fn focus_newest(rt: &mut Runtime<State>) -> String {
    rt.click("composer-input");
    // #general starts with a draft: clear it, Up is the caret's while it has text.
    press(rt, Key::Command('a'), Mods::CMD);
    press(rt, Key::Backspace, Mods::NONE);
    assert_eq!(rt.state.composer_text(), "");
    press(rt, Key::Up, Mods::SHIFT);
    settle(rt);
    rt.state
        .focused_message()
        .expect("a focused message")
        .to_string()
}

#[test]
fn p_toggles_pin_on_focused_message() {
    let mut rt = open_general();
    let ts = focus_newest(&mut rt);
    press(&mut rt, Key::Text("p".into()), Mods::NONE);
    assert_eq!(
        rt.state
            .sent_commands()
            .iter()
            .filter(|c| matches!(c, Command::TogglePin { .. }))
            .collect::<Vec<_>>(),
        [&Command::TogglePin {
            channel: GENERAL.into(),
            ts
        }]
    );
}

#[test]
fn header_pin_button_opens_list_and_row_jumps() {
    let mut rt = open_general();
    assert!(!has_key(&rt, "pins-popover"));
    rt.click("header-pins");
    assert_eq!(
        count(
            &rt,
            |c| matches!(c, Command::LoadPins { channel } if channel == GENERAL)
        ),
        1
    );
    wait(&mut rt, "the pinned list", |s| {
        s.view_state()
            .pins
            .as_ref()
            .is_some_and(|p| p.status == slack_core::PinsStatus::Ready)
    });
    assert!(has_key(&rt, "pins-popover"));
    let rows = rt.state.view_state().pins.as_ref().unwrap().rows.clone();
    assert!(!rows.is_empty(), "demo #general has pins");
    // 400 wide, at most 480 tall.
    let card = info(&rt, "pins-popover").unwrap().rect;
    assert!(
        (card[2] - 400.0).abs() < 1.0 && card[3] <= 480.5,
        "{card:?}"
    );
    let first = rows[0].ts.clone();
    rt.click(&format!("pin-row-{first}"));
    assert_eq!(
        count(&rt, |c| matches!(
            c,
            Command::JumpToMessage { channel, ts, .. } if channel == GENERAL && *ts == first
        )),
        1
    );
    settle(&mut rt);
    assert!(!has_key(&rt, "pins-popover"));
}

#[test]
fn a_name_in_the_pinned_list_opens_the_card_over_it() {
    let mut rt = open_general();
    rt.click("header-pins");
    wait(&mut rt, "the pinned list", |s| {
        s.view_state()
            .pins
            .as_ref()
            .is_some_and(|p| p.status == slack_core::PinsStatus::Ready)
    });
    settle(&mut rt);
    let first = rt.state.view_state().pins.as_ref().unwrap().rows[0]
        .ts
        .clone();
    rt.click(&format!("pin-author-{first}"));
    wait(&mut rt, "the card", |s| s.view_state().profile.is_some());
    settle(&mut rt);
    assert!(has_key(&rt, "profile-popover") && has_key(&rt, "pins-popover"));
    let jumps = |c: &Command| matches!(c, Command::JumpToMessage { .. });
    assert_eq!(count(&rt, jumps), 0);
    // The card is on top: its button takes the press.
    rt.click("profile-full");
    wait(&mut rt, "the full profile", |s| {
        s.view_state().full_profile.is_some()
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "pins-popover"));
}

/// The divider takes a whole point at 1x, not its 0.5: the popover's height has room for it, so
/// its list does not scroll.
#[test]
fn the_pinned_list_fits_its_popover_at_every_scale() {
    for scale in [1.0, 1.5, 2.0] {
        let mut rt = open_general();
        rt.set_viewport((1200.0, 800.0), scale);
        rt.click("header-pins");
        wait(&mut rt, "the pinned list", |s| {
            s.view_state()
                .pins
                .as_ref()
                .is_some_and(|p| p.status == slack_core::PinsStatus::Ready)
        });
        settle(&mut rt);
        settle(&mut rt);
        let (_, max) = rt.scroll_max_f64("pins-list").expect("the list");
        assert!(max < 0.01, "{scale}: {max}");
    }
}

#[test]
fn bookmark_chip_opens_link() {
    let mut rt = open_general();
    assert!(has_key(&rt, "bookmark-BkDemo2"));
    rt.click("bookmark-BkDemo1");
    assert_eq!(rt.take_url_requests(), ["https://example.com/handbook"]);
    // The file bookmark has no link: its chip is disabled.
    assert!(has_key(&rt, "bookmark-BkDemo3"));
    rt.click("bookmark-BkDemo3");
    assert!(rt.take_url_requests().is_empty());
}

fn open_form(rt: &mut Runtime<State>) {
    rt.click("header-tab-add");
    rt.click("header-add-bookmark");
    assert!(has_key(rt, "form-modal"));
}

#[test]
fn add_bookmark_form_sends_command() {
    let mut rt = open_general();
    open_form(&mut rt);
    assert_eq!(support::focused_key(&rt).as_deref(), Some("form-input"));
    // Nothing to add without a link.
    rt.click("form-submit");
    assert_eq!(count(&rt, |c| matches!(c, Command::AddBookmark { .. })), 0);
    type_text(&mut rt, "https://example.com/new");
    rt.click("form-input-2");
    type_text(&mut rt, "New thing");
    rt.click("form-submit");
    assert_eq!(
        rt.state
            .sent_commands()
            .iter()
            .filter(|c| matches!(c, Command::AddBookmark { .. }))
            .collect::<Vec<_>>(),
        [&Command::AddBookmark {
            channel: GENERAL.into(),
            link: "https://example.com/new".into(),
            title: Some("New thing".into()),
        }]
    );
    // Core accepted it: the form closes and the chip joins the bar.
    wait(&mut rt, "the bookmark", |s| {
        s.view_state().bookmarks.len() == 4
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "form-modal"));
}

#[test]
fn add_bookmark_form_shows_core_error() {
    let mut rt = open_general();
    open_form(&mut rt);
    type_text(&mut rt, "ftp://example.com/nope");
    rt.click("form-submit");
    wait(&mut rt, "core's answer", |s| {
        s.view_state()
            .bookmark_add
            .as_ref()
            .is_some_and(|a| a.error.is_some())
    });
    let error = rt
        .state
        .view_state()
        .bookmark_add
        .as_ref()
        .and_then(|a| a.error.clone())
        .unwrap();
    assert!(has_key(&rt, "form-modal"), "the form stays open");
    assert!(has_text(&rt, &error), "shows core's error: {error}");
    assert_eq!(rt.state.view_state().bookmarks.len(), 3);
}

#[test]
fn pinned_message_shows_pinned_by_line() {
    let mut rt = open_general();
    let ts = focus_newest(&mut rt);
    assert!(!has_key(&rt, &format!("pinned-label-{ts}")));
    press(&mut rt, Key::Text("p".into()), Mods::NONE);
    wait(&mut rt, "the pin", |s| {
        s.view_state()
            .messages
            .iter()
            .any(|m| m.ts == ts && m.pinned_by.is_some())
    });
    assert!(has_key(&rt, &format!("pinned-label-{ts}")));
    assert!(has_text(&rt, "Pinned by you"));
    // The header count follows.
    assert!(has_key(&rt, "header-pins"));
}

#[test]
fn bookmarks_bar_has_divider() {
    let rt = open_general();
    let bar = info(&rt, "bookmarks-bar").expect("the bar").rect;
    let line = info(&rt, "bookmarks-divider").expect("the divider").rect;
    assert!((line[3] - 1.0).abs() < 0.01, "{line:?}");
    assert!(
        (line[1] + line[3] - (bar[1] + bar[3])).abs() < 0.01,
        "{line:?} {bar:?}"
    );
    assert!(line[2] >= bar[2] - 0.5, "{line:?} {bar:?}");
}

#[test]
fn pinned_rows_have_dividers() {
    let mut rt = open_general();
    rt.click("header-pins");
    wait(&mut rt, "the pinned list", |s| {
        s.view_state()
            .pins
            .as_ref()
            .is_some_and(|p| p.status == slack_core::PinsStatus::Ready)
    });
    let rows = rt.state.view_state().pins.as_ref().unwrap().rows.clone();
    assert!(rows.len() > 1, "demo #general has several pins");
    assert!(!has_key(&rt, &format!("pin-divider-{}", rows[0].ts)));
    for m in &rows[1..] {
        let r = info(&rt, &format!("pin-row-{}", m.ts))
            .expect("the row")
            .rect;
        let line = info(&rt, &format!("pin-divider-{}", m.ts))
            .expect("a divider above the row")
            .rect;
        assert!((line[3] - 1.0).abs() < 0.01, "{line:?}");
        assert!((line[1] - r[1]).abs() < 0.01, "{line:?} {r:?}");
        assert!(line[2] >= r[2] - 0.5, "{line:?} {r:?}");
    }
}

/// Adds `n` bookmarks through the form, one at a time.
fn add_bookmarks(rt: &mut Runtime<State>, n: usize) {
    for i in 0..n {
        let want = rt.state.view_state().bookmarks.len() + 1;
        open_form(rt);
        type_text(rt, &format!("https://example.com/extra-{i}"));
        rt.click("form-input-2");
        type_text(rt, &format!("Extra {i}"));
        rt.click("form-submit");
        wait(rt, "the bookmark", |s| {
            s.view_state().bookmarks.len() == want
        });
        assert!(!has_key(rt, "form-modal"));
    }
}

#[test]
fn narrow_bar_hides_chips_behind_more() {
    let mut rt = open_general();
    // All fit: no More chip.
    assert!(!has_key(&rt, "bookmark-more"));
    add_bookmarks(&mut rt, 17);
    let all = rt.state.view_state().bookmarks.clone();
    assert_eq!(all.len(), 20);
    assert!(has_key(&rt, "bookmark-more"), "the More chip shows");
    let hidden: Vec<_> = all
        .iter()
        .filter(|b| !has_key(&rt, &format!("bookmark-{}", b.id)))
        .collect();
    assert!(!hidden.is_empty() && hidden.len() < 20);
    // The hidden ones are the tail: chips and menu split the list in order.
    assert_eq!(hidden[0].id, all[20 - hidden.len()].id);
    let bar = info(&rt, "bookmarks-bar").unwrap().rect;
    let add = info(&rt, "bookmark-add").unwrap().rect;
    assert!(
        add[0] + add[2] <= bar[0] + bar[2] + 0.5,
        "the add chip is reachable"
    );

    rt.click("bookmark-more");
    for b in all.iter() {
        let listed = has_key(&rt, &format!("bookmark-more-{}", b.id));
        assert_eq!(listed, hidden.iter().any(|h| h.id == b.id), "{}", b.title);
    }
    // Keys: Down highlights the first, Enter opens it.
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.take_url_requests(), [hidden[0].link.clone().unwrap()]);
    assert!(!has_key(&rt, "bookmark-more-menu"));

    // Clicking a listed item opens it as its chip would.
    rt.click("bookmark-more");
    let last = hidden[1];
    rt.click(&format!("bookmark-more-{}", last.id));
    assert_eq!(rt.take_url_requests(), [last.link.clone().unwrap()]);

    // A wider pane shows them all again.
    rt.set_viewport((5000.0, 800.0), 1.0);
    settle(&mut rt);
    assert!(!has_key(&rt, "bookmark-more"));
    assert!(has_key(&rt, &format!("bookmark-{}", last.id)));
}
