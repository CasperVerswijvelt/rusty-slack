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

/// Every on-screen element under `root` whose box passes `root`'s right edge: nothing in a
/// dialog is wider than the dialog (a vertical overflow scrolls).
fn wider_than(rt: &Runtime<State>, root: &str) -> Vec<(Option<String>, [f32; 4])> {
    let all = rt.elements();
    let top = all
        .iter()
        .position(|e| e.key.as_deref() == Some(root) && !e.exiting)
        .unwrap_or_else(|| panic!("{root} is not open"));
    let right = all[top].rect[0] + all[top].rect[2];
    let under = |mut i: usize| {
        while let Some(p) = all[i].parent {
            if p == top {
                return true;
            }
            i = p;
        }
        false
    };
    (0..all.len())
        .filter(|&i| under(i) && !all[i].exiting && all[i].rect[0] + all[i].rect[2] > right + 0.5)
        .map(|i| (all[i].key.clone(), all[i].rect))
        .collect()
}

#[test]
fn dialogs_stay_inside_the_window() {
    for (size, zoom) in [((732.0, 540.0), 150), ((1280.0, 775.0), 200)] {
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
            let mut rt = at(size, zoom);
            support::press(&mut rt, k, mods);
            settle(&mut rt);
            let e = support::info(&rt, key).unwrap_or_else(|| panic!("{key} is not open"));
            let z = f32::from(zoom) / 100.0;
            let (w, h) = (size.0 / z, size.1 / z);
            let [x, y, dw, dh] = e.rect;
            let what = format!("{key} at {size:?} {zoom}%");
            assert!(
                x >= -0.5 && y >= -0.5 && x + dw <= w + 0.5 && y + dh <= h + 0.5,
                "{what}: {:?} leaves the {w}x{h} window",
                e.rect
            );
            let out = wider_than(&rt, key);
            assert!(out.is_empty(), "{what}: content past the dialog: {out:#?}");
        }
    }
}

/// Preferences content is reachable at the smallest sizes: the theme tiles wrap, the custom
/// colour field and the swatches scroll into view, and the Notifications help text wraps.
#[test]
fn preferences_content_is_reachable() {
    for (size, zoom) in [((732.0, 540.0), 150), ((1280.0, 775.0), 200)] {
        let mut rt = at(size, zoom);
        support::press(&mut rt, Key::Command(','), Mods::CMD);
        settle(&mut rt);
        let prefs = support::info(&rt, "prefs").expect("prefs").rect;
        for key in ["prefs-hex-box", "prefs-swatch-#4a154b"] {
            rt.update(|_, tx| tx.scroll_into_view(key.to_string()));
            settle(&mut rt);
            let e = support::info(&rt, key).unwrap_or_else(|| panic!("{key} missing"));
            let v = e.visible;
            assert!(
                v[2] > e.rect[2] - 0.5
                    && v[3] > e.rect[3] - 0.5
                    && v[0] >= prefs[0]
                    && v[0] + v[2] <= prefs[0] + prefs[2] + 0.5,
                "{key} at {size:?} {zoom}%: {v:?} of {:?} in {prefs:?}",
                e.rect
            );
        }
        rt.click("prefs-nav-notifications");
        settle(&mut rt);
        let out = wider_than(&rt, "prefs");
        assert!(out.is_empty(), "notifications at {size:?}: {out:#?}");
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
        assert_header_and_composer_fit(&rt, &format!("{size:?} at {zoom}%"));
    }
}

/// Send is whole and inside its composer, the channel name keeps its minimum and no header tab
/// or control is cut: each is whole or hidden.
fn assert_header_and_composer_fit(rt: &Runtime<State>, what: &str) {
    let whole = |k: &str| {
        let e = support::info(rt, k).unwrap_or_else(|| panic!("{what}: no {k}"));
        let v = e.visible;
        let shown = v[2] * v[3] > 0.5;
        (shown, e.rect, v)
    };
    for pre in ["", "thread-"] {
        let Some(composer) = support::info(rt, &format!("{pre}composer")) else {
            continue;
        };
        let (shown, send, v) = whole(&format!("{pre}composer-send-tile"));
        assert!(shown, "{what}: {pre}Send is hidden");
        assert!(
            (v[2] - send[2]).abs() < 0.5 && (v[3] - send[3]).abs() < 0.5,
            "{what}: {pre}Send is cut: {v:?} of {send:?}"
        );
        assert!(
            send[0] + send[2] <= composer.rect[0] + composer.rect[2] + 0.5,
            "{what}: {pre}Send {send:?} passes the composer {:?}",
            composer.rect
        );
    }
    let name = support::info(rt, "header-name").expect("header name");
    assert!(
        name.rect[2] >= 112.0 - 0.5,
        "{what}: the name is {} wide",
        name.rect[2]
    );
    for k in [
        "header-tab-messages",
        "header-tab-files",
        "header-tab-pins",
        "header-tab-add",
        "header-people",
        "header-search",
        "header-kebab",
    ] {
        let Some(e) = support::info(rt, k) else {
            continue;
        };
        let (shown, r, v) = (e.visible[2] * e.visible[3] > 0.5, e.rect, e.visible);
        assert!(
            !shown || ((v[2] - r[2]).abs() < 0.5 && (v[3] - r[3]).abs() < 0.5),
            "{what}: {k} is cut: {v:?} of {r:?}"
        );
    }
    assert!(whole("header-kebab").0, "{what}: the header menu is hidden");
}

/// #general with its thread open.
fn open_thread(rt: &mut Runtime<State>) {
    rt.click("CDEMOGEN");
    support::wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(rt);
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    support::wait(rt, "the thread", |s| s.view_state().thread.is_some());
    settle(rt);
}

/// With a thread open in a 1100 wide window the main composer and the thread's keep their Send.
#[test]
fn send_stays_in_the_composer_with_a_thread_open() {
    let mut rt = at((1100.0, 800.0), 100);
    open_thread(&mut rt);
    assert!(
        support::has_key(&rt, "thread-composer"),
        "no thread composer"
    );
    assert_header_and_composer_fit(&rt, "1100x800 at 100% with a thread");
}

/// The sidebar at its largest in the smallest window: the message area still fits its header
/// and composer.
#[test]
fn a_widest_sidebar_in_the_smallest_window_fits() {
    let mut rt = at((732.0, 540.0), 100);
    let (x, y) = rt.find("sidebar-grip").expect("sidebar grip");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 2000.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x + 2000.0, y);
    settle(&mut rt);
    let side = support::info(&rt, "sidebar-pane").expect("sidebar").rect[2];
    assert!(side > 100.0, "sidebar {side}");
    assert_header_and_composer_fit(&rt, "732x540 at 100% with the widest sidebar");
}

/// The rail keeps its create and avatar tiles at the bottom, whole, in a window too short for it.
#[test]
fn the_rail_pins_its_last_tiles() {
    // 387 view points high: shorter than the rail's items.
    let rt = at((1280.0, 775.0), 200);
    let rail = support::info(&rt, "rail").expect("rail").rect;
    for k in ["rail-create", "rail-self"] {
        let e = support::info(&rt, k).unwrap_or_else(|| panic!("no {k}"));
        let v = e.visible;
        assert!(
            (v[3] - e.rect[3]).abs() < 0.5 && e.rect[1] + e.rect[3] <= rail[1] + rail[3] + 0.5,
            "{k}: {v:?} of {:?} in {rail:?}",
            e.rect
        );
    }
}
