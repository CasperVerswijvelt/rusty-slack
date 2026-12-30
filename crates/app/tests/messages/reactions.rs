//! Reaction pills, the emoji picker and the composer's emoji button. Headless, on demo data with
//! reactions put on the last two rows.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, CustomEmoji, EmojiRef, ReactionRow, search_emoji};
use std::sync::Arc;
use support::{
    channel, demo_state, emoji_doc, focused_key, has_key, has_text, hover, info, launch, press,
    settle,
};

struct Rows {
    /// Has an own and a custom reaction.
    reacted: String,
    /// Has none.
    plain: String,
}

fn demo_runtime() -> (Runtime<State>, Rows) {
    let mut state = demo_state();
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
                who: "ada and you".into(),
                unnamed: false,
            },
            ReactionRow {
                emoji: EmojiRef {
                    name: "party_parrot".into(),
                    unicode: None,
                    custom: None,
                },
                count: 1,
                mine: false,
                who: "1 person".into(),
                unnamed: true,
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
    let rt = launch(state, false);
    (rt, rows.unwrap())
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
fn a_pill_says_who_reacted_on_hover() {
    let (mut rt, rows) = demo_runtime();
    let pill = |n: &str| format!("reaction-{}-{n}", rows.reacted);
    let tip = |rt: &Runtime<State>| {
        has_key(rt, "reaction-tip").then(|| info(rt, "reaction-tip").unwrap().label.unwrap())
    };

    // Passing over it shows and asks nothing.
    hover(&mut rt, &pill("party_parrot"));
    hover(&mut rt, &pill("+1"));
    assert_eq!(tip(&rt), None);
    settle(&mut rt);
    assert_eq!(tip(&rt).as_deref(), Some("ada and you reacted with :+1:"));
    assert!(rt.state.sent_commands().is_empty(), "every name is known");
    let (at, body) = (
        info(&rt, &pill("+1")).unwrap().rect,
        info(&rt, "reaction-tip").unwrap().rect,
    );
    assert!(body[1] + body[3] < at[1], "above the pill");

    // A name core lacks is asked for.
    hover(&mut rt, &pill("party_parrot"));
    settle(&mut rt);
    assert_eq!(
        tip(&rt).as_deref(),
        Some("1 person reacted with :party_parrot:")
    );
    let ask = Command::NameReactors {
        channel: channel(&rt),
        ts: rows.reacted.clone(),
        name: "party_parrot".into(),
    };
    assert_eq!(rt.state.sent_commands(), [ask]);

    // A press hides it, and so does leaving.
    rt.click(&pill("party_parrot"));
    settle(&mut rt);
    assert_eq!(tip(&rt), None);
    // Many names wrap.
    rt.state.edit_view(|v| {
        let m = v.messages.iter_mut().find(|m| m.ts == rows.reacted);
        Arc::make_mut(m.unwrap()).reactions[0].who = "Grace Hopper, ".repeat(10);
    });
    hover(&mut rt, &pill("+1"));
    settle(&mut rt);
    let long = info(&rt, "reaction-tip").unwrap().rect;
    assert!(long[2] <= 200.5 && long[3] > body[3] + 50.0, "{long:?}");
    rt.pointer_move(1.0, 1.0);
    settle(&mut rt);
    assert_eq!(tip(&rt), None);
}

#[test]
fn a_tooltip_without_room_above_goes_below_with_its_arrow() {
    let (mut rt, _) = demo_runtime();
    rt.state.edit_view(|v| {
        // The unread bar covers the list's top, where the pill under test sits.
        v.unread_bar = None;
        let reactions = v.messages.last().unwrap().reactions.clone();
        for m in &mut v.messages {
            let m = Arc::make_mut(m);
            m.reactions = reactions.clone();
            m.reactions[0].who = "Grace Hopper, ".repeat(9);
        }
    });
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    let top = info(&rt, "message-list").unwrap().rect[1];
    let pill = rt
        .elements()
        .into_iter()
        .filter(|e| e.rect[1] > top)
        .filter_map(|e| {
            e.key
                .filter(|k| k.starts_with("reaction-") && k.ends_with("-+1"))
        })
        .min_by(|a, b| {
            let y = |k: &str| info(&rt, k).unwrap().rect[1];
            y(a).total_cmp(&y(b))
        })
        .unwrap();
    hover(&mut rt, &pill);
    settle(&mut rt);
    let rect = |k: &str| info(&rt, k).unwrap().rect;
    let (pill, body, arrow) = (
        rect(&pill),
        rect("reaction-tip"),
        rect("reaction-tip-arrow"),
    );
    let below = pill[1] + pill[3];
    assert!(body[1] > below, "{body:?} {pill:?}");
    assert!(arrow[1] > below && arrow[1] < body[1], "{arrow:?} {body:?}");
}

#[test]
fn a_tooltip_does_not_wait_in_another_workspace() {
    let (mut rt, rows) = demo_runtime();
    rt.state.add_second_demo();
    settle(&mut rt);
    hover(&mut rt, &format!("reaction-{}-+1", rows.reacted));
    settle(&mut rt);
    assert!(has_key(&rt, "reaction-tip"));
    press(&mut rt, Key::Command('2'), Mods::CMD);
    assert_eq!(rt.state.workspace_teams().1, 1);
    settle(&mut rt);
    rt.pointer_move(1.0, 1.0);
    press(&mut rt, Key::Command('1'), Mods::CMD);
    settle(&mut rt);
    assert_eq!(rt.state.workspace_teams().1, 0);
    assert!(!has_key(&rt, "reaction-tip"));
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
    press(&mut rt, Key::Text("thumbs".into()), Mods::NONE);
    let found = search_emoji("thumbs", 50, &CustomEmoji::default());
    assert!(found.len() >= 2);
    assert!(info(&rt, &format!("emoji-{}", found[0].name)).is_some());
    assert!(info(&rt, &format!("emoji-{}", all[0].name)).is_none());
    press(&mut rt, Key::Enter, Mods::NONE);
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
    press(&mut rt, Key::Enter, Mods::NONE);
    assert!(rt.state.sent_commands().is_empty());
    assert!(rt.state.overlay_open(), "the picker stays open");
}

#[test]
fn picker_esc_closes() {
    let (mut rt, rows) = demo_runtime();
    open_picker_from_toolbar(&mut rt, &rows.plain);
    assert!(rt.state.overlay_open());
    press(&mut rt, Key::Escape, Mods::NONE);
    assert!(!rt.state.overlay_open());
    settle(&mut rt);
    assert!(info(&rt, "emoji-search").is_none());
    // Esc with the picker open sent nothing, and did not mark the conversation read.
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn composer_emoji_button_inserts_shortcode() {
    let (mut rt, _) = demo_runtime();
    press(&mut rt, Key::Text("hi ".into()), Mods::NONE);
    rt.click("composer-emoji");
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("emoji-search"));
    press(&mut rt, Key::Text("smile".into()), Mods::NONE);
    let first = search_emoji("smile", 1, &CustomEmoji::default())[0]
        .name
        .clone();
    press(&mut rt, Key::Enter, Mods::NONE);
    // A standard emoji is a pill showing its glyph (D14).
    assert_eq!(rt.state.composer_doc(), emoji_doc("hi ", &first));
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

/// Picker cells built (mounted): the cells, not the tabs.
fn cells_built(rt: &Runtime<State>) -> usize {
    rt.elements()
        .into_iter()
        .filter(|e| {
            e.role == "option"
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
    press(&mut rt, Key::Text(":".into()), Mods::NONE);
    assert!(
        info(&rt, "emoji-section-0").is_some(),
        "sections, not a flat list"
    );
}

/// Picking an emoji you reacted with in another skin tone takes that one back, as the one-click
/// buttons do.
#[test]
fn picking_your_reaction_in_another_tone_takes_it_back() {
    let (mut rt, rows) = demo_runtime();
    rt.state.edit_view(|v| v.skin_tone = Some(5));
    rt.invalidate();
    assert_eq!(
        pick_plus_one(&mut rt, &format!("add-reaction-{}", rows.reacted)),
        "+1"
    );
    hover(&mut rt, &rows.plain);
    assert_eq!(
        pick_plus_one(&mut rt, &format!("react-{}", rows.plain)),
        "+1::skin-tone-5"
    );
}

/// Opens the picker with `button` and picks `:+1:`: the reaction that is toggled.
fn pick_plus_one(rt: &mut Runtime<State>, button: &str) -> String {
    rt.click(button);
    settle(rt);
    press(rt, Key::Text("+1".into()), Mods::NONE);
    press(rt, Key::Enter, Mods::NONE);
    settle(rt);
    match rt.state.sent_commands().last() {
        Some(Command::ToggleReaction { name, .. }) => name.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn picker_starts_with_frequently_used_and_the_keyboard_reaches_it() {
    let (mut rt, rows) = demo_runtime();
    rt.state.edit_view(|v| {
        v.frequent_emoji = [slack_core::emoji_ref("eyes")].into();
    });
    open_picker_from_toolbar(&mut rt, &rows.plain);
    let tab = info(&rt, "emoji-tab-0").and_then(|e| e.label);
    assert_eq!(tab.as_deref(), Some("Frequently used"));
    assert!(has_key(&rt, "emoji-frequent-eyes"));
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::ToggleReaction {
            channel: channel(&rt),
            ts: rows.plain.clone(),
            name: "eyes".into()
        }]
    );
}

#[test]
fn a_pill_reached_by_keys_waits_like_one_under_the_pointer() {
    let (mut rt, rows) = demo_runtime();
    let pill = format!("reaction-{}-+1", rows.reacted);
    rt.update(|_, tx| tx.focus(pill, true));
    support::step(&mut rt, 1.0 / 60.0);
    support::step(&mut rt, 1.0 / 60.0);
    assert!(!has_key(&rt, "reaction-tip"), "tabbing past shows nothing");
    settle(&mut rt);
    assert!(has_key(&rt, "reaction-tip"));
}
