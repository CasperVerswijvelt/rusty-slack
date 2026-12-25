//! Dragging the sidebar divider stops at the app's limits: it never drags shut.

use rune::{Env, Runtime};
use rusty_slack::ui::{self, State, theme};
use slack_core::{DemoWorkspace, Source};

fn sidebar_width(rt: &Runtime<State>) -> f32 {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("sidebar-pane"))
        .expect("sidebar pane")
        .rect[2]
}

#[test]
fn sidebar_drag_stops_at_min_and_max() {
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (x, y) = rt.find("sidebar-grip").expect("sidebar grip");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);

    rt.pointer_move(x - 2000.0, y);
    rt.frame(1.0 / 60.0);
    let narrow = sidebar_width(&rt);
    assert_eq!(narrow, theme::SIDEBAR_MIN_W, "dragged far left");
    assert!(narrow > 0.0);

    rt.pointer_move(x + 2000.0, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        sidebar_width(&rt),
        theme::SIDEBAR_MAX_W,
        "dragged far right"
    );

    rt.pointer_move(x - 2000.0, y);
    rt.pointer_up(x - 2000.0, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        sidebar_width(&rt),
        theme::SIDEBAR_MIN_W,
        "released far left"
    );
}
