//! Pins and bookmarks (D13, D14). Headless, on demo data: #general has pins and four bookmarks
//! (a link with an emoji, a link with an icon, a file without a link, and a folder).

use crate::support;
use rune::{Key, Mods, Runtime, Tx};
use rusty_slack::ui::State;
use slack_core::{ArchivedBar, BookmarkChange, BookmarkCommand, Command, ComposerBar, MessageRow};
use std::sync::Arc;
use support::{count, demo_runtime_keys, has_key, has_text, info, press, settle, type_text, wait};

const GENERAL: &str = "CDEMOGEN";
const LIST: &str = "message-list";

fn open_general() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click(GENERAL);
    wait(&mut rt, "the channel", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(GENERAL) && !v.bookmarks.is_empty()
    });
    settle(&mut rt);
    rt
}

/// Up from the empty composer focuses the newest message.
fn focus_newest(rt: &mut Runtime<State>) -> String {
    rt.click("composer-input");
    // #general starts with a draft: clear it, Up is the caret's while it has text.
    press(rt, Key::Command('a'), Mods::CMD);
    press(rt, Key::Backspace, Mods::NONE);
    assert_eq!(rt.state.composer_text(), "");
    press(rt, Key::Up, Mods::SHIFT);
    settle(rt);
    rt.state
        .focused_message()
        .expect("a focused message")
        .to_string()
}

#[test]
fn p_toggles_pin_on_focused_message() {
    let mut rt = open_general();
    let ts = focus_newest(&mut rt);
    press(&mut rt, Key::Text("p".into()), Mods::NONE);
    assert_eq!(
        rt.state
            .sent_commands()
            .iter()
            .filter(|c| matches!(c, Command::TogglePin { .. }))
            .collect::<Vec<_>>(),
        [&Command::TogglePin {
            channel: GENERAL.into(),
            ts
        }]
    );
}

#[test]
fn header_pin_button_opens_list_and_row_jumps() {
    let mut rt = open_general();
    assert!(!has_key(&rt, "pins-popover"));
    rt.click("header-pins");
    assert_eq!(
        count(
            &rt,
            |c| matches!(c, Command::LoadPins { channel } if channel == GENERAL)
        ),
        1
    );
    wait(&mut rt, "the pinned list", |s| {
        s.view_state()
            .pins
            .as_ref()
            .is_some_and(|p| p.status == slack_core::PinsStatus::Ready)
    });
    assert!(has_key(&rt, "pins-popover"));
    let rows = rt.state.view_state().pins.as_ref().unwrap().rows.clone();
    assert!(!rows.is_empty(), "demo #general has pins");
    // 400 wide, at most 480 tall.
    let card = info(&rt, "pins-popover").unwrap().rect;
    assert!(
        (card[2] - 400.0).abs() < 1.0 && card[3] <= 480.5,
        "{card:?}"
    );
    let first = rows[0].ts.clone();
    rt.click(&format!("pin-row-{first}"));
    assert_eq!(
        count(&rt, |c| matches!(
            c,
            Command::JumpToMessage { channel, ts, .. } if channel == GENERAL && *ts == first
        )),
        1
    );
    settle(&mut rt);
    assert!(!has_key(&rt, "pins-popover"));
}

#[test]
fn a_name_in_the_pinned_list_opens_the_card_over_it() {
    let mut rt = open_general();
    rt.click("header-pins");
    wait(&mut rt, "the pinned list", |s| {
        s.view_state()
            .pins
            .as_ref()
            .is_some_and(|p| p.status == slack_core::PinsStatus::Ready)
    });
    settle(&mut rt);
    let first = rt.state.view_state().pins.as_ref().unwrap().rows[0]
        .ts
        .clone();
    rt.click(&format!("pin-author-{first}"));
    wait(&mut rt, "the card", |s| s.view_state().profile.is_some());
    settle(&mut rt);
    assert!(has_key(&rt, "profile-popover") && has_key(&rt, "pins-popover"));
    let jumps = |c: &Command| matches!(c, Command::JumpToMessage { .. });
    assert_eq!(count(&rt, jumps), 0);
    // The card is on top: its button takes the press.
    rt.click("profile-full");
    wait(&mut rt, "the full profile", |s| {
        s.view_state().full_profile.is_some()
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "pins-popover"));
}

/// The divider takes a whole point at 1x, not its 0.5: the popover's height has room for it, so
/// its list does not scroll.
#[test]
fn the_pinned_list_fits_its_popover_at_every_scale() {
    for scale in [1.0, 1.5, 2.0] {
        let mut rt = open_general();
        rt.set_viewport((1200.0, 800.0), scale);
        rt.click("header-pins");
        wait(&mut rt, "the pinned list", |s| {
            s.view_state()
                .pins
                .as_ref()
                .is_some_and(|p| p.status == slack_core::PinsStatus::Ready)
        });
        settle(&mut rt);
        settle(&mut rt);
        let (_, max) = rt.scroll_max_f64("pins-list").expect("the list");
        assert!(max < 0.01, "{scale}: {max}");
    }
}

#[test]
fn bookmark_chip_opens_link() {
    let mut rt = open_general();
    assert!(has_key(&rt, "bookmark-BkDemo2"));
    rt.click("bookmark-BkDemo1");
    assert_eq!(rt.take_url_requests(), ["https://example.com/handbook"]);
    // The file bookmark has no link: its chip opens its menu instead.
    assert!(has_key(&rt, "bookmark-BkDemo3"));
    rt.click("bookmark-BkDemo3");
    assert!(rt.take_url_requests().is_empty());
    assert!(has_key(&rt, "bookmark-remove"));
}

fn open_form(rt: &mut Runtime<State>) {
    rt.click("header-tab-add");
    rt.click("header-add-bookmark");
    assert!(has_key(rt, "form-modal"));
}

#[test]
fn add_bookmark_form_sends_command() {
    let mut rt = open_general();
    open_form(&mut rt);
    assert_eq!(support::focused_key(&rt).as_deref(), Some("form-input"));
    // Nothing to add without a link.
    rt.click("form-submit");
    assert_eq!(count(&rt, |c| matches!(c, Command::Bookmark(_))), 0);
    type_text(&mut rt, "https://example.com/new");
    rt.click("form-input-2");
    type_text(&mut rt, "New thing");
    rt.click("form-submit");
    assert_eq!(
        rt.state
            .sent_commands()
            .iter()
            .filter(|c| matches!(c, Command::Bookmark(_)))
            .collect::<Vec<_>>(),
        [&Command::Bookmark(BookmarkCommand::Add {
            channel: GENERAL.into(),
            folder: None,
            title: Some("New thing".into()),
            link: "https://example.com/new".into(),
            emoji: None,
        })]
    );
    // Core accepted it: the form closes and the chip joins the bar.
    wait(&mut rt, "the bookmark", |s| {
        s.view_state().bookmarks.len() == 5
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "form-modal"));
}

#[test]
fn add_bookmark_form_shows_core_error() {
    let mut rt = open_general();
    open_form(&mut rt);
    type_text(&mut rt, "ftp://example.com/nope");
    rt.click("form-submit");
    wait(&mut rt, "core's answer", |s| {
        s.view_state()
            .bookmark_add
            .as_ref()
            .is_some_and(|a| a.error.is_some())
    });
    let error = rt
        .state
        .view_state()
        .bookmark_add
        .as_ref()
        .and_then(|a| a.error.clone())
        .unwrap();
    assert!(has_key(&rt, "form-modal"), "the form stays open");
    assert!(has_text(&rt, &error), "shows core's error: {error}");
    assert_eq!(rt.state.view_state().bookmarks.len(), 4);
}

#[test]
fn pinned_message_shows_pinned_by_line() {
    let mut rt = open_general();
    let ts = focus_newest(&mut rt);
    assert!(!has_key(&rt, &format!("pinned-label-{ts}")));
    press(&mut rt, Key::Text("p".into()), Mods::NONE);
    wait(&mut rt, "the pin", |s| {
        s.view_state()
            .messages
            .iter()
            .any(|m| m.ts == ts && m.pinned_by.is_some())
    });
    assert!(has_key(&rt, &format!("pinned-label-{ts}")));
    assert!(has_text(&rt, "Pinned by you"));
    // The header count follows.
    assert!(has_key(&rt, "header-pins"));
}

#[test]
fn bookmarks_bar_has_divider() {
    let rt = open_general();
    let bar = info(&rt, "bookmarks-bar").expect("the bar").rect;
    let line = info(&rt, "bookmarks-divider").expect("the divider").rect;
    assert!((line[3] - 1.0).abs() < 0.01, "{line:?}");
    assert!(
        (line[1] + line[3] - (bar[1] + bar[3])).abs() < 0.01,
        "{line:?} {bar:?}"
    );
    assert!(line[2] >= bar[2] - 0.5, "{line:?} {bar:?}");
}

#[test]
fn pinned_rows_have_dividers() {
    let mut rt = open_general();
    rt.click("header-pins");
    wait(&mut rt, "the pinned list", |s| {
        s.view_state()
            .pins
            .as_ref()
            .is_some_and(|p| p.status == slack_core::PinsStatus::Ready)
    });
    let rows = rt.state.view_state().pins.as_ref().unwrap().rows.clone();
    assert!(rows.len() > 1, "demo #general has several pins");
    assert!(!has_key(&rt, &format!("pin-divider-{}", rows[0].ts)));
    for m in &rows[1..] {
        let r = info(&rt, &format!("pin-row-{}", m.ts))
            .expect("the row")
            .rect;
        let line = info(&rt, &format!("pin-divider-{}", m.ts))
            .expect("a divider above the row")
            .rect;
        assert!((line[3] - 1.0).abs() < 0.01, "{line:?}");
        assert!((line[1] - r[1]).abs() < 0.01, "{line:?} {r:?}");
        assert!(line[2] >= r[2] - 0.5, "{line:?} {r:?}");
    }
}

/// Adds `n` bookmarks through the form, one at a time.
fn add_bookmarks(rt: &mut Runtime<State>, n: usize) {
    for i in 0..n {
        let want = rt.state.view_state().bookmarks.len() + 1;
        open_form(rt);
        type_text(rt, &format!("https://example.com/extra-{i}"));
        rt.click("form-input-2");
        type_text(rt, &format!("Extra {i}"));
        rt.click("form-submit");
        wait(rt, "the bookmark", |s| {
            s.view_state().bookmarks.len() == want
        });
        assert!(!has_key(rt, "form-modal"));
    }
}

#[test]
fn narrow_bar_hides_chips_behind_more() {
    let mut rt = open_general();
    // All fit: no More chip.
    assert!(!has_key(&rt, "bookmark-more"));
    add_bookmarks(&mut rt, 16);
    let all = rt.state.view_state().bookmarks.clone();
    assert_eq!(all.len(), 20);
    assert!(has_key(&rt, "bookmark-more"), "the More chip shows");
    let hidden: Vec<_> = all
        .iter()
        .filter(|b| !has_key(&rt, &format!("bookmark-{}", b.id)))
        .collect();
    assert!(!hidden.is_empty() && hidden.len() < 20);
    // The hidden ones are the tail: chips and menu split the list in order.
    assert_eq!(hidden[0].id, all[20 - hidden.len()].id);
    let bar = info(&rt, "bookmarks-bar").unwrap().rect;
    let add = info(&rt, "bookmark-add").unwrap().rect;
    assert!(
        add[0] + add[2] <= bar[0] + bar[2] + 0.5,
        "the add chip is reachable"
    );

    rt.click("bookmark-more");
    for b in all.iter() {
        let listed = has_key(&rt, &format!("bookmark-more-{}", b.id));
        assert_eq!(listed, hidden.iter().any(|h| h.id == b.id), "{}", b.title);
    }
    // Keys: Down highlights the first, Enter opens it.
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.take_url_requests(), [hidden[0].link.clone().unwrap()]);
    assert!(!has_key(&rt, "bookmark-more-menu"));

    // Clicking a listed item opens it as its chip would.
    rt.click("bookmark-more");
    let last = hidden[1];
    rt.click(&format!("bookmark-more-{}", last.id));
    assert_eq!(rt.take_url_requests(), [last.link.clone().unwrap()]);

    // A wider pane shows them all again.
    rt.set_viewport((5000.0, 800.0), 1.0);
    settle(&mut rt);
    assert!(!has_key(&rt, "bookmark-more"));
    assert!(has_key(&rt, &format!("bookmark-{}", last.id)));
}

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

fn writes(rt: &Runtime<State>) -> Vec<Command> {
    let sent = rt.state.sent_commands().iter();
    sent.filter(|c| matches!(c, Command::Bookmark(_)))
        .cloned()
        .collect()
}

/// The form of a link with an emoji: nothing to save until a field changes, and the emoji is
/// left alone unless it was changed.
#[test]
fn edit_form_sends_only_what_changed() {
    let mut rt = open_general();
    let edit = |title: &str, emoji: Option<&str>| {
        Command::Bookmark(BookmarkCommand::Edit {
            channel: GENERAL.into(),
            id: "BkDemo1".into(),
            change: BookmarkChange {
                title: title.into(),
                link: Some("https://example.com/handbook".into()),
                emoji: emoji.map(Into::into),
            },
        })
    };
    right_click(&mut rt, "bookmark-BkDemo1");
    rt.click("bookmark-edit");
    rt.click("form-submit");
    assert!(writes(&rt).is_empty());
    rt.click("form-input-2");
    type_text(&mut rt, " 2");
    rt.click("form-submit");
    assert_eq!(writes(&rt), [edit("Team handbook 2", None)]);
    wait(&mut rt, "the new name", |s| {
        s.view_state().bookmarks[0].title == "Team handbook 2"
    });
    assert!(!has_key(&rt, "form-modal"));

    right_click(&mut rt, "bookmark-BkDemo1");
    rt.click("bookmark-edit");
    rt.click("form-emoji-remove");
    rt.click("form-submit");
    assert_eq!(writes(&rt)[1], edit("Team handbook 2", Some("")));
}

#[test]
fn removing_a_folder_asks_first() {
    let mut rt = open_general();
    right_click(&mut rt, "bookmark-BkDemoDir");
    rt.click("bookmark-remove");
    settle(&mut rt);
    rt.click("bookmark-remove-confirm-cancel");
    settle(&mut rt);
    assert!(writes(&rt).is_empty());
    right_click(&mut rt, "bookmark-BkDemoDir");
    rt.click("bookmark-remove");
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        writes(&rt),
        [Command::Bookmark(BookmarkCommand::Remove {
            channel: GENERAL.into(),
            id: "BkDemoDir".into(),
        })]
    );
    wait(&mut rt, "the folder gone", |s| {
        s.view_state().bookmarks.len() == 3
    });
    assert!(!has_key(&rt, "bookmark-remove-confirm"));
}

/// Slack takes no change of an archived channel's bookmarks: they still open and copy.
#[test]
fn bookmarks_of_an_archived_channel_only_open_and_copy() {
    let mut rt = open_general();
    rt.state.edit_view(|v| {
        v.composer_bar = Some(ComposerBar::Archived(ArchivedBar {
            channel: GENERAL.into(),
            name: "general".into(),
            private: false,
            can_unarchive: true,
            unarchiving: false,
        }))
    });
    rt.invalidate();
    settle(&mut rt);
    let off = |rt: &Runtime<State>, key: &str| {
        let e = info(rt, key).unwrap_or_else(|| panic!("{key} not shown"));
        e.disabled
    };
    assert!(off(&rt, "bookmark-add"));
    // "+" also holds "Edit tabs", so only its bookmark items are off.
    rt.click("header-tab-add");
    settle(&mut rt);
    for key in ["header-add-bookmark", "header-add-folder"] {
        assert!(off(&rt, key), "{key}");
    }
    assert!(!off(&rt, "header-edit-tabs"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    right_click(&mut rt, "bookmark-BkDemo1");
    for key in ["edit", "left", "right", "remove"] {
        assert!(off(&rt, &format!("bookmark-{key}")), "{key}");
    }
    assert!(!off(&rt, "bookmark-open") && !off(&rt, "bookmark-copy"));
    press(&mut rt, Key::Escape, Mods::NONE);
    right_click(&mut rt, "bookmark-BkDemoDir");
    for key in ["edit", "add-in", "remove"] {
        assert!(off(&rt, &format!("bookmark-{key}")), "{key}");
    }
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    rt.click("bookmark-BkDemoDir");
    settle(&mut rt);
    assert!(off(&rt, "bookmark-folder-add"));
    rt.click("bookmark-folder-BkDemoDir2");
    assert_eq!(rt.take_url_requests().len(), 1);
}

/// A link in a folder has its own menu, by right click or Shift+F10, in place of the folder's.
#[test]
fn a_link_in_a_folder_opens_its_own_menu() {
    let mut rt = open_general();
    rt.click("bookmark-BkDemoDir");
    settle(&mut rt);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Function(10), Mods::SHIFT);
    settle(&mut rt);
    assert!(!has_key(&rt, "bookmark-folder-menu"));
    assert!(has_key(&rt, "bookmark-menu"));
    // The first item is highlighted: Enter opens the first link.
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.take_url_requests(), ["https://example.com/deploy"]);

    rt.click("bookmark-BkDemoDir");
    settle(&mut rt);
    right_click(&mut rt, "bookmark-folder-BkDemoDir2");
    rt.click("bookmark-remove");
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        writes(&rt),
        [Command::Bookmark(BookmarkCommand::Remove {
            channel: GENERAL.into(),
            id: "BkDemoDir2".into(),
        })]
    );
}

#[test]
fn a_failed_pinned_list_asks_again() {
    let mut rt = open_general();
    rt.click("header-pins");
    wait(&mut rt, "the pinned list", |s| {
        s.view_state()
            .pins
            .as_ref()
            .is_some_and(|p| p.status == slack_core::PinsStatus::Ready)
    });
    rt.state.edit_view(|v| {
        let p = v.pins.as_mut().expect("the pinned list");
        p.status = slack_core::PinsStatus::Failed;
        p.rows.clear();
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(has_text(&rt, "Couldn't load the pinned messages."));
    let loads = |rt: &Runtime<State>| {
        count(
            rt,
            |c| matches!(c, Command::LoadPins { channel } if channel == GENERAL),
        )
    };
    let before = loads(&rt);
    rt.click("pins-retry");
    assert_eq!(loads(&rt), before + 1);
    assert!(has_key(&rt, "pins-popover"), "the list stays open");
}

#[test]
fn a_pinned_message_that_starts_with_a_quote_previews_on_one_line() {
    let mut rt = open_general();
    rt.click("header-pins");
    wait(&mut rt, "the pinned list", |s| {
        s.view_state()
            .pins
            .as_ref()
            .is_some_and(|p| p.status == slack_core::PinsStatus::Ready)
    });
    let mut view = rt.state.view_state().clone();
    let mut pins = view.pins.clone().unwrap();
    let words = |t: &str| slack_core::Span::Text {
        text: t.into(),
        style: Default::default(),
    };
    pins.rows.truncate(1);
    std::sync::Arc::make_mut(&mut pins.rows[0]).spans = vec![
        slack_core::Span::QuoteStart,
        words("a quoted line\nand its second"),
        slack_core::Span::QuoteEnd,
        words("the answer"),
    ];
    view.pins = Some(pins);
    rt.update(|s, tx| s.wake_with(view, tx));
    settle(&mut rt);
    let card = info(&rt, "pins-popover").expect("the list").path;
    let inside: Vec<_> = (rt.elements().into_iter())
        .filter(|e| e.path.starts_with(&card))
        .collect();
    assert!(!inside.iter().any(|e| e.key.as_deref() == Some("quote-bar")));
    let preview = (inside.iter())
        .find(|e| e.text.as_deref().is_some_and(|t| t.contains("quoted")))
        .expect("the preview");
    assert!(preview.rect[3] < 30.0, "one line: {:?}", preview.rect);
    assert!(preview.text.as_deref().unwrap().contains("answer"));
}

/// Wakes the UI with its own view, message `ts` pinned as `by` says.
fn wake_pinned(rt: &mut Runtime<State>, ts: &str, by: Option<&str>) {
    let mut v = rt.state.view_state().clone();
    let row = v.messages.iter_mut().find(|m| m.ts == ts).expect("the row");
    Arc::make_mut(row).pinned_by = by.map(Into::into);
    rt.update(move |s, tx: &mut Tx| s.wake_with(v, tx));
    settle(rt);
}

/// A line that comes late above the first row in sight keeps that row's text where it is: the
/// row grows upwards. The pinner arriving changes the words only.
#[test]
fn a_late_pinned_line_keeps_the_top_row_in_place() {
    let mut rt = open_general();
    let to = rt.scroll_max_f64(LIST).unwrap().1 - 600.0;
    rt.update(|_, tx| tx.scroll_to_instant(LIST, 0.0, to as f32));
    rt.settle_all();
    settle(&mut rt);
    let [_, top, _, height] = info(&rt, LIST).expect("the list").rect;
    let messages = rt.state.view_state().messages.clone();
    let drawn = |m: &&Arc<MessageRow>| {
        info(&rt, m.key()).is_some_and(|i| {
            let [_, y, _, h] = i.rect;
            y + h > top + 1.0 && y < top + height
        })
    };
    let mut in_sight = messages.iter().filter(drawn);
    let first = in_sight.next().expect("a row in sight").clone();
    let below = in_sight.next().expect("another").key().to_string();
    let y = |rt: &Runtime<State>| info(rt, &below).expect("the row below").rect[1];
    let h = |rt: &Runtime<State>| info(rt, first.key()).expect("the first row").rect[3];
    let (was_pinned, y0, h0) = (first.pinned_by.clone(), y(&rt), h(&rt));
    let other = match was_pinned {
        Some(_) => None,
        None => Some("Pinned"),
    };
    wake_pinned(&mut rt, &first.ts, other);
    assert!((h(&rt) - h0).abs() > 10.0, "the line came or went");
    assert!((y(&rt) - y0).abs() < 0.5, "{} from {y0}", y(&rt));
    wake_pinned(&mut rt, &first.ts, was_pinned.as_deref());
    assert!((y(&rt) - y0).abs() < 0.5, "{} from {y0}", y(&rt));

    wake_pinned(&mut rt, &first.ts, Some("Pinned"));
    let h1 = h(&rt);
    wake_pinned(
        &mut rt,
        &first.ts,
        Some("Pinned by Somebody With A Very Long Display Name Indeed"),
    );
    assert!((h(&rt) - h1).abs() < 0.5, "{} from {h1}", h(&rt));
}
