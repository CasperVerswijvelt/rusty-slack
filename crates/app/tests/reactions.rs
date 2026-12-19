//! Reaction pills, the emoji picker and the composer's emoji button. Headless, on demo data with
//! reactions put on the last two rows.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{
    Command, CustomEmoji, DemoWorkspace, EmojiRef, ReactionRow, Source, search_emoji,
};
use std::sync::Arc;

struct Rows {
    /// Has an own and a custom reaction.
    reacted: String,
    /// Has none.
    plain: String,
}

fn demo_runtime() -> (Runtime<State>, Rows) {
    let mut state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    state.record_commands();
    let mut rows = None;
    state.edit_view(|v| {
        let n = v.messages.len();
        let reacted = Arc::make_mut(&mut v.messages[n - 1]);
        reacted.reactions = vec![
            ReactionRow {
                emoji: EmojiRef {
                    name: "+1".into(),
                    unicode: Some("\u{1f44d}".into()),
                    custom: None,
                },
                count: 2,
                mine: true,
            },
            ReactionRow {
                emoji: EmojiRef {
                    name: "party_parrot".into(),
                    unicode: None,
                    custom: None,
                },
                count: 1,
                mine: false,
            },
        ];
        let reacted = reacted.ts.clone();
        let plain = Arc::make_mut(&mut v.messages[n - 2]);
        plain.reactions.clear();
        rows = Some(Rows {
            reacted,
            plain: plain.ts.clone(),
        });
    });
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    (rt, rows.unwrap())
}

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(0.05);
    }
}

fn info(rt: &Runtime<State>, k: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(k) && !e.exiting)
}

fn has_text(rt: &Runtime<State>, t: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.text.as_deref() == Some(t) && !e.exiting)
}

fn focused_key(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

fn hover(rt: &mut Runtime<State>, k: &str) {
    let r = info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
}

fn channel(rt: &Runtime<State>) -> String {
    rt.state.view_state().selected.clone().unwrap()
}

fn open_picker_from_toolbar(rt: &mut Runtime<State>, ts: &str) {
    hover(rt, ts);
    rt.click(&format!("react-{ts}"));
    settle(rt);
}

#[test]
fn clicking_reaction_toggles_own() {
    let (mut rt, rows) = demo_runtime();
    // The pills: emoji and count, a custom emoji as text, an add pill at the end.
    assert!(has_text(&rt, "\u{1f44d}") && has_text(&rt, ":party_parrot:"));
    assert!(info(&rt, &format!("add-reaction-{}", rows.reacted)).is_some());
    assert!(info(&rt, &format!("add-reaction-{}", rows.plain)).is_none());

    rt.click(&format!("reaction-{}-+1", rows.reacted));
    rt.click(&format!("reaction-{}-party_parrot", rows.reacted));
    let ch = channel(&rt);
    assert_eq!(
        rt.state.sent_commands(),
        [
            Command::ToggleReaction {
                channel: ch.clone(),
                ts: rows.reacted.clone(),
                name: "+1".into()
            },
            Command::ToggleReaction {
                channel: ch,
                ts: rows.reacted,
                name: "party_parrot".into()
            },
        ]
    );
}

#[test]
fn picker_filters_and_enter_picks_first() {
    let (mut rt, rows) = demo_runtime();
    open_picker_from_toolbar(&mut rt, &rows.plain);
    assert!(rt.state.overlay_open());
    assert_eq!(focused_key(&rt).as_deref(), Some("emoji-search"));

    // The grid has 9 columns.
    let all = search_emoji("", 20, &CustomEmoji::default());
    let rect = |n: &str| info(&rt, &format!("emoji-{n}")).unwrap().rect;
    assert_eq!(rect(&all[0].name)[1], rect(&all[8].name)[1]);
    assert!(rect(&all[9].name)[1] > rect(&all[0].name)[1]);
    assert_eq!(rect(&all[0].name)[0], rect(&all[9].name)[0]);

    // Typing filters; Enter picks the first match and closes.
    key(&mut rt, Key::Text("thumbs".into()), Mods::NONE);
    let found = search_emoji("thumbs", 50, &CustomEmoji::default());
    assert!(found.len() >= 2);
    assert!(info(&rt, &format!("emoji-{}", found[0].name)).is_some());
    assert!(info(&rt, &format!("emoji-{}", all[0].name)).is_none());
    key(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::ToggleReaction {
            channel: channel(&rt),
            ts: rows.plain.clone(),
            name: found[0].name.clone()
        }]
    );
    assert!(!rt.state.overlay_open());
    settle(&mut rt);
    assert!(info(&rt, "emoji-search").is_none());

    // A click picks too, from the add pill of a row with reactions.
    rt.click(&format!("add-reaction-{}", rows.reacted));
    settle(&mut rt);
    rt.click(&format!("emoji-{}", all[3].name));
    assert_eq!(rt.state.sent_commands().len(), 2);
    assert_eq!(
        rt.state.sent_commands()[1],
        Command::ToggleReaction {
            channel: channel(&rt),
            ts: rows.reacted,
            name: all[3].name.clone()
        }
    );
}

#[test]
fn picker_enter_with_blank_query_does_nothing() {
    let (mut rt, rows) = demo_runtime();
    open_picker_from_toolbar(&mut rt, &rows.plain);
    key(&mut rt, Key::Enter, Mods::NONE);
    assert!(rt.state.sent_commands().is_empty());
    assert!(rt.state.overlay_open(), "the picker stays open");
}

#[test]
fn picker_esc_closes() {
    let (mut rt, rows) = demo_runtime();
    open_picker_from_toolbar(&mut rt, &rows.plain);
    assert!(rt.state.overlay_open());
    key(&mut rt, Key::Escape, Mods::NONE);
    assert!(!rt.state.overlay_open());
    settle(&mut rt);
    assert!(info(&rt, "emoji-search").is_none());
    // Esc with the picker open sent nothing, and did not mark the conversation read.
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn composer_emoji_button_inserts_shortcode() {
    let (mut rt, _) = demo_runtime();
    key(&mut rt, Key::Text("hi ".into()), Mods::NONE);
    rt.click("composer-emoji");
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("emoji-search"));
    key(&mut rt, Key::Text("smile".into()), Mods::NONE);
    let first = search_emoji("smile", 1, &CustomEmoji::default())[0]
        .name
        .clone();
    key(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.composer_text(), format!("hi :{first}:"));
    assert!(rt.state.sent_commands().is_empty());
    assert!(!rt.state.overlay_open());
    settle(&mut rt);
    // The composer has the focus back.
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}

#[test]
fn picker_tab_jumps_to_section() {
    let (mut rt, rows) = demo_runtime();
    open_picker_from_toolbar(&mut rt, &rows.plain);
    // The demo has custom emoji: "Custom" is the first section and tab.
    assert!(info(&rt, "emoji-tab-0").is_some() && info(&rt, "emoji-demo-dance").is_some());
    let grid_top = info(&rt, "emoji-grid").expect("grid").rect[1];
    let top =
        |rt: &Runtime<_>, i: usize| info(rt, &format!("emoji-section-{i}")).map(|e| e.rect[1]);
    assert!((top(&rt, 0).unwrap() - grid_top).abs() < 1.0);
    assert!(
        top(&rt, 3).is_none_or(|y| y > grid_top + 100.0),
        "section 3 starts below the fold"
    );
    rt.click("emoji-tab-3");
    settle(&mut rt);
    let y = top(&rt, 3).expect("section 3 is drawn after the jump");
    assert!(
        (y - grid_top).abs() < 1.0,
        "header at {y}, grid top {grid_top}"
    );
}

#[test]
fn picker_footer_shows_hovered_name() {
    let (mut rt, rows) = demo_runtime();
    open_picker_from_toolbar(&mut rt, &rows.plain);
    let footer = |rt: &Runtime<State>| info(rt, "emoji-footer-name").and_then(|e| e.text);
    assert_eq!(footer(&rt), None, "empty until hovered");
    hover(&mut rt, "emoji-demo-ship");
    assert_eq!(footer(&rt).as_deref(), Some(":demo-ship:"));
    hover(&mut rt, "emoji-demo-dance");
    assert_eq!(footer(&rt).as_deref(), Some(":demo-dance:"));
}

#[test]
fn picker_footer_clears_when_row_scrolls_away() {
    let (mut rt, rows) = demo_runtime();
    open_picker_from_toolbar(&mut rt, &rows.plain);
    hover(&mut rt, "emoji-demo-ship");
    let footer = |rt: &Runtime<State>| info(rt, "emoji-footer-name").and_then(|e| e.text);
    assert_eq!(footer(&rt).as_deref(), Some(":demo-ship:"));
    // Scroll so that a section header (no cell) lands under the pointer and the cell's row leaves:
    // no leave event reaches the footer then. The offset of section 2 comes from a first jump.
    let g = info(&rt, "emoji-grid").expect("grid").rect;
    let row_h = info(&rt, "emoji-section-0").expect("header").rect[3];
    rt.click("emoji-tab-2");
    settle(&mut rt);
    let off = g[1] - info(&rt, "emoji-rows").expect("rows").rect[1];
    rt.update(|_, tx| tx.scroll_to_y("emoji-grid", 0.0));
    settle(&mut rt);
    hover(&mut rt, "emoji-demo-ship");
    assert_eq!(footer(&rt).as_deref(), Some(":demo-ship:"));
    rt.update(|_, tx| tx.scroll_to_y("emoji-grid", off - row_h));
    settle(&mut rt);
    assert!(
        info(&rt, "emoji-demo-ship").is_none_or(|e| e.rect[1] + e.rect[3] <= g[1]),
        "its row is above the grid"
    );
    assert_eq!(footer(&rt), None, "the footer let go of it");
}

/// Whether tab `i` is drawn as the active one: filled, unlike an idle tab.
fn tab_active(rt: &Runtime<State>, i: usize) -> bool {
    let fill = |i: usize| {
        format!(
            "{:?}",
            info(rt, &format!("emoji-tab-{i}")).expect("tab").fill
        )
    };
    let idle = fill(if i == 1 { 2 } else { 1 });
    fill(i) != idle
}

#[test]
fn picker_last_tab_stays_active_after_jump() {
    let (mut rt, rows) = demo_runtime();
    open_picker_from_toolbar(&mut rt, &rows.plain);
    let last = (0..)
        .take_while(|i| info(&rt, &format!("emoji-tab-{i}")).is_some())
        .last()
        .unwrap();
    assert!(tab_active(&rt, 0), "the first tab starts active");
    // The last sections are shorter than the grid: the jump clamps at the end of the content.
    // Pointer off the tab so a hover look does not stand in for the active one.
    for tab in (0..=last).rev() {
        rt.click(&format!("emoji-tab-{tab}"));
        settle(&mut rt);
        rt.pointer_move(1.0, 1.0);
        settle(&mut rt);
        assert!(
            tab_active(&rt, tab),
            "tab {tab} stays active after its jump"
        );
    }
}

/// Picker cells built (mounted): the cell buttons, not the tabs.
fn cells_built(rt: &Runtime<State>) -> usize {
    rt.elements()
        .into_iter()
        .filter(|e| {
            e.role == "button"
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("emoji-") && !k.starts_with("emoji-tab"))
        })
        .count()
}

#[test]
fn picker_builds_visible_rows_only() {
    let (mut rt, rows) = demo_runtime();
    open_picker_from_toolbar(&mut rt, &rows.plain);
    let built = cells_built(&rt);
    hover(&mut rt, "emoji-demo-ship");
    let start = std::time::Instant::now();
    for i in 0..20 {
        hover(
            &mut rt,
            if i % 2 == 0 {
                "emoji-demo-dance"
            } else {
                "emoji-demo-ship"
            },
        );
    }
    println!(
        "picker: {built} cells built, hover frame {:?}",
        start.elapsed() / 20
    );
    // 9 columns, about 10 visible rows, plus the overscan: far under the 1,900 of the full set.
    assert!(built > 0 && built < 400, "{built} cells built");
}

#[test]
fn picker_colon_query_shows_sections() {
    let (mut rt, rows) = demo_runtime();
    open_picker_from_toolbar(&mut rt, &rows.plain);
    key(&mut rt, Key::Text(":".into()), Mods::NONE);
    assert!(
        info(&rt, "emoji-section-0").is_some(),
        "sections, not a flat list"
    );
}
