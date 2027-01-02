//! The tabs under a conversation's header: hidden and reordered on this computer, per
//! conversation. A fake source and a temporary cache; no network.

mod pins_support;

use pins_support::*;
use slack_core::HeaderTab::{Files, Messages, Pins};
use slack_core::arrange::Side;
use slack_core::*;
use slack_store::Store;

fn drawn(l: &TabLayout) -> Vec<HeaderTab> {
    l.shown(false)
}

fn hide(tab: HeaderTab) -> TabChange {
    TabChange::Show(tab, false)
}

/// Pins before Files and links.
fn swap() -> TabChange {
    TabChange::Move(Pins, Files, Side::Before)
}

#[test]
fn the_default_shows_all_three_in_order() {
    let l = TabLayout::default();
    assert_eq!(drawn(&l), [Messages, Files, Pins]);
    let rows = l.rows();
    let fixed = &rows[0];
    assert_eq!((fixed.can_hide, fixed.up, fixed.down), (false, None, None));
    assert_eq!(
        (rows[1].up, rows[1].down),
        (None, Some((Pins, Side::After)))
    );
    assert_eq!(
        (rows[2].up, rows[2].down),
        (Some((Files, Side::Before)), None)
    );
}

#[test]
fn tabs_hide_show_and_swap() {
    let mut l = TabLayout::default();
    assert!(l.apply(swap()));
    assert_eq!(drawn(&l), [Messages, Pins, Files]);
    assert!(l.apply(hide(Pins)));
    assert_eq!(drawn(&l), [Messages, Files]);
    // A hidden one keeps its place, and can be moved.
    assert_eq!(l.rows()[1].tab, Pins);
    assert!(!l.rows()[1].shown);
    assert!(l.apply(TabChange::Show(Pins, true)));
    assert_eq!(drawn(&l), [Messages, Pins, Files]);
    assert!(!l.apply(TabChange::Show(Pins, true)), "nothing changed");
}

#[test]
fn messages_stays_first_and_shown() {
    let mut l = TabLayout::default();
    for change in [
        hide(Messages),
        TabChange::Move(Messages, Pins, Side::After),
        TabChange::Move(Pins, Messages, Side::Before),
    ] {
        assert!(!l.apply(change), "{change:?}");
    }
    assert_eq!(l, TabLayout::default());
    // Right after Messages is fine.
    assert!(l.apply(TabChange::Move(Pins, Messages, Side::After)));
    assert_eq!(drawn(&l), [Messages, Pins, Files]);
}

#[test]
fn an_open_files_tab_shows_while_hidden() {
    let mut l = TabLayout::default();
    l.apply(swap());
    l.apply(hide(Files));
    assert_eq!(l.shown(true), [Messages, Pins, Files]);
    assert_eq!(l.shown(false), [Messages, Pins]);
}

#[test]
fn a_damaged_kept_value_falls_back() {
    let parsed = |v: &str| TabLayout::from_pref(v);
    for v in ["", "junk", ",,,", "-messages", "messages"] {
        assert_eq!(parsed(v), TabLayout::default(), "{v:?}");
    }
    // Unknown names are skipped, a repeat is ignored, a missing tab comes back shown.
    assert_eq!(drawn(&parsed("junk,-pins,pins")), [Messages, Files]);
    assert_eq!(drawn(&parsed("pins")), [Messages, Pins, Files]);
    for change in [swap(), hide(Files), hide(Pins)] {
        let mut l = TabLayout::default();
        l.apply(change);
        assert_eq!(parsed(&l.pref()), l, "{change:?}");
    }
}

#[test]
fn a_change_is_said() {
    let mut l = TabLayout::default();
    assert_eq!(l.said(hide(Pins)), "Pins hidden");
    assert_eq!(
        l.said(TabChange::Show(Files, true)),
        "Files and links shown"
    );
    l.apply(swap());
    assert_eq!(l.said(swap()), "Pins, 2 of 3");
}

fn change(r: &Run, channel: &str, change: TabChange) {
    r.send(Command::ChangeTabs {
        conversation: channel.into(),
        change,
    });
}

fn extra_tabs(v: &ViewState, channel: &str) -> Vec<HeaderTab> {
    drawn(&v.extra[channel].tabs)
}

#[tokio::test(start_paused = true)]
async fn a_layout_is_per_conversation_and_outlives_a_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let r = start_with(Shared::plain(), Store::open(&path).unwrap()).await;
    r.open("C1").await;
    change(&r, "C1", swap());
    change(&r, "C1", hide(Files));
    r.until(|v| drawn(&v.tabs) == [Messages, Pins]).await;
    let other = r.open("D1").await;
    assert_eq!(other.tabs, TabLayout::default());
    drop(r);

    let r = start_with(Shared::plain(), Store::open(&path).unwrap()).await;
    let v = r.open("C1").await;
    assert_eq!(drawn(&v.tabs), [Messages, Pins]);
    // Back to the default, it is kept no more.
    change(&r, "C1", TabChange::Show(Files, true));
    change(&r, "C1", TabChange::Move(Files, Pins, Side::Before));
    r.until(|v| v.tabs == TabLayout::default()).await;
    r.settle().await;
    drop(r);
    let kept = Store::open(&path).unwrap().pref("header_tabs").unwrap();
    assert_eq!(kept.as_deref(), Some("{}"));
}

#[tokio::test(start_paused = true)]
async fn a_damaged_cache_value_opens_with_the_default() {
    let store = Store::open_in_memory().unwrap();
    store.set_pref("header_tabs", "not json").unwrap();
    let r = start_with(Shared::plain(), store).await;
    assert_eq!(r.open("C1").await.tabs, TabLayout::default());
}

#[tokio::test(start_paused = true)]
async fn a_window_of_the_conversation_follows() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.send(Command::Window(WindowCommand::Open("C1".into())));
    r.until(|v| v.extra.contains_key("C1")).await;
    change(&r, "C1", hide(Pins));
    let v = r.until(|v| extra_tabs(v, "C1") == [Messages, Files]).await;
    assert_eq!(drawn(&v.tabs), [Messages, Files]);
}

#[tokio::test(start_paused = true)]
async fn hiding_the_shown_tab_goes_back_to_the_messages_in_every_window() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.send(Command::Window(WindowCommand::Open("C1".into())));
    r.until(|v| v.extra.contains_key("C1")).await;
    let files = Command::SetChannelTab(ChannelTab::Files);
    r.send(files.clone());
    r.send(Command::Window(WindowCommand::In(
        "C1".into(),
        Box::new(files.clone()),
    )));
    r.until(|v| {
        v.channel_tab == ChannelTab::Files && v.extra["C1"].channel_tab == ChannelTab::Files
    })
    .await;
    change(&r, "C1", hide(Files));
    r.until(|v| {
        v.channel_tab == ChannelTab::Messages && v.extra["C1"].channel_tab == ChannelTab::Messages
    })
    .await;
    // Asked for again, it opens.
    r.send(files);
    r.until(|v| v.channel_tab == ChannelTab::Files).await;
}
