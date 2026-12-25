//! `OpenLinked`: a clicked channel mention or message link.

use crate::sync_support::*;
use slack_core::*;
use std::sync::Arc;
use tokio::sync::Semaphore;

fn open(core: &Core, channel: &str, ts: Option<&str>) {
    core.send(Command::OpenLinked {
        channel: channel.into(),
        ts: ts.map(Into::into),
        thread_ts: None,
    });
}

#[test]
fn a_channel_slack_does_not_show_says_so_and_stays_put() {
    let (core, rx) = start_demo();
    let before = core.view().selected.clone();
    open(&core, "CNOPE", None);
    let v = wait_for(&core, &rx, |v| v.toast.is_some());
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't open this channel. It may be private or deleted."
    );
    assert_eq!(v.selected, before);
}

#[test]
fn a_channel_outside_the_sidebar_opens_under_its_name() {
    let mut f = fake(AuthResult::Ok);
    f.infos.insert(
        "C9".into(),
        slack_api::ConversationInfo {
            id: "C9".into(),
            name: "elsewhere".into(),
            ..blank_info()
        },
    );
    f.full
        .insert("C9".into(), vec![api_msg("1700000000.000100", "U1", "far")]);
    let (core, rx) = ready(f);
    open(&core, "C9", Some("1700000000.000100"));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C9") && !v.messages.is_empty()
    });
    assert_eq!(v.channel_title, "#elsewhere");
    assert_eq!(v.highlight, Some(("C9".into(), "1700000000.000100".into())));
}

/// Two channels outside the sidebar, whose lookups wait for `gate`.
fn slow_links() -> (Core, std::sync::mpsc::Receiver<()>, Arc<Semaphore>) {
    let mut f = fake(AuthResult::Ok);
    for (id, name) in [("C8", "first"), ("C9", "second")] {
        let info = slack_api::ConversationInfo {
            id: id.into(),
            name: name.into(),
            ..blank_info()
        };
        f.infos.insert(id.into(), info);
    }
    let gate = Arc::new(Semaphore::new(0));
    f.info_gate = Some(gate.clone());
    let (core, rx) = ready(f);
    (core, rx, gate)
}

#[test]
fn the_link_clicked_last_wins_over_a_slower_one() {
    let (core, rx, gate) = slow_links();
    open(&core, "C8", None);
    open(&core, "C9", None);
    settle_quiet(&core, &rx);
    gate.add_permits(2);
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C9"));
    settle_quiet(&core, &rx);
    assert_eq!(core.view().selected.as_deref(), Some("C9"));
}

#[test]
fn a_view_opened_while_a_link_loads_stays() {
    for kind in [ViewKind::Threads, ViewKind::Unreads] {
        let (core, rx, gate) = slow_links();
        let before = core.view().selected.clone();
        open(&core, "C8", None);
        core.send(Command::OpenView(kind));
        settle_quiet(&core, &rx);
        gate.add_permits(1);
        settle_quiet(&core, &rx);
        let v = core.view();
        assert_eq!(v.selected, before, "{kind:?}");
        assert_eq!(v.view.as_ref().map(|d| d.kind), Some(kind), "{kind:?}");
    }
}

#[test]
fn a_search_tab_chosen_while_a_link_loads_stays() {
    let (core, rx, gate) = slow_links();
    let before = core.view().selected.clone();
    core.send(Command::Search {
        query: "x".into(),
        tab: SearchTab::Messages,
        page: 1,
    });
    settle_quiet(&core, &rx);
    open(&core, "C8", None);
    core.send(Command::SearchTab {
        tab: SearchTab::Files,
    });
    settle_quiet(&core, &rx);
    gate.add_permits(1);
    settle_quiet(&core, &rx);
    let v = core.view();
    assert_eq!(v.selected, before);
    assert_eq!(v.search.as_ref().map(|s| s.tab), Some(SearchTab::Files));
}

/// Asks for `#second`, outside the sidebar, once per entry of `asks` while its one lookup
/// runs, the channel browser open; the view when the lookup has been answered.
fn asked_while_looked_up(asks: &[Option<&str>]) -> std::sync::Arc<ViewState> {
    let mut f = fake(AuthResult::Ok);
    let info = slack_api::ConversationInfo {
        id: "C9".into(),
        name: "second".into(),
        ..blank_info()
    };
    f.infos.insert("C9".into(), info);
    let messages = [M1, M2, LATEST].map(|ts| api_msg(ts, "U1", "far"));
    f.full.insert("C9".into(), messages.to_vec());
    let gate = Arc::new(Semaphore::new(0));
    f.info_gate = Some(gate.clone());
    let (core, rx) = ready(f);
    core.send(Command::BrowseChannels {
        query: String::new(),
    });
    for ts in asks {
        open(&core, "C9", *ts);
    }
    settle_quiet(&core, &rx);
    gate.add_permits(1);
    wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C9") && !v.messages.is_empty()
    });
    settle_quiet(&core, &rx);
    core.view()
}

const M1: &str = "1700000000.000100";
const M2: &str = "1700000001.000100";
const LATEST: &str = "1700000002.000100";

#[test]
fn the_newest_link_to_a_channel_being_looked_up_wins() {
    for asks in [[Some(M1), Some(M2)], [None, Some(M2)], [Some(M1), None]] {
        let v = asked_while_looked_up(&asks);
        let target = asks[1].map(|ts| ("C9".to_string(), ts.to_string()));
        assert_eq!(v.highlight, target, "{asks:?}");
    }
}

#[test]
fn a_looked_up_channel_closes_the_browser() {
    for asks in [[Some(M1)].as_slice(), &[None]] {
        assert!(asked_while_looked_up(asks).browser.is_none(), "{asks:?}");
    }
}

const GONE: &str = "Couldn't find that message. It may be deleted.";

/// `f` with a history of #C2 that lacks the message linked to.
fn without_the_message(mut f: Fake) -> (Core, std::sync::mpsc::Receiver<()>) {
    let other = api_msg("1500000000.000100", "U1", "another");
    f.full.insert("C2".into(), vec![other]);
    ready(f)
}

#[test]
fn a_link_to_a_deleted_message_says_so_without_an_error_banner() {
    let (core, rx) = without_the_message(fake(AuthResult::Ok));
    open(&core, "C2", Some("1600000000.000100"));
    let v = wait_for(&core, &rx, |v| v.toast.is_some());
    assert_eq!(v.toast.as_ref().unwrap().text, GONE);
    assert_eq!(v.status, Status::Ready);
}

#[test]
fn a_link_to_a_deleted_thread_says_so_without_an_error_banner() {
    let mut f = fake(AuthResult::Ok);
    f.replies_error = Some("thread_not_found".into());
    let (core, rx) = without_the_message(f);
    core.send(Command::OpenLinked {
        channel: "C2".into(),
        ts: Some("1600000050.000100".into()),
        thread_ts: Some("1600000000.000100".into()),
    });
    let v = wait_for(&core, &rx, |v| v.toast.is_some());
    assert_eq!(v.toast.as_ref().unwrap().text, GONE);
    settle_quiet(&core, &rx);
    assert_eq!(core.view().status, Status::Ready);
}
