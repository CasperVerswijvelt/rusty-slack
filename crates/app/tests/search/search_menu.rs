//! The search menu (Cmd+K and the bar). Headless, on demo data: how it opens, what its rows do,
//! where the focus goes back to, and that nothing overlaps or moves while results change.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::Command;
use support::{
    count, demo_runtime_keys, focused_key, has_key, info, press, settle, settle_frames, step,
    type_text, wait,
};

const FRAME: f64 = 1.0 / 60.0;

fn cmd_k(rt: &mut Runtime<State>) {
    press(rt, Key::Command('k'), Mods::CMD);
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect
}

fn searched(rt: &Runtime<State>, f: impl Fn(&str) -> bool) -> usize {
    count(
        rt,
        |c| matches!(c, Command::Search { query, .. } if f(query)),
    )
}

/// The y of every selected row's Enter chip.
fn chips(rt: &Runtime<State>) -> Vec<[f32; 4]> {
    rt.elements()
        .into_iter()
        .filter(|e| e.text.as_deref() == Some("Enter") && e.opacity > 0.5)
        .map(|e| e.rect)
        .collect()
}

#[test]
fn a_keystroke_builds_the_menu_once() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    type_text(&mut rt, "g");
    settle(&mut rt);
    let before = rt.state.search_menu_builds();
    type_text(&mut rt, "e");
    // Frames only: a view core publishes meanwhile (the channel is marked read after a delay)
    // rightly builds the menu again.
    settle_frames(&mut rt);
    assert_eq!(rt.state.search_menu_builds() - before, 1);
}

#[test]
fn cmd_k_type_enter_jumps() {
    let mut rt = demo_runtime_keys();
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    assert!(!has_key(&rt, "search-menu"));
    cmd_k(&mut rt);
    assert!(has_key(&rt, "search-menu"));
    assert_eq!(focused_key(&rt).as_deref(), Some("search-field"));
    type_text(&mut rt, "engi");
    assert!(has_key(&rt, "sm-conv-CDEMOENG"));
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    assert!(!has_key(&rt, "search-menu"), "the menu closed");
    assert_eq!(searched(&rt, |_| true), 0, "jumped, did not search");
}

/// The host reports Cmd as `cmd` and `logo` on macOS and Ctrl as `cmd` and `ctrl` elsewhere.
#[test]
fn the_menu_opens_with_the_modifiers_the_host_reports() {
    let mut rt = demo_runtime_keys();
    let host = Mods {
        logo: cfg!(target_os = "macos"),
        ctrl: cfg!(not(target_os = "macos")),
        ..Mods::CMD
    };
    press(&mut rt, Key::Command('k'), host);
    assert!(has_key(&rt, "search-menu"));
}

#[test]
fn click_type_enter_searches() {
    let mut rt = demo_runtime_keys();
    rt.click("search-box");
    rt.frame(FRAME);
    assert!(has_key(&rt, "search-menu"));
    type_text(&mut rt, "engi");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(searched(&rt, |q| q == "engi"), 1);
    assert_ne!(
        rt.state.view_state().selected.as_deref(),
        Some("CDEMOENG"),
        "searched, did not jump"
    );
}

#[test]
fn the_row_for_this_conversation_scopes_the_search() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    type_text(&mut rt, "launch");
    assert!(has_key(&rt, "sm-show"));
    assert!(has_key(&rt, "sm-show-scoped"));
    // The arrows move the one selection.
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Up, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        searched(&rt, |q| q.starts_with("in:") && q.ends_with("launch")),
        1
    );
}

#[test]
fn from_completes_into_the_field() {
    let mut rt = demo_runtime_keys();
    rt.click("search-box");
    type_text(&mut rt, "from:");
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    let text = rt.state.search_text().to_string();
    assert!(text.starts_with("from:@"), "{text}");
    assert!(
        has_key(&rt, "search-menu"),
        "the menu stays for the next word"
    );
    assert_eq!(searched(&rt, |_| true), 0);
}

#[test]
fn empty_field_runs_a_recent_search() {
    let mut rt = demo_runtime_keys();
    rt.click("search-box");
    type_text(&mut rt, "launch");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the search to be remembered", |s| {
        s.view_state().searches.first().map(String::as_str) == Some("launch")
    });
    cmd_k(&mut rt);
    assert!(has_key(&rt, "sm-recent-search-launch"));
    // Cmd+K preselects a conversation; the recent search is the first row.
    press(&mut rt, Key::Escape, Mods::NONE);
    rt.click("search-box");
    rt.frame(FRAME);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(searched(&rt, |q| q == "launch"), 2);
}

#[test]
fn escape_and_cmd_k_give_the_focus_back() {
    let mut rt = demo_runtime_keys();
    for close in [Key::Escape, Key::Command('k')] {
        cmd_k(&mut rt);
        assert_eq!(focused_key(&rt).as_deref(), Some("search-field"));
        let mods = if close == Key::Escape {
            Mods::NONE
        } else {
            Mods::CMD
        };
        press(&mut rt, close, mods);
        settle(&mut rt);
        assert!(!has_key(&rt, "search-menu"));
        assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    }
}

#[test]
fn a_still_mouse_does_not_change_the_selection() {
    let mut rt = demo_runtime_keys();
    rt.click("search-box");
    type_text(&mut rt, "gr");
    settle(&mut rt);
    let mut convs: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("sm-conv-")))
        .map(|e| e.rect)
        .collect();
    convs.sort_by(|a, b| a[1].total_cmp(&b[1]));
    let at = convs[2];
    let y = at[1] + at[3] / 2.0;
    // A moving pointer chooses the row under it.
    rt.pointer_move(at[0] + 100.0, y);
    rt.frame(FRAME);
    settle(&mut rt);
    let chosen = chips(&rt);
    assert_eq!(chosen.len(), 1);
    assert!(chosen[0][1] > at[1] && chosen[0][1] < at[1] + at[3]);
    // The results change under the still pointer: the start selection comes back and stays.
    type_text(&mut rt, "e");
    settle(&mut rt);
    let after = chips(&rt);
    assert_eq!(after.len(), 1);
    assert!(
        after[0][1] > y || after[0][1] + after[0][3] < y,
        "the still pointer at {y} took the selection: {after:?}"
    );
}

/// Rows, headings and dividers drawn at once, whatever they fade at.
fn drawn(rt: &Runtime<State>) -> Vec<(String, [f32; 4])> {
    const PARTS: [&str; 6] = [
        "sm-conv-",
        "sm-show",
        "sm-recent-",
        "sm-hint-",
        "sm-head-",
        "sm-div-",
    ];
    rt.elements()
        .into_iter()
        .filter(|e| e.opacity > 0.02)
        .filter_map(|e| {
            let k = e.key?;
            PARTS
                .iter()
                .any(|p| k.starts_with(p))
                .then_some((k, e.rect))
        })
        .collect()
}

fn assert_apart(rt: &Runtime<State>, when: &str) {
    let all = drawn(rt);
    for (i, (ka, a)) in all.iter().enumerate() {
        for (kb, b) in &all[i + 1..] {
            let y = a[1].max(b[1]) < (a[1] + a[3]).min(b[1] + b[3]) - 0.5;
            let x = a[0].max(b[0]) < (a[0] + a[2]).min(b[0] + b[2]) - 0.5;
            assert!(!(x && y), "{when}: {ka} {a:?} overlaps {kb} {b:?}");
        }
    }
}

#[test]
fn rows_never_overlap_while_results_change() {
    let mut rt = demo_runtime_keys();
    rt.click("search-box");
    type_text(&mut rt, "g");
    for key in ["r", "e", "x", "<", "<", "<", "<", "e"] {
        if key == "<" {
            press(&mut rt, Key::Backspace, Mods::NONE);
        } else {
            type_text(&mut rt, key);
        }
        // Typed fast: a new letter every few frames.
        for f in 0..4 {
            assert_apart(&rt, &format!("after {key:?}, frame {f}"));
            step(&mut rt, FRAME);
        }
    }
    for f in 0..30 {
        assert_apart(&rt, &format!("settling, frame {f}"));
        step(&mut rt, FRAME);
    }
}

/// A runtime with the macOS window buttons drawn over the title bar.
fn with_window_buttons() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.set_titlebar_inset(67.0);
    step(&mut rt, FRAME);
    rt
}

#[test]
fn opening_takes_the_field_down_once_and_typing_does_not_move_it() {
    let mut rt = with_window_buttons();
    let rest = rect(&rt, "search-box");
    cmd_k(&mut rt);
    let mut last = rest;
    for f in 0..30 {
        step(&mut rt, FRAME);
        // Down and wider all the way: no overshoot and no step back.
        let now = rect(&rt, "search-box");
        assert!(
            now[1] >= last[1] && now[2] >= last[2],
            "frame {f}: {last:?} to {now:?}"
        );
        last = now;
    }
    // Under the title bar, clear of the window buttons.
    assert_eq!(last[1], rect(&rt, "title-bar")[3], "{last:?}");
    let field = rect(&rt, "search-field");
    // Nor does typing, which changes the panel's height under it.
    type_text(&mut rt, "gr");
    for f in 0..30 {
        // Its width gives way to "Clear".
        assert_eq!(
            rect(&rt, "search-field")[..2],
            field[..2],
            "typing, frame {f}"
        );
        step(&mut rt, FRAME);
    }
}

/// The empty menu lists more modifiers than it has height for: it ends halfway through the
/// fifth, so that more show to follow, and the rest is reached by keys and by pointer.
#[test]
fn the_empty_menu_scrolls_to_the_other_modifiers() {
    let mut rt = small_runtime((1200.0, 800.0), 100);
    cmd_k(&mut rt);
    settle(&mut rt);
    let bottom = |r: [f32; 4]| r[1] + r[3];
    let (list, usual) = (rect(&rt, "sm-list"), rect(&rt, "sm-hint-has:"));
    let shown = bottom(list) - usual[1];
    assert!((shown - usual[3] / 2.0).abs() < 0.5, "{shown} of the fifth");
    let seen = |rt: &Runtime<State>| {
        let last = info(rt, "sm-hint-during:").expect("the last modifier");
        last.visible[3] > last.rect[3] - 0.5
    };
    assert!(!seen(&rt));
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert!(seen(&rt), "Up wraps to the last row");

    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    cmd_k(&mut rt);
    settle(&mut rt);
    assert!(!seen(&rt), "it opens at the top again");
    rt.wheel(usual[0] + 20.0, usual[1], -600.0);
    settle(&mut rt);
    assert!(seen(&rt), "the wheel reaches it");
    rt.click("sm-hint-during:");
    settle(&mut rt);
    assert!(!has_key(&rt, "sm-hint-has:"), "completed");
}

fn small_runtime(size: (f32, f32), zoom: u16) -> Runtime<State> {
    let mut rt = Runtime::new(support::demo_state(), ui::view, size, Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(FRAME);
    while rt.state.zoom_percent() < zoom {
        press(&mut rt, Key::Command('='), Mods::CMD);
    }
    rt
}

#[test]
fn the_menu_fits_a_small_window_and_zoom_and_scrolls() {
    for zoom in [100, 200] {
        let mut rt = small_runtime((732.0, 540.0), zoom);
        cmd_k(&mut rt);
        settle(&mut rt);
        let panel = rect(&rt, "search-menu");
        // The window's size in points at this zoom.
        let scale = f32::from(zoom) / 100.0;
        let (w, h) = (732.0 / scale, 540.0 / scale);
        assert!(
            panel[0] >= 0.0 && panel[0] + panel[2] <= w + 0.5,
            "{zoom}%: {panel:?}"
        );
        assert!(panel[1] + panel[3] <= h + 0.5, "{zoom}%: {panel:?} in {h}");
        // Down to the last row keeps the selected one in view inside the list.
        let rows = rt.elements().iter().filter(|e| e.role == "option").count();
        for _ in 0..rows {
            press(&mut rt, Key::Down, Mods::NONE);
            settle(&mut rt);
        }
        let list = rect(&rt, "sm-list");
        let chip = chips(&rt);
        assert_eq!(chip.len(), 1, "{zoom}%");
        assert!(
            chip[0][1] >= list[1] - 0.5 && chip[0][1] + chip[0][3] <= panel[1] + panel[3],
            "{zoom}%: the selected row is out of view: {chip:?} in {panel:?}"
        );
    }
}

/// The measurements of `docs/reference/slack-ui.md` "Search menu", pt at 100% zoom.
#[test]
fn menu_matches_slack() {
    let near = |what: &str, got: f32, want: f32, tol: f32| {
        assert!(
            (got - want).abs() <= tol,
            "{what}: {got} pt, reference {want} pt (+-{tol})"
        );
    };
    let mut rt = with_window_buttons();
    rt.click("search-box");
    type_text(&mut rt, "gr");
    settle(&mut rt);
    let panel = rect(&rt, "search-box");
    near("panel width", panel[2], 668.0, 0.8);
    near("panel centred", panel[0] + panel[2] / 2.0 - 600.0, 0.0, 0.8);
    let mut convs: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("sm-conv-")))
        .map(|e| e.rect)
        .collect();
    convs.sort_by(|a, b| a[1].total_cmp(&b[1]));
    assert!(convs.len() >= 3, "rows: {}", convs.len());
    for w in convs.windows(2) {
        near("row pitch", w[1][1] - w[0][1], 40.0, 0.8);
    }
    let lead = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("sm-lead-conv-"))
        })
        .unwrap()
        .rect;
    near("icon cell", lead[2], 24.0, 0.8);
    near("icon cell left", lead[0] - panel[0], 17.0, 0.8);
    let scoped = rect(&rt, "sm-show-scoped");
    near(
        "divider gap",
        convs[0][1] - (scoped[1] + scoped[3]),
        16.4,
        0.8,
    );
    let list = rect(&rt, "sm-list");
    near("panel top", panel[1], 40.0, 0.8);
    near("field row", list[1] - panel[1], 53.0, 1.3);
}

/// A label takes the row's free space up to the Enter chip: nothing else shares it, so a long
/// one is not cut short while space is left.
#[test]
fn a_long_label_reaches_the_enter_chip() {
    let mut rt = demo_runtime_keys();
    rt.click("search-box");
    type_text(
        &mut rt,
        "the launch announcement plan for the quarterly review of everything we shipped so far",
    );
    settle(&mut rt);
    let chip = chips(&rt);
    assert_eq!(chip.len(), 1);
    let label = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.text
                .as_deref()
                .is_some_and(|t| t.starts_with("Show results for: the launch"))
        })
        .expect("the first row's label")
        .rect;
    // The row's gap and at most a glyph that did not fit; a spacer would leave hundreds.
    let gap = chip[0][0] - (label[0] + label[2]);
    assert!(
        (0.0..=26.0).contains(&gap),
        "{gap} pt between the label and the chip: {label:?} {chip:?}"
    );
}

/// The system draws the window buttons, so they end at the same y at any zoom: the panel stays
/// under them where the title bar's edge would not.
#[test]
fn the_panel_clears_the_window_buttons_at_half_zoom() {
    let mut rt = with_window_buttons();
    while rt.state.zoom_percent() > 50 {
        press(&mut rt, Key::Command('-'), Mods::CMD);
    }
    cmd_k(&mut rt);
    settle(&mut rt);
    let top = rect(&rt, "search-box")[1] * 0.5;
    assert!(top >= 23.0, "{top} pt from the window's top");
}

/// The second click of a double click on the bar lands where the bar was, on the title bar once
/// the panel has dropped below it: it neither closes the menu nor zooms the window.
#[test]
fn a_double_click_on_the_bar_keeps_the_menu() {
    for wait_frames in [3, 15] {
        let mut rt = with_window_buttons();
        let [x, y, w, h] = rect(&rt, "search-box");
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        let click = |rt: &mut Runtime<State>| {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            step(rt, FRAME);
        };
        click(&mut rt);
        for _ in 1..wait_frames {
            step(&mut rt, FRAME);
        }
        click(&mut rt);
        assert_eq!(rt.take_titlebar_action(), None, "frame {wait_frames}");
        settle(&mut rt);
        assert!(has_key(&rt, "search-menu"), "frame {wait_frames}");
        assert_eq!(focused_key(&rt).as_deref(), Some("search-field"));
    }
}

/// A press on the title bar beside the resting bar's place still ends the menu.
#[test]
fn a_press_on_the_title_bar_beside_the_bar_closes_the_menu() {
    let mut rt = with_window_buttons();
    let [x, y, w, h] = rect(&rt, "search-box");
    rt.click("search-box");
    settle(&mut rt);
    rt.pointer_down(x + w + 30.0, y + h / 2.0);
    rt.pointer_up(x + w + 30.0, y + h / 2.0);
    settle(&mut rt);
    assert!(!has_key(&rt, "search-menu"));
}

/// The query of an open results page stays in the resting bar: a click in it puts the caret
/// there, and the panel still grows from the bar.
#[test]
fn a_click_in_the_resting_query_puts_the_caret_there() {
    let mut rt = with_window_buttons();
    rt.click("search-box");
    type_text(&mut rt, "launch");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the results", |s| s.view_state().search.is_some());
    let rest = rect(&rt, "search-box");
    let [x, y, _, h] = rect(&rt, "search-field");
    rt.pointer_down(x + 0.5, y + h / 2.0);
    rt.pointer_up(x + 0.5, y + h / 2.0);
    step(&mut rt, FRAME);
    step(&mut rt, FRAME);
    let early = rect(&rt, "search-box")[2];
    settle(&mut rt);
    let open = rect(&rt, "search-box")[2];
    assert!(
        rest[2] < early && early < open,
        "grows: {} {early} {open}",
        rest[2]
    );
    type_text(&mut rt, "x");
    assert_eq!(rt.state.search_text(), "xlaunch");
}

/// A drag in the resting query selects it: no menu opens under the pointer and the text stays
/// where it is. Typing then replaces what is selected, in the menu.
#[test]
fn a_drag_in_the_resting_query_selects_it() {
    let mut rt = with_window_buttons();
    rt.click("search-box");
    type_text(&mut rt, "launch");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the results", |s| s.view_state().search.is_some());
    let field = rect(&rt, "search-field");
    let [x, y, w, h] = field;
    let y = y + h / 2.0;
    rt.pointer_move(x + 0.5, y);
    rt.pointer_down(x + 0.5, y);
    step(&mut rt, FRAME);
    assert!(!has_key(&rt, "search-menu"), "opened on the press");
    for to in [x + 20.0, x + w - 1.0] {
        rt.pointer_move(to, y);
        step(&mut rt, FRAME);
        assert_eq!(rect(&rt, "search-field"), field);
        assert!(!has_key(&rt, "search-menu"), "opened under the drag");
    }
    rt.pointer_up(x + w - 1.0, y);
    settle(&mut rt);
    assert!(!has_key(&rt, "search-menu"), "opened on the release");
    type_text(&mut rt, "x");
    settle(&mut rt);
    assert_eq!(rt.state.search_text(), "x");
    assert!(has_key(&rt, "search-menu"));
}

#[test]
fn is_completes_by_keys_like_from() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    type_text(&mut rt, "is:");
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.search_text(), "is:saved ");
    assert_eq!(searched(&rt, |_| true), 0);
}

#[test]
fn enter_searches_a_hand_typed_date_as_it_is() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    type_text(&mut rt, "on:2026-1");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(searched(&rt, |q| q == "on:2026-1"), 1);
}
