//! A small window, also at a high zoom: the rail keeps its tiles, the cards and dialogs stay
//! inside the window. Sizes are window points; the layout runs in `size / zoom` view points.

mod support;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{
    self, State,
    theme::{CHROME_FRAME, RAIL_TILE_H},
};
use support::{demo_state, settle};

/// A demo runtime of `size` window points at `zoom` percent (steps of Cmd+=: 110, 125, 150).
fn at(size: (f32, f32), zoom: u16) -> Runtime<State> {
    let mut rt = Runtime::new(demo_state(), ui::view, size, Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    while rt.state.zoom_percent() < zoom {
        rt.key(KeyEvent {
            key: Key::Command('='),
            mods: Mods::CMD,
        });
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    rt
}

/// A rail tile and the wrapper that makes it clickable both keep the tile's height: a wrapper
/// that shrinks to nothing takes the tile's hit area with it.
#[test]
fn rail_tiles_keep_their_size() {
    for (size, zoom) in [((732.0, 540.0), 100), ((1100.0, 800.0), 150)] {
        let rt = at(size, zoom);
        let all = rt.elements();
        let small: Vec<_> = all
            .iter()
            .filter(|e| {
                e.key.as_deref().is_some_and(|k| {
                    k.starts_with("workspace-tile-")
                        || ["rail-add", "rail-create", "rail-self"].contains(&k)
                })
            })
            .flat_map(|e| [Some(e), e.parent.and_then(|p| all.get(p))])
            .flatten()
            .filter(|e| e.rect[3] < RAIL_TILE_H - 0.5)
            .map(|e| (e.key.clone(), e.rect))
            .collect();
        assert!(small.is_empty(), "{size:?} at {zoom}%: {small:#?}");
    }
}

/// The right edge of the message column: the window in view points, less the frame.
fn right_edge(size: (f32, f32), zoom: u16) -> f32 {
    size.0 / (f32::from(zoom) / 100.0) - CHROME_FRAME
}

/// #design scrolled to a message with a file or image: `want` says which.
fn design_with(rt: &mut Runtime<State>, want: fn(&slack_core::FileRow) -> bool) {
    rt.click("CDEMODSN");
    support::wait(rt, "#design", |s| {
        s.view_state().selected.as_deref() == Some("CDEMODSN")
    });
    let ts = rt
        .state
        .view_state()
        .messages
        .iter()
        .rev()
        .find(|m| m.files.iter().any(want))
        .expect("a message with the file")
        .ts
        .clone();
    rt.update(|_, tx| tx.scroll_into_view(ts));
    settle(rt);
}

fn outside(rt: &Runtime<State>, prefix: &str, right: f32) -> Vec<(Option<String>, [f32; 4])> {
    let found: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with(prefix)) && !e.exiting)
        .collect();
    assert!(!found.is_empty(), "no {prefix}* on screen");
    found
        .into_iter()
        .filter(|e| e.rect[0] + e.rect[2] > right + 0.5)
        .map(|e| (e.key, e.rect))
        .collect()
}

#[test]
fn cards_and_images_stay_inside_the_message_column() {
    let size = (732.0, 540.0);
    let right = right_edge(size, 100);
    let mut rt = at(size, 100);
    design_with(&mut rt, |f| f.preview.is_none());
    let out = outside(&rt, "file-", right);
    assert!(out.is_empty(), "cards past the column: {out:#?}");
    let out = outside(&rt, "preview-download-", right);
    assert!(out.is_empty(), "download buttons cut: {out:#?}");
    let mut rt = at(size, 100);
    design_with(&mut rt, |f| f.preview.is_some());
    let out = outside(&rt, "preview-", right);
    assert!(out.is_empty(), "images past the column: {out:#?}");
}

#[test]
fn dialogs_stay_inside_the_window() {
    let size = (732.0, 540.0);
    for (key, k, mods) in [
        (
            "status-modal",
            Key::Command('y'),
            Mods {
                shift: true,
                ..Mods::CMD
            },
        ),
        ("prefs", Key::Command(','), Mods::CMD),
    ] {
        let mut rt = at(size, 150);
        support::press(&mut rt, k, mods);
        settle(&mut rt);
        let e = support::info(&rt, key).unwrap_or_else(|| panic!("{key} is not open"));
        let (w, h) = (size.0 / 1.5, size.1 / 1.5);
        let [x, y, dw, dh] = e.rect;
        assert!(
            x >= -0.5 && y >= -0.5 && x + dw <= w + 0.5 && y + dh <= h + 0.5,
            "{key} {:?} leaves the {w}x{h} window",
            e.rect
        );
    }
}

/// Choosing DMs in a window too narrow for the sidebar and the message area shows the list:
/// 1000 wide at 150%, and a 13 inch screen's 1280 at 200% (where the minimum cannot grow).
#[test]
fn a_selected_rail_list_is_shown() {
    for (size, zoom) in [((1000.0, 800.0), 150), ((1280.0, 775.0), 200)] {
        let mut rt = at(size, zoom);
        rt.click("rail-tile-DMs");
        support::wait(&mut rt, "the DMs", |s| {
            s.view_state().side.as_ref().is_some_and(|d| {
                d.kind == slack_core::ViewKind::Dms
                    && d.state == slack_core::ViewStatus::Ready
                    && !d.dms().is_empty()
            })
        });
        settle(&mut rt);
        let list = support::info(&rt, "side-dms").unwrap_or_else(|| panic!("{size:?}: no list"));
        // A suppressed sidebar stays in the tree with no visible width.
        assert!(
            list.visible[2] > 100.0,
            "{size:?} at {zoom}%: {:?}",
            list.visible
        );
    }
}
