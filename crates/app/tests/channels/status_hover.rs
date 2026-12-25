//! Hovering a status emoji beside a name tells what it means, wherever the name shows. Headless,
//! on demo data: Barbara (UDEMO6) has a status, posts in #announcements and has a DM.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{
    Command, DetailsTab, EmojiRef, EphemeralRow, Loadable, MediaKey, StatusChip, ViewKind,
};
use support::{demo_runtime_keys, demo_state, hover, info, launch, press, settle, type_text, wait};

const ANNOUNCEMENTS: &str = "CDEMOANN";
const BARBARA: &str = "UDEMO6";
const BARBARA_DM: &str = "DDEMO3";
const EPHEMERAL_TS: &str = "1900000000.000100";

fn open(rt: &mut Runtime<State>, channel: &'static str) {
    rt.update(|_, tx| tx.scroll_into_view(channel.to_string()));
    settle(rt);
    rt.click(channel);
    wait(rt, "the conversation", |s| {
        s.view_state().selected.as_deref() == Some(channel)
    });
}

/// (ts, status label) of a drawn message of Barbara's that shows its header.
fn barbara_message(rt: &Runtime<State>) -> (String, String) {
    rt.state
        .view_state()
        .messages
        .iter()
        .filter(|m| m.show_header && m.author_id.as_deref() == Some(BARBARA))
        .find(|m| info(rt, &format!("author-status-{}", m.ts)).is_some())
        .map(|m| (m.ts.clone(), m.author_status.clone().unwrap().label))
        .expect("a drawn message of Barbara's with its status")
}

/// The chip at `key` says `label` to a pointer resting on it and to a screen reader.
fn says(rt: &mut Runtime<State>, place: &str, key: &str, label: &str) {
    assert!(!label.is_empty(), "{place}: no label in the view data");
    rt.pointer_move(1.0, 1.0);
    settle(rt);
    let chip = info(rt, key).unwrap_or_else(|| panic!("{place}: {key} not shown"));
    assert_eq!(chip.label.as_deref(), Some(label), "{place}");
    hover(rt, key);
    settle(rt);
    assert_eq!(rt.help_tooltip().map(|t| t.0), Some(label), "{place}");
}

#[test]
fn hovering_a_status_emoji_tells_it_in_every_place() {
    let mut rt = demo_runtime_keys();
    settle(&mut rt);

    // The sidebar's DM row.
    let sidebar = rt
        .state
        .view_state()
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| r.id == BARBARA_DM)
        .and_then(|r| r.status.clone())
        .expect("Barbara's DM has a status");
    let key = format!("status-{BARBARA_DM}");
    rt.update(|_, tx| tx.scroll_into_view(key.clone()));
    settle(&mut rt);
    says(&mut rt, "sidebar", &key, &sidebar.label);

    // A message's sender, the thread's, an ephemeral's, and the profile behind the name.
    open(&mut rt, ANNOUNCEMENTS);
    let (ts, label) = barbara_message(&rt);
    says(&mut rt, "sender", &format!("author-status-{ts}"), &label);
    hover(&mut rt, &ts);
    rt.click(&format!("reply-{ts}"));
    wait(&mut rt, "the thread", |s| {
        s.view_state()
            .thread
            .as_ref()
            .is_some_and(|t| !t.rows.is_empty())
    });
    let key = format!("author-status-thread-{ts}");
    says(&mut rt, "thread sender", &key, &label);

    let mut v = rt.state.view_state().clone();
    v.thread = None;
    let mut message = v
        .messages
        .iter()
        .find(|m| m.ts == ts)
        .map(|m| (**m).clone())
        .unwrap();
    message.ts = EPHEMERAL_TS.into();
    v.ephemerals = vec![EphemeralRow {
        id: 1,
        conversation: ANNOUNCEMENTS.into(),
        thread: None,
        message,
        rev: 0,
        busy: false,
    }];
    rt.state.publish_view(std::sync::Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    let key = format!("author-status-{EPHEMERAL_TS}");
    says(&mut rt, "ephemeral sender", &key, &label);

    rt.click(&format!("author-{ts}"));
    wait(&mut rt, "the profile", |s| s.view_state().profile.is_some());
    let label = rt.state.view_state().profile.clone().unwrap().status_label;
    says(&mut rt, "profile", "profile-status-emoji", &label);
    // Off the emoji first: Esc would close its tooltip.
    rt.pointer_move(1.0, 1.0);
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "the profile to close", |s| {
        s.view_state().profile.is_none()
    });

    // The DM's header.
    open(&mut rt, BARBARA_DM);
    let label = header_status(&rt).label;
    says(&mut rt, "DM header", "header-status", &label);

    // The DMs view.
    let shift_cmd = Mods {
        shift: true,
        ..Mods::CMD
    };
    press(&mut rt, Key::Command('k'), shift_cmd);
    wait(&mut rt, "the DMs view", |s| {
        s.view_state()
            .side
            .as_ref()
            .is_some_and(|d| d.kind == ViewKind::Dms && !d.dms().is_empty())
    });
    let key = format!("dm-status-{BARBARA_DM}");
    rt.update(|_, tx| tx.scroll_into_view(format!("dm-row-{BARBARA_DM}")));
    settle(&mut rt);
    let label = rt
        .state
        .view_state()
        .side
        .as_ref()
        .and_then(|d| d.dms().iter().find(|r| r.id == BARBARA_DM))
        .and_then(|r| r.status.clone())
        .expect("a status in the DMs view")
        .label;
    says(&mut rt, "DMs view", &key, &label);

    // The row still opens its conversation through the chip.
    rt.click(&key);
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::OpenChannel(BARBARA_DM.into()))
    );
}

#[test]
fn hovering_a_status_emoji_in_the_members_list_tells_it() {
    let mut rt = demo_runtime_keys();
    settle(&mut rt);
    open(&mut rt, ANNOUNCEMENTS);
    rt.click("header-name");
    wait(&mut rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.loaded)
    });
    rt.click("details-tab-members");
    wait(&mut rt, "the members", |s| {
        s.view_state().details.as_ref().is_some_and(|d| {
            d.tab == DetailsTab::Members
                && matches!(&d.members, Loadable::Ready(r) if !r.is_empty())
        })
    });
    // The demo's channel members have no status: one gets one.
    let label = "In a meeting \u{b7} Until 15:30";
    let mut v = rt.state.view_state().clone();
    let Some(Loadable::Ready(rows)) = v.details.as_mut().map(|d| &mut d.members) else {
        panic!("the members");
    };
    let user = rows[1].user.clone();
    rows[1].status = Some(StatusChip {
        emoji: EmojiRef {
            name: "calendar".into(),
            unicode: Some("\u{1f4c5}".into()),
            custom: None,
        },
        label: label.into(),
    });
    rt.state.publish_view(std::sync::Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    let key = format!("member-status-{user}");
    rt.update(|_, tx| tx.scroll_into_view(key.clone()));
    settle(&mut rt);
    says(&mut rt, "members list", &key, label);
}

/// The demo's pinned author with a status, who also writes messages a search finds.
const STATUS_AUTHOR: &str = "UDEMO2";

#[test]
fn a_search_message_row_shows_the_author_status() {
    let mut rt = demo_runtime_keys();
    settle(&mut rt);
    search(&mut rt, "deploy");
    let found = rt.state.view_state().search.clone().unwrap();
    let (key, label) = found
        .tabs
        .messages
        .rows
        .iter()
        .find_map(|r| {
            let c = r.author_status.as_ref()?;
            let key = format!("sr-status-{}-{}", r.channel_id, r.ts);
            info(&rt, &key).map(|_| (key, c.label.clone()))
        })
        .expect("a drawn result by someone with a status");
    says(&mut rt, "search message", &key, &label);
}

#[test]
fn a_search_person_row_shows_the_status() {
    let mut rt = demo_runtime_keys();
    settle(&mut rt);
    search(&mut rt, "knuth");
    rt.click("search-tab-People");
    wait(&mut rt, "people", |s| {
        s.view_state()
            .search
            .as_ref()
            .is_some_and(|v| !v.tabs.people.rows.is_empty())
    });
    settle(&mut rt);
    let found = rt.state.view_state().search.clone().unwrap();
    let person = &found.tabs.people.rows[0];
    let label = person.status.clone().expect("a status").label;
    let key = format!("sr-person-status-{}", person.id);
    says(&mut rt, "search person", &key, &label);
}

#[test]
fn a_pinned_row_shows_the_author_status() {
    let mut rt = demo_runtime_keys();
    settle(&mut rt);
    open(&mut rt, "CDEMOGEN");
    wait(&mut rt, "the pins", |s| {
        !s.view_state().bookmarks.is_empty()
    });
    settle(&mut rt);
    rt.click("header-pins");
    wait(&mut rt, "the pinned list", |s| {
        s.view_state()
            .pins
            .as_ref()
            .is_some_and(|p| p.status == slack_core::PinsStatus::Ready)
    });
    settle(&mut rt);
    let rows = rt.state.view_state().pins.clone().unwrap().rows;
    let row = rows
        .iter()
        .find(|m| m.author_id.as_deref() == Some(STATUS_AUTHOR))
        .expect("a pin by someone with a status");
    let label = row.author_status.clone().unwrap().label;
    says(&mut rt, "pins", &format!("pin-status-{}", row.ts), &label);
}

#[test]
fn an_at_row_shows_the_status() {
    let mut rt = demo_runtime_keys();
    settle(&mut rt);
    rt.click("composer-input");
    press(&mut rt, Key::Command('a'), Mods::CMD);
    type_text(&mut rt, "@dennis");
    settle(&mut rt);
    let ac = rt.state.autocomplete_list().expect("the list");
    let row = &ac.rows()[0];
    let label = row.status.clone().expect("a status").label;
    let key = format!("ac-status-{}", row.key);
    says(&mut rt, "@ list", &key, &label);
    // The name alone goes into the message.
    press(&mut rt, Key::Enter, Mods::NONE);
    assert!(!rt.state.composer_text().contains("palm"));
}

fn search(rt: &mut Runtime<State>, query: &str) {
    press(rt, Key::Command('g'), Mods::CMD);
    type_text(rt, query);
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, "results", |s| {
        s.view_state()
            .search
            .as_ref()
            .is_some_and(|v| v.current().status == slack_core::SearchStatus::Done)
    });
    settle(rt);
}

fn header_status(rt: &Runtime<State>) -> StatusChip {
    rt.state
        .view_state()
        .header()
        .and_then(|h| h.status)
        .expect("the header has a status")
}

/// A custom emoji as a DM partner's status is its image in the header, never its `:name:`.
#[test]
fn a_custom_status_emoji_in_the_header_is_an_image() {
    let mut rt = launch(demo_state(), false);
    rt.state
        .set_image_cache(rune::ImageCache::new(std::sync::Arc::new(|| {})));
    settle(&mut rt);
    open(&mut rt, BARBARA_DM);
    let mut v = rt.state.view_state().clone();
    let row = v
        .sections
        .iter_mut()
        .flat_map(|s| s.rows.iter_mut())
        .find(|r| r.id == BARBARA_DM)
        .expect("Barbara's DM row");
    row.status = Some(StatusChip {
        emoji: EmojiRef {
            name: "demo-dance".into(),
            unicode: None,
            custom: Some(MediaKey("demo:emoji-demo-dance".into())),
        },
        label: "Dancing".into(),
    });
    rt.state.publish_view(std::sync::Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    let chip = info(&rt, "header-status").expect("the chip");
    let drawn = rt.elements().into_iter().any(|e| {
        e.path.starts_with(&chip.path)
            && e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("emoji-image-") || k.starts_with("emoji-box-"))
    });
    assert!(drawn, "an image or its reserved box");
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(":demo-dance:")),
        "not as text"
    );
}
