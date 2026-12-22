//! The sticky day chip: the hand-over between two days follows the scroll offset exactly, and
//! two chips of one day never show. Headless, on demo data.

mod support;
use rune::Runtime;
use rusty_slack::ui::State;
use slack_core::{ListItem, list_items};
use support::{demo_runtime, settle, step, wait};

const LIST: &str = "message-list";

/// A chip row as drawn: its key and rect (x, y, w, h) in window points.
struct Chip {
    key: String,
    rect: [f32; 4],
}

fn rect_of(rt: &Runtime<State>, key: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .map(|e| e.rect)
}

/// The chip rows among `els`, top first.
fn chips_of(els: &[rune::ElementInfo]) -> Vec<Chip> {
    let mut out: Vec<Chip> = els
        .iter()
        .filter_map(|e| {
            let key = e.key.clone()?;
            (key.starts_with("day-") && key != "day-line").then_some(Chip { key, rect: e.rect })
        })
        .collect();
    out.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    out
}

/// The mounted chip rows, top first.
fn chips(rt: &Runtime<State>) -> Vec<Chip> {
    let els: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    chips_of(&els)
}

fn scroll_to(rt: &mut Runtime<State>, y: f32) {
    rt.update(|_, tx| tx.scroll_to_y(LIST, y));
    step(rt, 1.0 / 60.0);
    step(rt, 1.0 / 60.0);
}

fn opened() -> Runtime<State> {
    let mut rt = demo_runtime();
    rt.state.open_channel("CDEMOFIRE");
    wait(&mut rt, "messages", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOFIRE")
            && s.view_state().messages.len() > 20
    });
    settle(&mut rt);
    rt
}

#[test]
fn chips_hand_over_with_the_scroll_and_never_double() {
    let mut rt = opened();
    let list = rect_of(&rt, LIST).expect("the list");
    let top = list[1];
    // The stuck row's place and a row's height, read where a day sits mid-way.
    let row_h = chips(&rt).first().expect("a chip").rect[3];
    let mut inset = None;
    let (mut before, mut touching, mut half, mut after) = (0, 0, 0, 0);
    let mut y = 0.0;
    while y < 40000.0 {
        scroll_to(&mut rt, y);
        let cs = chips(&rt);
        // Coarse in the middle of a day, fine while a hand-over is near.
        let near = cs.iter().skip(1).any(|c| c.rect[1] - top < 140.0);
        y += if near { 6.0 } else { 150.0 };
        // No two chips for the same day, none on top of another.
        for w in cs.windows(2) {
            assert_ne!(w[0].key, w[1].key);
            assert!(
                w[0].rect[1] + w[0].rect[3] <= w[1].rect[1] + 0.5,
                "chips overlap at {y}: {:?} {:?}",
                w[0].rect,
                w[1].rect
            );
        }
        // Chips are only above the viewport's bottom and never draw over the header.
        for c in &cs {
            if c.rect[1] + c.rect[3] > top {
                assert!(c.rect[1] >= top - row_h, "{:?}", c.rect);
            }
        }
        let Some(a) = cs
            .iter()
            .find(|c| c.rect[1] <= top + 8.0 && c.rect[1] + c.rect[3] > top)
        else {
            continue;
        };
        let stick = *inset.get_or_insert(a.rect[1] - top);
        let next = cs.iter().find(|c| c.rect[1] > a.rect[1] + 0.5);
        let a_top = a.rect[1] - top;
        match next {
            // The next day is far: this chip holds its place exactly.
            Some(b) if b.rect[1] - top >= stick + row_h => {
                assert!(
                    (a_top - stick).abs() < 0.5,
                    "stuck at {y}: {a_top} vs {stick}"
                );
                if b.rect[1] - top - stick - row_h < 6.5 {
                    touching += 1;
                } else {
                    before += 1;
                }
            }
            // The next chip pushes it up: its bottom meets the next top.
            Some(b) => {
                let bottom = a.rect[1] + a.rect[3];
                assert!(
                    (bottom - b.rect[1]).abs() < 0.5,
                    "pushed at {y}: {bottom} vs {}",
                    b.rect[1]
                );
                if b.rect[1] - top > stick {
                    half += 1;
                } else {
                    after += 1;
                }
            }
            None => {}
        }
    }
    assert!(
        before > 0 && touching > 0 && half > 0 && after > 0,
        "{before} {touching} {half} {after}"
    );
}

#[test]
fn the_stuck_chip_is_the_day_of_the_top_message() {
    let mut rt = opened();
    let list = rect_of(&rt, LIST).expect("the list");
    let top = list[1];
    let v = rt.state.view_state().clone();
    let items = list_items(&v.messages);
    // The day item key each message belongs to.
    let mut day_of = std::collections::HashMap::new();
    let mut current = String::new();
    for it in &items {
        match it {
            ListItem::Day { row, .. } => current = format!("day-{}", v.messages[*row].ts),
            ListItem::Message(r) => {
                day_of.insert(v.messages[*r].ts.clone(), current.clone());
            }
        }
    }
    let mut y = 0.0;
    let mut checked = 0;
    while y < 3000.0 {
        scroll_to(&mut rt, y);
        y += 25.0;
        let els: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
        let cs = chips_of(&els);
        // The first message whose row reaches into the list.
        let first = els
            .iter()
            .filter_map(|e| {
                let day = day_of.get(e.key.as_deref()?)?;
                Some((e.rect, day))
            })
            .filter(|(r, _)| r[1] + r[3] > top + 40.0)
            .min_by(|a, b| a.0[1].total_cmp(&b.0[1]));
        let (Some((_, day)), Some(stuck)) = (
            first,
            cs.iter()
                .find(|c| c.rect[1] <= top + 8.0 && c.rect[1] + c.rect[3] > top),
        ) else {
            continue;
        };
        assert_eq!(&stuck.key, day, "at {y}");
        checked += 1;
    }
    assert!(checked > 20, "{checked}");
}

#[test]
fn a_short_day_from_its_own_line_shows_only_the_inline_chip() {
    let mut rt = opened();
    // At the very top of the history the first day's chip sits in its place, once.
    scroll_to(&mut rt, 0.0);
    let list = rect_of(&rt, LIST).expect("the list");
    let cs = chips(&rt);
    assert!(!cs.is_empty());
    let first = &cs[0];
    // Not displaced: the same place as laid out, at the top of the list.
    assert!(first.rect[1] >= list[1] - 0.5, "{:?}", first.rect);
    assert_eq!(cs.iter().filter(|c| c.key == first.key).count(), 1);
}
