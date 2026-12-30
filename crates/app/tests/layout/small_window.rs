//! A small window, also at a high zoom: the rail keeps its tiles, the cards and dialogs stay
//! inside the window. Sizes are window points; the layout runs in `size / zoom` view points.

use crate::support;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{
    self, State,
    theme::{CHROME_FRAME, RAIL_TILE_H, THREAD_MIN_W, THREAD_W},
};
use slack_core::Command;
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
/// theme's fields scroll into view, and the Notifications help text wraps.
#[test]
fn preferences_content_is_reachable() {
    for (size, zoom) in [((732.0, 540.0), 150), ((1280.0, 775.0), 200)] {
        let mut rt = at(size, zoom);
        support::press(&mut rt, Key::Command(','), Mods::CMD);
        settle(&mut rt);
        let prefs = support::info(&rt, "prefs").expect("prefs").rect;
        let out = wider_than(&rt, "prefs");
        assert!(out.is_empty(), "appearance at {size:?}: {out:#?}");
        for key in ["theme-hex-navigation-box", "theme-import-box"] {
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
        support::open_tab(&mut rt, "DMs");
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
    // The name keeps 112 or its own width, whichever is less: a short one is never squeezed.
    let name = support::info(rt, "header-name").expect("header name");
    let natural = support::info(rt, "header-name-natural")
        .expect("measure")
        .rect[2]
        + 12.0;
    assert!(
        name.rect[2] >= natural.min(112.0) - 0.5,
        "{what}: the name is {} wide of {natural}",
        name.rect[2]
    );
    // A control that does not fit is not built: each one that exists is whole.
    let composer = ["plus", "aa", "emoji", "mention", "video", "mic", "slash"]
        .map(|n| format!("composer-{n}"));
    for k in [
        "header-tab-messages",
        "header-tab-files",
        "header-pins",
        "header-tab-add",
        "header-people",
        "header-huddle",
        "header-bell",
        "header-search",
    ]
    .into_iter()
    .chain(composer.iter().map(String::as_str))
    {
        let Some(e) = support::info(rt, k) else {
            continue;
        };
        let (v, r) = (e.visible, e.rect);
        assert!(
            (v[2] - r[2]).abs() < 0.5 && (v[3] - r[3]).abs() < 0.5 && v[2] * v[3] > 0.5,
            "{what}: {k} is built but cut or hidden: {v:?} of {r:?}"
        );
    }
    for k in ["header-name", "header-kebab", "header-search"] {
        assert!(support::has_key(rt, k), "{what}: no {k}");
    }
    // A low window has no tabs row (`low_window.rs`); else Messages always shows.
    let low = slack_core::low_window(rt.viewport().1).tabs;
    assert_eq!(support::has_key(rt, "header-tab-messages"), !low, "{what}");
    assert!(whole("header-kebab").0, "{what}: the header menu is hidden");
    // The narrow header keeps reading order and the Tab order is the tree order.
    let order: Vec<_> = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .filter(|k| {
            [
                "header-people",
                "header-huddle",
                "header-bell",
                "header-search",
                "header-kebab",
            ]
            .contains(&k.as_str())
        })
        .collect();
    let want = [
        "header-people",
        "header-huddle",
        "header-bell",
        "header-search",
        "header-kebab",
    ];
    let sorted: Vec<_> = want
        .iter()
        .filter(|k| order.iter().any(|o| o == *k))
        .collect();
    assert!(
        order.iter().zip(&sorted).all(|(a, b)| a == *b),
        "{what}: header controls out of order: {order:?}"
    );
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

/// With a thread beside the channel both composers keep their Send. At 1100 wide the channel would
/// be narrower than it needs, so the thread covers it (docs/motion.md) and keeps its own.
#[test]
fn send_stays_in_the_composer_with_a_thread_open() {
    let mut rt = at((1200.0, 800.0), 100);
    open_thread(&mut rt);
    for key in ["composer", "thread-composer"] {
        assert!(support::has_key(&rt, key), "no {key}");
    }
    assert_header_and_composer_fit(&rt, "1200x800 at 100% with a thread");

    rt.set_viewport((1100.0, 800.0), 1.0);
    settle(&mut rt);
    // The covered channel stays mounted, hidden: the thread is drawn in the main area instead.
    assert!(
        support::has_key(&rt, "thread-main"),
        "the thread covers the channel"
    );
    let composer = support::info(&rt, "thread-composer").expect("thread composer");
    let send = support::info(&rt, "thread-composer-send-tile").expect("thread Send");
    assert!(
        (send.visible[2] - send.rect[2]).abs() < 0.5
            && send.rect[0] + send.rect[2] <= composer.rect[0] + composer.rect[2] + 0.5,
        "thread Send cut: {:?} of {:?}",
        send.visible,
        send.rect
    );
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

/// The profile menu stays inside the smallest window, and each of its rows can be brought into
/// sight.
#[test]
fn profile_menu_fits_smallest_window() {
    let mut rt = at((488.0, 360.0), 100);
    support::wait(&mut rt, "your profile", |s| {
        !s.view_state().self_name.is_empty()
    });
    rt.click("rail-self");
    rt.click("profile-menu-pause");
    settle(&mut rt);
    let pause = support::info(&rt, "pause-menu").expect("pause").rect;
    assert!(inside(pause, (488.0, 360.0)), "{pause:?}");
    rt.click("pause-0");
    support::wait(&mut rt, "the pause", |s| s.view_state().dnd_badge);
    rt.click("rail-self");
    settle(&mut rt);
    let menu = support::info(&rt, "profile-menu").expect("menu").rect;
    assert!(inside(menu, (488.0, 360.0)), "{menu:?}");
    for k in ["away", "resume", "profile", "prefs", "signout", "header"] {
        let key = format!("profile-menu-{k}");
        let scrolled = key.clone();
        rt.update(move |_, tx| tx.scroll_into_view(scrolled));
        settle(&mut rt);
        let e = support::info(&rt, &key).unwrap_or_else(|| panic!("no {key}"));
        assert!(
            (e.visible[3] - e.rect[3]).abs() < 0.5,
            "{key}: {:?} of {:?}",
            e.visible,
            e.rect
        );
    }
}

fn inside(r: [f32; 4], (w, h): (f32, f32)) -> bool {
    r[0] >= 0.0 && r[1] >= 0.0 && r[0] + r[2] <= w + 0.5 && r[1] + r[3] <= h + 0.5
}

/// Pins and "Add a bookmark" are always reachable: a tab that does not fit moves into the
/// header menu, and the Pins popover then hangs from the menu button inside the pane.
fn assert_pins_and_add_reachable(rt: &mut Runtime<State>, what: &str) {
    assert_header_and_composer_fit(rt, what);
    let pane = support::info(rt, "channel-header").expect("header").rect;
    if !support::has_key(rt, "header-pins") {
        rt.click("header-kebab");
        settle(rt);
        assert!(
            support::has_key(rt, "header-menu-pins"),
            "{what}: no Pins in the menu"
        );
        rt.click("header-menu-pins");
        settle(rt);
        let p = support::info(rt, "pins-popover")
            .unwrap_or_else(|| panic!("{what}: no popover"))
            .rect;
        assert!(
            p[0] >= pane[0] - 0.5 && p[0] + p[2] <= pane[0] + pane[2] + 0.5,
            "{what}: the popover {p:?} leaves the pane {pane:?}"
        );
        support::press(rt, Key::Escape, Mods::NONE);
        settle(rt);
    }
    if !support::has_key(rt, "header-tab-add") {
        rt.click("header-kebab");
        settle(rt);
        assert!(
            support::has_key(rt, "header-add-bookmark"),
            "{what}: no Add a bookmark in the menu"
        );
        rt.click("header-add-bookmark");
        settle(rt);
        assert!(
            support::has_key(rt, "form-close"),
            "{what}: the form did not open"
        );
    }
}

#[test]
fn pins_and_add_a_bookmark_stay_reachable() {
    let mut rt = at((1280.0, 775.0), 200);
    support::open_tab(&mut rt, "DMs");
    support::wait(&mut rt, "the DMs", |s| {
        s.view_state()
            .side
            .as_ref()
            .is_some_and(|d| !d.dms().is_empty())
    });
    settle(&mut rt);
    assert_pins_and_add_reachable(&mut rt, "1280x775 at 200% with DMs");
    let mut rt = at((732.0, 540.0), 100);
    let (x, y) = rt.find("sidebar-grip").expect("sidebar grip");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 2000.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x + 2000.0, y);
    settle(&mut rt);
    assert_pins_and_add_reachable(&mut rt, "732x540 with the widest sidebar");
}

/// At the default size the header is main's: a short name is not padded, so the topic sits
/// name width plus 18 (name gap 6, topic gap 12) from the name's left edge.
#[test]
fn a_short_name_is_not_padded() {
    for (id, topic) in [("CDEMODSN", true), ("CDEMOGEN", true)] {
        let mut rt = at((1200.0, 800.0), 100);
        rt.click(id);
        support::wait(&mut rt, "the channel", |s| {
            s.view_state().selected.as_deref() == Some(id)
        });
        settle(&mut rt);
        let name = support::info(&rt, "header-name").expect("name").rect;
        assert!(name[2] < 112.0, "{id}: the name is padded to {}", name[2]);
        if topic && let Some(t) = support::info(&rt, "header-topic") {
            let gap = t.rect[0] - (name[0] + name[2]);
            assert!((gap - 18.0).abs() < 0.5, "{id}: topic {gap} from the name");
        }
    }
}

/// The header controls come in reading order at every size (people, huddle, bell, search, menu).
#[test]
fn header_controls_keep_reading_order() {
    let rt = at((1200.0, 800.0), 100);
    assert_header_and_composer_fit(&rt, "1200x800");
    let keys: Vec<_> = rt.elements().into_iter().filter_map(|e| e.key).collect();
    let at = |k: &str| {
        keys.iter()
            .position(|x| x == k)
            .unwrap_or_else(|| panic!("no {k}"))
    };
    assert!(at("header-bell") < at("header-search") && at("header-search") < at("header-kebab"));
}

fn name_width(rt: &Runtime<State>) -> f32 {
    support::info(rt, "header-name").expect("name").rect[2]
}

/// Opens `id` and waits for it.
fn open_channel(rt: &mut Runtime<State>, id: &str) {
    rt.click(id);
    support::wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(id)
    });
    settle(rt);
}

/// Switching between two titles of the same width keeps the name at its natural width: Rune
/// reports no layout change then, so the minimum must follow the title without one.
#[test]
fn equal_width_titles_settle_at_the_natural_width() {
    let mut rt = at((1200.0, 800.0), 100);
    support::wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    open_channel(&mut rt, "CDEMODSN");
    let design = name_width(&rt);
    // #random becomes #desing: the same letters, so the same width.
    open_channel(&mut rt, "CDEMORND");
    let shift_cmd = Mods {
        shift: true,
        ..Mods::CMD
    };
    support::press(&mut rt, Key::Command('i'), shift_cmd);
    support::wait(&mut rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.loaded)
    });
    rt.click("details-edit-name");
    rt.frame(1.0 / 60.0);
    support::press(&mut rt, Key::Command('a'), Mods::CMD);
    support::type_text(&mut rt, "desing");
    support::press(&mut rt, Key::Enter, Mods::NONE);
    support::wait(&mut rt, "the rename", |s| {
        s.view_state().channel_title == "#desing"
    });
    settle(&mut rt);
    assert!(support::has_key(&rt, "details-modal"), "details open");
    assert!(!support::has_key(&rt, "form-modal"), "form closed");
    rt.click("details-close");
    support::wait(&mut rt, "it closed", |s| s.view_state().details.is_none());
    settle(&mut rt);
    assert!(!support::has_key(&rt, "details-modal"), "details closed");
    open_channel(&mut rt, "CDEMODSN");
    assert!((name_width(&rt) - design).abs() < 0.5, "design");
    open_channel(&mut rt, "CDEMORND");
    let w = name_width(&rt);
    assert!((w - design).abs() < 0.5, "#desing is {w}, #design {design}");
    open_channel(&mut rt, "CDEMODSN");
    assert!((name_width(&rt) - design).abs() < 0.5, "back to #design");
}

/// At launch the name does not glide from a minimum to its width.
#[test]
fn the_name_does_not_move_at_launch() {
    let mut rt = Runtime::new(demo_state(), ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    let mut seen = Vec::new();
    for i in 0..40 {
        rt.frame(if i == 0 { 0.0 } else { 1.0 / 60.0 });
        if let Some(e) = support::info(&rt, "header-name") {
            seen.push(e.rect[2]);
        }
    }
    let last = *seen.last().expect("the header");
    assert!(
        seen.iter().all(|w| (w - last).abs() < 0.5),
        "the name's width over the frames: {seen:?}"
    );
}

/// A 480 x 360 GIF with a long linked title, in a thread at its default and its minimum width:
/// the image shrinks at its ratio, the title wraps, and the caret and "Remove preview" stay
/// inside the pane.
#[test]
fn a_wide_picture_and_a_long_title_fit_the_thread() {
    let mut rt = at((1200.0, 800.0), 100);
    // #links ends with a GIF: its attachment, grown, goes on a reply.
    open_channel(&mut rt, "CDEMOLNK");
    let last = rt.state.view_state().messages.last().expect("the GIF");
    let mut gif = last.attachments[0].clone();
    gif.can_hide = true;
    let p = gif.picture.as_mut().expect("a picture");
    (p.preview.display_w, p.preview.display_h) = (288, 216);
    p.title = Some(vec![slack_core::Span::Text {
        text: "A very long title of an animated picture ".repeat(4),
        style: Default::default(),
    }]);
    p.link = Some("https://example.com/gif".into());
    let id = gif.id;
    open_thread(&mut rt);
    let mut ts = String::new();
    rt.state.edit_view(|v| {
        let m = std::sync::Arc::make_mut(&mut v.thread.as_mut().unwrap().rows[1]);
        m.attachments = vec![gif];
        ts = m.ts.clone();
    });
    rt.invalidate();
    settle(&mut rt);

    for width in [THREAD_W, THREAD_MIN_W] {
        if width < THREAD_W {
            let (x, y) = rt.find("inspector-grip").expect("thread grip");
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_move(x + 2000.0, y);
            rt.frame(1.0 / 60.0);
            rt.pointer_up(x + 2000.0, y);
            settle(&mut rt);
        }
        let get = |k: String| {
            support::info(&rt, &k)
                .unwrap_or_else(|| panic!("at {width}: no {k}"))
                .rect
        };
        let pane = get("inspector-pane".into());
        assert!((pane[2] - width).abs() < 1.5, "{width}: pane {pane:?}");
        for k in [
            format!("preview-pic-{ts}-a{id}"),
            format!("hide-unfurl-{ts}-{id}"),
            format!("title-pic-{ts}-a{id}"),
            format!("fold-pic-{ts}-a{id}"),
        ] {
            let r = get(k.clone());
            assert!(
                r[0] >= pane[0] - 0.5 && r[0] + r[2] <= pane[0] + pane[2] + 0.5,
                "at {width}: {k} {r:?} leaves the pane {pane:?}"
            );
        }
        let image = get(format!("preview-pic-{ts}-a{id}"));
        assert!(
            (image[2] / image[3] - 4.0 / 3.0).abs() < 0.02,
            "at {width}: the ratio of {image:?}"
        );
        assert!(
            get(format!("title-pic-{ts}-a{id}"))[3] > 30.0,
            "at {width}: the title does not wrap"
        );
    }
}

/// What a narrow header drops is in More, which starts on its first item when opened by a key.
#[test]
fn a_narrow_headers_more_holds_what_it_dropped() {
    let mut rt = at((732.0, 540.0), 200);
    rt.state.send(Command::OpenChannel("CDEMOENG".into()));
    support::wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    settle(&mut rt);
    let shown = |k: &str| {
        let mut keys = rt.elements().into_iter().filter_map(|e| e.key);
        keys.any(|key| key.starts_with(k))
    };
    assert!(!shown("header-people") && !shown("header-bell"));
    rt.update(|_, tx| tx.focus("header-kebab", true));
    support::press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(support::has_key(&rt, "header-menu-details"), "no menu");
    for k in ["header-menu-members", "header-menu-notifications"] {
        assert!(support::has_key(&rt, k), "no {k}");
    }
    support::press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(!support::has_key(&rt, "header-menu-members"), "it ran");
}

/// Without a bell in the header the notification menu hangs from More.
#[test]
fn a_narrow_headers_notification_menu_hangs_from_more() {
    let mut rt = at((732.0, 540.0), 200);
    // The app's poll carries out what the command asks for.
    rt.poll = Some(ui::poll);
    rt.state.send(Command::OpenChannel("CDEMOENG".into()));
    support::wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    settle(&mut rt);
    assert!(!support::has_key(&rt, "header-bell"));
    assert!(rt.state.composer_focused());
    support::type_text(&mut rt, "/notifications ");
    support::press(&mut rt, Key::Enter, Mods::NONE);
    support::wait(&mut rt, "the command", |s| {
        s.view_state().slash_open.is_some()
    });
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert!(rt.state.menu_open(), "no menu");
    let rect = |k: &str| support::info(&rt, k).expect(k).rect;
    let (more, menu) = (rect("header-kebab"), rect("bell-menu"));
    let under = menu[1] - (more[1] + more[3]);
    assert!((0.0..40.0).contains(&under), "{menu:?} by {more:?}");
}
