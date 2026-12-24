//! Back and Forward over side lists: a list entry remembers the conversation beside it, and every
//! step changes what shows.

use super::*;

const LISTS: [ViewKind; 3] = [
    ViewKind::Dms,
    ViewKind::Activity(ActivityFilter::All),
    ViewKind::Later(LaterTab::InProgress),
];

/// What shows: the search page, the pane view, the side list and the conversation.
type Screen = (bool, Option<ViewKind>, Option<ViewKind>, Option<String>);

fn screen(v: &ViewState) -> Screen {
    let conv = v.selected.clone().filter(|_| v.view.is_none());
    (v.search.is_some(), shown(v), side(v), conv)
}

fn at(side: Option<ViewKind>, conv: &str) -> Screen {
    (false, None, side, Some(conv.into()))
}

impl Run {
    /// Sends Back or Forward and waits until `want` shows.
    async fn step(&self, cmd: Command, want: Screen) -> Arc<ViewState> {
        self.send(cmd);
        self.until(|v| screen(v) == want).await
    }

    async fn search_page(&self) {
        self.send(Command::Search {
            query: "x".into(),
            tab: SearchTab::Messages,
            page: 1,
        });
        self.until(|v| v.search.is_some()).await;
    }
}

#[tokio::test(start_paused = true)]
async fn back_restores_the_conversation_beside_a_side_list() {
    for kind in LISTS {
        for (first, second) in [("C1", "C2"), ("D1", "D2")] {
            let r = start().await;
            r.open(first).await;
            r.show_side(kind).await;
            // The entry shown already is beside the list: no step of its own.
            r.open(first).await;
            r.open(second).await;
            let v = r.step(Command::Back, at(Some(kind), first)).await;
            assert!(v.can_back && v.can_forward, "{kind:?}");
            let v = r.step(Command::Back, at(None, first)).await;
            assert!(!v.can_back, "{kind:?}");
            r.step(Command::Forward, at(Some(kind), first)).await;
            let v = r.step(Command::Forward, at(Some(kind), second)).await;
            assert!(!v.can_forward, "{kind:?}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn back_from_a_conversation_opened_on_a_list_shows_the_one_before_it() {
    let r = start().await;
    r.open("C1").await;
    r.show_side(ViewKind::Dms).await;
    r.open("D1").await;
    r.step(Command::Back, at(Some(ViewKind::Dms), "C1")).await;
    // The list again: nothing new shows, so no entry, and Forward stays.
    r.show_side(ViewKind::Dms).await;
    r.step(Command::Forward, at(Some(ViewKind::Dms), "D1"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn closing_a_reopened_search_over_a_list_keeps_the_result_reachable() {
    let r = start().await;
    r.open("C1").await;
    r.show_side(ViewKind::Dms).await;
    r.search_page().await;
    r.open("D1").await;
    r.send(Command::Back);
    r.until(|v| v.search.is_some()).await;
    r.send(Command::CloseSearch);
    r.until(|v| screen(v) == at(Some(ViewKind::Dms), "D1"))
        .await;
    r.open("D2").await;
    r.step(Command::Back, at(Some(ViewKind::Dms), "D1")).await;
    r.step(Command::Back, at(Some(ViewKind::Dms), "C1")).await;
    r.step(Command::Back, at(None, "C1")).await;
}

#[tokio::test(start_paused = true)]
async fn back_to_a_list_opened_with_nothing_selected_selects_nothing() {
    let r = start().await;
    assert_eq!(r.core.view().selected, None);
    r.show_side(ViewKind::Dms).await;
    let v = r.open("D1").await;
    let root = v.messages[0].ts.clone();
    r.send(Command::OpenThread {
        channel: "D1".into(),
        ts: root,
    });
    r.until(|v| v.thread.is_some()).await;
    let none = (false, None, Some(ViewKind::Dms), None);
    let v = r.step(Command::Back, none).await;
    assert!(v.messages.is_empty() && v.can_forward);
    assert!(v.thread.is_none());
    r.step(Command::Forward, at(Some(ViewKind::Dms), "D1"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn back_over_a_pane_view_on_a_side_list_restores_the_conversation() {
    let r = start().await;
    r.open("C1").await;
    r.show_side(ViewKind::Dms).await;
    r.show(ViewKind::Threads).await;
    r.open("D1").await;
    let threads = (false, Some(ViewKind::Threads), Some(ViewKind::Dms), None);
    r.step(Command::Back, threads.clone()).await;
    r.step(Command::Back, at(Some(ViewKind::Dms), "C1")).await;
    r.step(Command::Forward, threads).await;
    r.step(Command::Forward, at(Some(ViewKind::Dms), "D1"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_left_conversation_beside_a_list_is_passed_over() {
    let r = start().await;
    r.open("C2").await;
    r.open("C1").await;
    r.show_side(ViewKind::Dms).await;
    r.open("D1").await;
    r.send(Command::Leave {
        channel: "C1".into(),
    });
    r.until(|v| {
        v.sections
            .iter()
            .flat_map(|s| &s.rows)
            .all(|c| c.id != "C1")
    })
    .await;
    // The list beside the gone C1 would look as the screen does: on to C2.
    let v = r.step(Command::Back, at(None, "C2")).await;
    assert!(!v.can_back);
    // From there the list still comes back, with C2 staying beside it.
    r.step(Command::Forward, at(Some(ViewKind::Dms), "C2"))
        .await;
    r.step(Command::Forward, at(Some(ViewKind::Dms), "D1"))
        .await;
}

/// Key repeat: the next command comes before the last one's fetch has run.
#[tokio::test(start_paused = true)]
async fn quick_steps_skip_nothing() {
    let r = start().await;
    r.open("C1").await;
    r.open("C2").await;
    r.open("C1").await;
    r.send(Command::Back);
    r.send(Command::Back);
    let v = r.until(|v| !v.can_back).await;
    r.settle().await;
    assert_eq!(v.selected.as_deref(), Some("C1"));
}
