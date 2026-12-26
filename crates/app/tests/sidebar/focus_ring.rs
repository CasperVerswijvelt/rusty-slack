//! The focus ring is the one of the surface under it, and a click draws none.

use rune::{Env, Key, Mods, Outline, Runtime};
use rusty_slack::ui::theme::Theme;
use rusty_slack::ui::{self, State};
use slack_core::{ThemeId, palette};

use crate::support::{self, click, press, wait_synced};

fn runtime(dark: bool) -> Runtime<State> {
    let env = Env::new(dark, 1.0);
    let mut rt = Runtime::new(support::demo_state(), ui::view, (1200.0, 800.0), env);
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    wait_synced(&mut rt);
    rt
}

/// The ring drawn on the focused element.
fn ring(rt: &Runtime<State>) -> Option<Outline> {
    let core = rt.core();
    core.node_focus_ring(core.focused_index()?, core.default_ring_owner())
}

#[test]
fn every_tab_stop_of_rail_and_sidebar_has_the_ring_of_its_surface() {
    for dark in [false, true] {
        let t = Theme::themed(dark, false, &palette(ThemeId::Aubergine, None));
        let mut rt = runtime(dark);
        let selected = rt.state.view_state().selected.clone().unwrap();
        let (mut rail, mut rows, mut chosen) = (0, 0, 0);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..40 {
            press(&mut rt, Key::Tab, Mods::NONE);
            // The rail and the rows are one Tab stop each: the arrows go through them.
            let mut arrow = Key::Down;
            for _ in 0..80 {
                let Some(e) = rt.elements().into_iter().find(|e| e.focused) else {
                    break;
                };
                let got = || ring(&rt).map(|r| (r.color, r.offset));
                if e.path.contains("/rail/") {
                    rail += 1;
                    assert_eq!(got(), Some((t.frame_ring, 0.0)), "{}", e.path);
                } else if e.path.contains("/sidebar-rows/") {
                    let on = e.key.as_deref() == Some(selected.as_str());
                    let colour = if on { t.selected_ring } else { t.sidebar_ring };
                    chosen += usize::from(on);
                    rows += 1;
                    // Inside the row: the list would clip it outside. A selected row keeps some
                    // fill around its white ring.
                    let inset = if on { -5.0 } else { -3.0 };
                    assert_eq!(got(), Some((colour, inset)), "{}", e.path);
                } else {
                    break;
                }
                if !seen.insert((e.path, arrow == Key::Up)) {
                    // Both ways seen: on to the next Tab stop.
                    if arrow == Key::Up {
                        break;
                    }
                    arrow = Key::Up;
                }
                press(&mut rt, arrow.clone(), Mods::NONE);
            }
        }
        assert!(rail > 3 && rows > 5 && chosen > 0, "{rail} {rows} {chosen}");
    }
}

#[test]
fn a_click_draws_no_ring() {
    let mut rt = runtime(true);
    click(&mut rt, "rail-tile-DMs");
    assert_eq!(ring(&rt), None);
}
