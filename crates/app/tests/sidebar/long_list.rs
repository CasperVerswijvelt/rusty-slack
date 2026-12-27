//! A very long sidebar builds only the rows near what shows, and behaves as with all of them.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, SectionKind, Show};
use std::time::{Duration, Instant};
use support::folds::{FRAME, answered, click_section, rect};
use support::{
    demo_state, focused_key, has_key, info, press, settle, settle_frames, step, wait, wait_synced,
};

const JOINED: usize = 400;
const ROW_H: f32 = 28.125;
const OVER_LIST: (f32, f32) = (150.0, 400.0);

fn large() {
    // SAFETY: nextest runs each test in its own process, and this is before any thread starts.
    unsafe {
        std::env::set_var(
            "RUSTY_SLACK_DEMO_SIZE",
            format!("joined={JOINED},users=300,unread=20,emoji=10"),
        );
    }
}

fn ready() -> Runtime<State> {
    large();
    let mut rt = support::demo_runtime_keys();
    wait_synced(&mut rt);
    rt
}

/// The section with the most rows, and the rows it lists.
fn long(rt: &Runtime<State>) -> (String, Vec<String>) {
    let sections = &rt.state.view_state().sections;
    let sec = sections.iter().max_by_key(|s| s.rows.len()).expect("one");
    let rows = sec.rows.iter().filter(|r| !r.out_of_sight);
    (sec.id.clone(), rows.map(|r| r.id.clone()).collect())
}

/// Every row of `section`, also those a filter hides.
fn long_all(rt: &Runtime<State>, section: &str) -> (String, Vec<String>) {
    let sections = &rt.state.view_state().sections;
    let sec = sections.iter().find(|s| s.id == section).expect("there");
    (
        sec.id.clone(),
        sec.rows.iter().map(|r| r.id.clone()).collect(),
    )
}

fn name_of(rt: &Runtime<State>, section: &str, row: &str) -> String {
    let sections = &rt.state.view_state().sections;
    let sec = sections.iter().find(|s| s.id == section).expect("there");
    let row = sec.rows.iter().find(|r| r.id == row).expect("a row");
    row.name.to_lowercase()
}

/// The built rows as `(key, top)`, in order.
fn built(rt: &Runtime<State>) -> Vec<(String, f32)> {
    let all = rt.elements().into_iter();
    all.filter(|e| e.path.contains("/sidebar-rows/") && !e.exiting && e.role == "button")
        .filter_map(|e| Some((e.key?, e.rect[1])))
        .collect()
}

/// The list's viewport, top and bottom.
fn view(rt: &Runtime<State>) -> (f32, f32) {
    let r = rect(rt, "sidebar-rows");
    (r[1], r[1] + r[3])
}

/// Every stretch of the viewport has a built row or header, none more than a header gap apart.
fn assert_filled(rt: &Runtime<State>) {
    let (top, bottom) = view(rt);
    let mut ys: Vec<f32> = built(rt).into_iter().map(|(_, y)| y).collect();
    ys.sort_by(f32::total_cmp);
    let mut reached = top;
    for y in ys.into_iter().filter(|y| *y + ROW_H > top) {
        if reached >= bottom - ROW_H {
            return;
        }
        assert!(y <= reached + 2.0 * ROW_H, "blank from {reached} to {y}");
        reached = reached.max(y + ROW_H);
    }
    assert!(
        reached >= bottom - ROW_H,
        "blank from {reached} to {bottom}"
    );
}

fn wheel(rt: &mut Runtime<State>, dy: f32) {
    rt.wheel(OVER_LIST.0, OVER_LIST.1, dy);
    step(rt, FRAME);
}

/// Scrolls `by` points down, in steps a hand could make.
fn scroll(rt: &mut Runtime<State>, by: f32) {
    let step = 300.0_f32.copysign(by);
    for _ in 0..(by / step).round() as usize {
        wheel(rt, -step);
    }
    settle(rt);
}

#[test]
fn only_rows_near_the_viewport_are_built_at_the_place_they_would_have() {
    let mut rt = ready();
    let (_, rows) = long(&rt);
    assert!(rows.len() > 200, "{}", rows.len());
    assert!(built(&rt).len() < 120, "{}", built(&rt).len());
    assert_filled(&rt);
    // A row's distance from the first row of its section does not change with what is built.
    let at = |rt: &Runtime<State>, key: &str| rect(rt, key)[1];
    scroll(&mut rt, 3000.0);
    assert!(built(&rt).len() < 120, "{}", built(&rt).len());
    assert_filled(&rt);
    let (first, seen) = (rows[0].clone(), rows[110].clone());
    let apart = at(&rt, &seen) - at(&rt, &first);
    assert!((apart - 110.0 * ROW_H).abs() < 1.5, "{apart}");
    // The wheel also goes the whole way, and back.
    scroll(&mut rt, 30000.0);
    assert_filled(&rt);
    assert!(has_key(&rt, rows.last().unwrap()));
    scroll(&mut rt, -30000.0);
    assert_filled(&rt);
    assert!(has_key(&rt, &rows[0]));
}

#[test]
fn a_taller_window_builds_more_and_the_first_frame_is_whole() {
    large();
    let state = demo_state();
    state.settle_cores(Duration::from_secs(60));
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert_filled(&rt);
    wait_synced(&mut rt);
    let short = built(&rt).len();
    rt.set_viewport((1200.0, 1600.0), 1.0);
    settle(&mut rt);
    assert_filled(&rt);
    assert!(built(&rt).len() > short, "{} {short}", built(&rt).len());
}

#[test]
fn coming_back_from_a_side_list_shows_rows_where_the_list_stands() {
    let mut rt = ready();
    scroll(&mut rt, 6000.0);
    // Not `settle`: the long DM list asks for pictures for longer than it allows.
    for (tile, side) in [("rail-tile-DMs", true), ("rail-tile-Home", false)] {
        rt.click(tile);
        rt.state.settle_cores(Duration::from_secs(20));
        rt.update(|s, tx| s.take_news(tx));
        settle_frames(&mut rt);
        assert_eq!(rt.state.view_state().side.is_some(), side);
    }
    assert_filled(&rt);
}

#[test]
fn a_view_change_above_leaves_the_scroll_where_it_was() {
    let mut rt = ready();
    scroll(&mut rt, 3000.0);
    let (_, rows) = long(&rt);
    let seen = built(&rt)
        .into_iter()
        .find(|(k, y)| rows.contains(k) && *y > view(&rt).0 + 100.0)
        .expect("a row in sight");
    let above = rows.iter().position(|r| *r == seen.0).unwrap() / 2;
    let channel = rows[above].clone();
    rt.state.send(Command::MarkRead { channel });
    for _ in 0..3 {
        rt.state.demo_tick();
        settle(&mut rt);
    }
    assert!((rect(&rt, &seen.0)[1] - seen.1).abs() < 0.5);
}

#[test]
fn arrows_home_and_end_walk_every_row() {
    let mut rt = ready();
    let (_, rows) = long(&rt);
    let shown: usize = (rt.state.view_state().sections.iter())
        .filter(|s| !s.collapsed)
        .map(|s| s.rows.iter().filter(|r| !r.out_of_sight).count())
        .sum();
    rt.update(|_, tx| tx.focus(rows[0].clone(), true));
    settle(&mut rt);
    press(&mut rt, Key::Home, Mods::NONE);
    let home = focused_key(&rt).expect("an item");
    assert!(home.starts_with("top-"), "{home}");
    let mut seen = vec![home];
    loop {
        press(&mut rt, Key::Down, Mods::NONE);
        step(&mut rt, FRAME);
        let at = focused_key(&rt).expect("an item");
        if seen.last() == Some(&at) {
            break;
        }
        seen.push(at);
    }
    let walked = seen.iter().filter(|k| rows.contains(k)).count();
    assert_eq!(walked, rows.len());
    let conversations = seen
        .iter()
        .filter(|k| !k.starts_with("top-") && !k.starts_with("section-header-"))
        .filter(|k| *k != "add-channels")
        .count();
    assert_eq!(conversations, shown);
    press(&mut rt, Key::Home, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_ref(), seen.first());
    press(&mut rt, Key::End, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_ref(), seen.last());
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_ref(), seen.get(seen.len() - 2));
}

#[test]
fn a_focused_row_scrolled_far_out_keeps_the_focus_and_the_arrows_go_on_from_it() {
    let mut rt = ready();
    let (_, rows) = long(&rt);
    rt.update(|_, tx| tx.focus(rows[2].clone(), true));
    settle(&mut rt);
    scroll(&mut rt, 6000.0);
    assert_eq!(focused_key(&rt), Some(rows[2].clone()));
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(rows[3].clone()));
    let (top, bottom) = view(&rt);
    let y = rect(&rt, &rows[3])[1];
    assert!(y >= top && y < bottom, "brought into view: {y}");
}

#[test]
fn the_open_conversation_is_always_there_to_come_to() {
    let mut rt = ready();
    let (_, rows) = long(&rt);
    let far = rows[rows.len() - 20].clone();
    rt.state.send(Command::OpenChannel(far.clone()));
    wait(&mut rt, "it opens", |s| {
        s.view_state().selected.as_ref() == Some(&far)
    });
    assert!(has_key(&rt, &far), "built though out of sight");
    rt.update(|_, tx| tx.focus("sidebar-compose", true));
    press(&mut rt, Key::Tab, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(far.clone()));
    let (top, bottom) = view(&rt);
    let y = rect(&rt, &far)[1];
    assert!(y >= top && y < bottom, "revealed: {y}");
}

#[test]
fn a_typed_name_jumps_to_a_row_that_is_not_built() {
    let mut rt = ready();
    let (section, rows) = long(&rt);
    // A far row, and as much of its name as no earlier item starts with.
    let far = rows[rows.len() - 30].clone();
    let typed = name_of(&rt, &section, &far);
    assert!(!has_key(&rt, &far));
    rt.update(|_, tx| tx.focus(rows[0].clone(), true));
    settle(&mut rt);
    for c in typed.chars().filter(|c| *c != ' ') {
        press(&mut rt, Key::Text(c.to_string()), Mods::NONE);
    }
    settle(&mut rt);
    let at = focused_key(&rt).expect("a row");
    assert!(
        name_of(&rt, &section, &at).starts_with(&typed),
        "{at} {typed}"
    );
    assert_eq!(rt.state.composer_text(), "", "the box hears nothing");
}

#[test]
fn a_built_row_says_its_place_in_its_section() {
    let mut rt = ready();
    scroll(&mut rt, 3000.0);
    let (_, rows) = long(&rt);
    let tree = rt.accessibility_tree().nodes;
    let row = built(&rt)
        .into_iter()
        .map(|(k, _)| k)
        .find(|k| rows.iter().position(|r| r == k).is_some_and(|i| i > 50))
        .expect("a row far down");
    let at = rows.iter().position(|r| *r == row).unwrap();
    let label = info(&rt, &row).and_then(|e| e.label).expect("a name");
    let node = (tree.iter())
        .find(|(_, n)| n.label() == Some(label.as_str()))
        .expect("its node");
    assert_eq!(node.1.position_in_set(), Some(at));
    // The group the rows lie in says how many there are.
    let sizes: Vec<_> = tree.iter().filter_map(|(_, n)| n.size_of_set()).collect();
    assert!(sizes.contains(&rows.len()), "{sizes:?}");
}

#[test]
fn a_long_section_folds_and_unfolds_its_rows_in_sight() {
    let mut rt = ready();
    let (section, rows) = long(&rt);
    let header = format!("section-header-{section}");
    let fold = format!("fold-row-{section}-{}", rows[1]);
    let height = |rt: &Runtime<State>| info(rt, &fold).map_or(0.0, |e| e.rect[3]);
    for shut in [true, false] {
        rt.click(&header);
        rt.state.settle_cores(Duration::from_secs(20));
        rt.update(|s, tx| s.take_news(tx));
        let mut between = false;
        for _ in 0..30 {
            step(&mut rt, FRAME);
            between |= height(&rt) > 1.0 && height(&rt) < ROW_H - 1.0;
        }
        assert!(between, "the rows ease, shut: {shut}");
        settle(&mut rt);
        assert_filled(&rt);
        assert_eq!(height(&rt) > 1.0, !shut);
    }
}

#[test]
fn a_drag_autoscrolls_past_the_built_rows() {
    let mut rt = ready();
    let (section, rows) = long(&rt);
    let kind = (rt.state.view_state().sections.iter())
        .find(|s| s.id == section)
        .map(|s| s.kind);
    assert_eq!(kind, Some(SectionKind::Channels));
    let from = rect(&rt, &rows[0]);
    let from = (from[0] + 60.0, from[1] + from[3] / 2.0);
    let (_, bottom) = view(&rt);
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    rt.pointer_move(from.0 + 6.0, from.1 + 6.0);
    rt.frame(FRAME);
    let edge = (from.0, bottom - 4.0);
    rt.pointer_move(edge.0, edge.1);
    for _ in 0..600 {
        step(&mut rt, FRAME);
    }
    assert!(!has_key(&rt, &rows[30]), "scrolled far past the start");
    assert!(has_key(&rt, &rows[0]), "the dragged row stays");
    assert_filled(&rt);
    rt.pointer_up(edge.0, edge.1);
    settle(&mut rt);
}

/// The header of the section after `section`.
fn next_header(rt: &Runtime<State>, section: &str) -> String {
    let sections = &rt.state.view_state().sections;
    let at = sections
        .iter()
        .position(|s| s.id == section)
        .expect("there");
    format!("section-header-{}", sections[at + 1].id)
}

/// The rows of `section` with any height in sight above `next`, in order.
fn showing(rt: &Runtime<State>, section: &str, rows: &[String], next: &str) -> Vec<String> {
    let end = view(rt).1.min(rect(rt, next)[1]) - 0.5;
    let open =
        |k: &str| info(rt, &format!("fold-row-{section}-{k}")).is_some_and(|e| e.rect[3] > 0.5);
    (built(rt).into_iter())
        .filter(|(k, y)| *y < end && rows.contains(k) && open(k))
        .map(|(k, _)| k)
        .collect()
}

/// From the frame the rows come in, unturned, to half way: the first rows open beneath the
/// header, `already` there until then, and the next section glides.
fn assert_opens(rt: &mut Runtime<State>, section: &str, y0: f32, already: &[String]) {
    let (_, rows) = long(rt);
    let next = next_header(rt, section);
    let first = rect(rt, &next)[1];
    assert!((first - y0).abs() < 1.0, "nothing moved yet: {y0} {first}");
    assert_eq!(showing(rt, section, &rows, &next), already);
    let mut y = first;
    for _ in 0..30 {
        step(rt, FRAME);
        y = rect(rt, &next)[1];
        if y > y0 + 4.0 * ROW_H {
            break;
        }
    }
    let shown = showing(rt, section, &rows, &next);
    // The ones there before keep their places; what comes in are the first rows, in order.
    let new: Vec<_> = shown.iter().filter(|r| !already.contains(r)).collect();
    let first: Vec<_> = rows
        .iter()
        .filter(|r| !already.contains(r))
        .take(new.len())
        .collect();
    assert!(new.len() > 3, "{shown:?}");
    assert_eq!(new, first);
    settle(rt);
    let whole = rows.len() as f32 * ROW_H;
    assert!(!has_key(rt, &next) || rect(rt, &next)[1] > y + ROW_H);
    let header = rect(rt, &format!("section-header-{section}"));
    assert!(header[1] + whole > view(rt).1, "longer than the list");
}

#[test]
fn opening_a_long_section_shows_its_first_rows_and_the_next_section_glides() {
    let mut rt = ready();
    let (section, rows) = long(&rt);
    let next = next_header(&rt, &section);
    click_section(&mut rt, &section);
    settle(&mut rt);
    let y0 = rect(&rt, &next)[1];
    let already = showing(&rt, &section, &rows, &next);
    click_section(&mut rt, &section);
    assert_opens(&mut rt, &section, y0, &already);
}

/// Clicks the long section, `first` time and again 150 ms into the fold. The next header goes on
/// from where it is.
fn assert_turns_back(rt: &mut Runtime<State>, section: &str, first: &str) {
    let next = next_header(rt, section);
    let y = |rt: &Runtime<State>| rect(rt, &next)[1];
    click_section(rt, section);
    for _ in 0..8 {
        step(rt, FRAME);
    }
    let last = y(rt);
    step(rt, FRAME);
    let before = y(rt);
    click_section(rt, section);
    let after = y(rt);
    assert!((after - before).abs() < 1.0, "{first}: {before} {after}");
    // The frame it turns in continues from there too: no further than the one before the click.
    step(rt, FRAME);
    let turned = y(rt);
    let most = (before - last).abs() + ROW_H;
    assert!(
        (turned - before).abs() < most,
        "{first}: {last} {before} {turned}"
    );
}

#[test]
fn a_second_click_turns_a_long_section_back_from_where_it_is() {
    let mut rt = ready();
    let (section, _) = long(&rt);
    let next = next_header(&rt, &section);
    assert_turns_back(&mut rt, &section, "shutting");
    settle(&mut rt);
    click_section(&mut rt, &section);
    settle(&mut rt);
    let shut = rect(&rt, &next)[1];
    assert_turns_back(&mut rt, &section, "opening");
    settle(&mut rt);
    assert!((rect(&rt, &next)[1] - shut).abs() < 1.0, "shut again");
}

fn filter(rt: &mut Runtime<State>, key: &str, want: Show) {
    rt.click("sidebar-manage");
    settle(rt);
    support::hover(rt, "manage-filter");
    settle(rt);
    rt.click(key);
    rt.frame(FRAME);
    answered(rt, key, |s| s.view_state().show == want);
}

#[test]
fn switching_the_filter_to_all_opens_beneath_the_header() {
    let mut rt = ready();
    let (section, _) = long(&rt);
    let next = next_header(&rt, &section);
    filter(&mut rt, "manage-filter-unreads", Show::Unreads);
    // The pointer away, so nothing is held.
    rt.pointer_move(700.0, 400.0);
    settle(&mut rt);
    let (_, rows) = long_all(&rt, &section);
    let y0 = rect(&rt, &next)[1];
    let already = showing(&rt, &section, &rows, &next);
    assert!(!already.is_empty(), "some unread");
    filter(&mut rt, "manage-filter-all", Show::All);
    assert_opens(&mut rt, &section, y0, &already);
}

#[test]
fn a_jump_draws_its_rows_in_the_first_frame() {
    let mut rt = ready();
    let (_, rows) = long(&rt);
    rt.update(|_, tx| tx.focus(rows[2].clone(), true));
    settle(&mut rt);
    for key in [Key::End, Key::Home, Key::End] {
        press(&mut rt, key.clone(), Mods::NONE);
        assert_filled(&rt);
        step(&mut rt, FRAME);
        assert_filled(&rt);
        settle(&mut rt);
    }
}

#[test]
fn a_typed_jump_draws_its_rows_in_the_first_frame() {
    let mut rt = ready();
    let (section, rows) = long(&rt);
    let far = rows[rows.len() - 30].clone();
    let typed = name_of(&rt, &section, &far);
    rt.update(|_, tx| tx.focus(rows[0].clone(), true));
    settle(&mut rt);
    for c in typed.chars().filter(|c| *c != ' ') {
        press(&mut rt, Key::Text(c.to_string()), Mods::NONE);
        assert_filled(&rt);
        step(&mut rt, FRAME);
        assert_filled(&rt);
    }
    // The row jumped to is in sight.
    let at = focused_key(&rt).expect("a row");
    let (top, bottom) = view(&rt);
    let y = rect(&rt, &at)[1];
    assert!(y >= top - 0.5 && y < bottom, "revealed: {at} {y}");
}

#[test]
fn coming_back_from_a_side_list_draws_its_rows_in_the_first_frame() {
    let mut rt = ready();
    scroll(&mut rt, 6000.0);
    rt.click("rail-tile-DMs");
    rt.frame(FRAME);
    answered(&mut rt, "DMs", |s| s.view_state().side.is_some());
    rt.click("rail-tile-Home");
    let deadline = Instant::now() + Duration::from_secs(20);
    // The first frame with the sidebar back.
    while !has_key(&rt, "sidebar-rows") {
        assert!(Instant::now() < deadline, "core never answered");
        std::thread::sleep(Duration::from_millis(5));
        rt.update(|s, tx| {
            tx.instant();
            s.wake_refresh(tx, false)
        });
        rt.frame(0.0);
    }
    assert_filled(&rt);
}

#[test]
fn a_typed_miss_keeps_the_focus_where_the_match_put_it() {
    let mut rt = ready();
    let (section, rows) = long(&rt);
    let text = |c: &str| Key::Text(c.to_string());
    rt.update(|_, tx| tx.focus(rows[0].clone(), true));
    settle(&mut rt);
    // A first key that nothing starts with.
    press(&mut rt, text("§"), Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(rows[0].clone()));
    assert_eq!(rt.state.composer_text(), "");
    // After a pause, a match, then a letter that only on its own would match another row.
    for _ in 0..30 {
        step(&mut rt, 0.05);
    }
    let far = rows[rows.len() - 30].clone();
    for c in name_of(&rt, &section, &far).chars().filter(|c| *c != ' ') {
        press(&mut rt, text(&c.to_string()), Mods::NONE);
    }
    // No frames beyond the presses: the letters stay one prefix.
    let at = focused_key(&rt).expect("a row");
    let other = name_of(&rt, &section, &rows[0]);
    press(&mut rt, text(&other[..1]), Mods::NONE);
    assert_eq!(focused_key(&rt), Some(at));
}
