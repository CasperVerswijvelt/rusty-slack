//! The "Files and links" tab of a conversation: its two sources, live changes and when it goes
//! back to the messages.

use super::*;
use tokio::sync::mpsc::UnboundedSender;

const LIST: &str = "list 1|-|-|C1|50";
const LINKS: &str = "links has:link in:#general|1";

fn found(channel: &str, at: i64, text: &str) -> SearchMatch {
    SearchMatch {
        files: Vec::new(),
        ts: format!("{at}.000000"),
        channel_id: channel.into(),
        channel_name: None,
        is_im: false,
        is_mpim: false,
        user: Some("U1".into()),
        username: None,
        text: text.into(),
        thread_ts: None,
        me: false,
    }
}

fn link(at: i64) -> SearchMatch {
    found("C1", at, &format!("<https://a.io/{at}>"))
}

/// The ids and titles of the rows; `None` while the messages show.
fn tab(v: &ViewState) -> Option<Vec<String>> {
    let row = |r: &ChannelFileRow| match r {
        ChannelFileRow::File(f) => f.id.clone(),
        ChannelFileRow::Link(l) => l.title.clone(),
    };
    assert_eq!(
        v.channel_files.is_some(),
        v.channel_tab == ChannelTab::Files
    );
    Some(v.channel_files.as_ref()?.rows.iter().map(row).collect())
}

struct Tab {
    r: Run,
    gw: UnboundedSender<GatewayEvent>,
}

impl Tab {
    /// C1 open, with these pages behind its tab.
    async fn on(files: Vec<Vec<FileEntry>>, links: Vec<Vec<SearchMatch>>) -> Tab {
        let (gw, rx) = unbounded_channel();
        let s = Shared::default();
        *s.gateway.lock().unwrap() = Some(rx);
        *s.listed.lock().unwrap() = files;
        *s.matches.lock().unwrap() = links;
        let r = start_on(s, &[]).await;
        gw.send(GatewayEvent::Connected).unwrap();
        let t = Tab { r, gw };
        t.open("C1").await;
        t
    }

    async fn open(&self, channel: &str) {
        self.r.core.send(Command::OpenChannel(channel.into()));
        let is = |v: &ViewState| v.selected.as_deref() == Some(channel);
        self.r.until(is).await;
        self.r.settle().await;
        self.r.s.take();
    }

    fn show(&self, tab: ChannelTab) {
        self.r.core.send(Command::SetChannelTab(tab));
    }

    async fn shows(&self, rows: &[&str]) -> Arc<ChannelFilesView> {
        let is = |v: &ViewState| {
            let ready = |f: &Arc<ChannelFilesView>| f.status != ViewStatus::Loading;
            v.channel_files.as_ref().is_some_and(ready) && tab(v).unwrap() == rows
        };
        self.r.until(is).await.channel_files.clone().unwrap()
    }

    fn event(&self, e: Event) {
        self.gw.send(GatewayEvent::Event(e)).unwrap();
    }

    fn shared(&self, channel: Option<&str>) {
        self.event(Event::FileShared {
            file_id: "FNEW".into(),
            channel: channel.map(Into::into),
        });
    }

    /// The calls for the tab, after everything had the time to run.
    async fn calls(&self) -> Vec<String> {
        tokio::time::sleep(Duration::from_secs(30)).await;
        let mut calls = self.r.s.take();
        calls.retain(|c| c.starts_with("list") || c.starts_with("links"));
        calls.sort();
        calls
    }
}

#[tokio::test(start_paused = true)]
async fn the_tab_shows_files_and_links_newest_first() {
    let t = Tab::on(
        vec![vec![pdf("F1", 30), pdf("F2", 10)]],
        vec![vec![link(40), found("C2", 35, "<https://b.io>"), link(20)]],
    )
    .await;
    assert_eq!(tab(&t.r.core.view()), None);
    t.show(ChannelTab::Files);
    let v = t.shows(&["a.io/40", "F1", "a.io/20", "F2"]).await;
    assert!(!v.more && v.links_error.is_none() && v.links_note.is_none());
    let ChannelFileRow::Link(l) = &v.rows[0] else {
        panic!("a link");
    };
    assert_eq!((l.host.as_str(), l.sender.as_str()), ("a.io", "u1"));
    assert_eq!(l.date_label, "Jan 1st at 00:00");
    assert_eq!(t.calls().await, [LINKS, LIST]);
}

#[tokio::test(start_paused = true)]
async fn more_loads_the_list_that_holds_the_other_back() {
    let files = (0..30).map(|i| pdf(&format!("F{i}"), 1000 - i)).collect();
    let links = vec![(0..12).map(|i| link(2000 - i)).collect(), vec![link(5)]];
    let t = Tab::on(vec![files], links).await;
    t.show(ChannelTab::Files);
    let rows = |v: &ViewState| tab(v).unwrap_or_default().len();
    let v = t.r.until(|v| rows(v) == 12).await;
    assert!(v.channel_files.as_ref().unwrap().more);
    assert_eq!(t.calls().await, [LINKS, LIST]);
    t.r.core.send(Command::LoadMoreChannelFiles);
    let v = t.r.until(|v| rows(v) == 43).await;
    assert!(!v.channel_files.as_ref().unwrap().more);
    t.r.core.send(Command::LoadMoreChannelFiles);
    assert_eq!(t.calls().await, ["links has:link in:#general|2"]);
}

#[tokio::test(start_paused = true)]
async fn one_failed_list_leaves_the_other_and_can_be_asked_again() {
    for (call, rows, files) in [(LINKS, "F1", false), (LIST, "a.io/20", true)] {
        let t = Tab::on(vec![vec![pdf("F1", 30)]], vec![vec![link(20)]]).await;
        t.r.s.fail(call);
        t.show(ChannelTab::Files);
        let v = t.shows(&[rows]).await;
        assert_eq!(v.status, ViewStatus::Ready);
        assert_eq!(v.files_error.is_some(), files);
        assert_eq!(v.links_error.is_some(), !files);
        t.r.core.send(Command::RetryChannelFiles);
        let v = t.shows(&["F1", "a.io/20"]).await;
        assert!(v.files_error.is_none() && v.links_error.is_none());
        assert_eq!(t.calls().await.iter().filter(|c| *c == call).count(), 2);
    }
    // Both: an error in place of the list.
    let t = Tab::on(vec![vec![pdf("F1", 30)]], vec![vec![]]).await;
    t.r.s.fail(LINKS);
    t.r.s.fail(LIST);
    t.show(ChannelTab::Files);
    let v = t.shows(&[]).await;
    assert!(matches!(v.status, ViewStatus::Error(_)));
    assert!(v.files_error.is_none() && v.links_error.is_none());
}

/// The list that never came is asked again, by Retry or a live change: the rows of the other
/// stay, also those older than its answer.
#[tokio::test(start_paused = true)]
async fn asking_a_failed_list_again_hides_no_row() {
    for by_retry in [true, false] {
        let links = vec![vec![link(35)], vec![link(5)]];
        let t = Tab::on(vec![vec![pdf("F1", 30), pdf("F2", 10)]], links).await;
        t.r.s.fail(LINKS);
        t.show(ChannelTab::Files);
        t.shows(&["F1", "F2"]).await;
        t.calls().await;
        let first = t.r.s.gate(LINKS);
        let second = t.r.s.gate("links has:link in:#general|2");
        if by_retry {
            t.r.core.send(Command::RetryChannelFiles);
        } else {
            t.shared(Some("C1"));
        }
        t.r.called(LINKS).await;
        t.r.settle().await;
        let v = t.r.core.view();
        assert_eq!(tab(&v).unwrap(), ["F1", "F2"]);
        assert_eq!(v.channel_files.as_ref().unwrap().status, ViewStatus::Ready);
        first.add_permits(1);
        // Page 1 of the links ends before F1: the files under it stay.
        t.shows(&["a.io/35", "F1", "F2"]).await;
        second.add_permits(1);
        t.shows(&["a.io/35", "F1", "F2", "a.io/5"]).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_group_message_lists_files_only_and_says_so() {
    let t = Tab::on(vec![vec![pdf("F1", 30)]], vec![vec![link(20)]]).await;
    t.open("G1").await;
    t.show(ChannelTab::Files);
    let v = t.shows(&["F1"]).await;
    assert_eq!(
        v.links_note,
        Some("Links are not listed for group messages")
    );
    assert_eq!(t.calls().await, ["list 1|-|-|G1|50"]);
}

#[tokio::test(start_paused = true)]
async fn another_conversation_drops_the_late_answer_and_resets_the_tab() {
    let t = Tab::on(vec![vec![pdf("F1", 30)]], vec![vec![]]).await;
    let gate = t.r.s.gate(LIST);
    t.show(ChannelTab::Files);
    t.r.called(LIST).await;
    t.open("C2").await;
    assert_eq!(t.r.core.view().channel_tab, ChannelTab::Messages);
    *t.r.s.listed.lock().unwrap() = vec![vec![pdf("F2", 20)]];
    t.show(ChannelTab::Files);
    t.shows(&["F2"]).await;
    *t.r.s.listed.lock().unwrap() = vec![vec![pdf("F1", 30)]];
    gate.add_permits(1);
    t.r.settle().await;
    assert_eq!(tab(&t.r.core.view()).unwrap(), ["F2"]);
}

#[tokio::test(start_paused = true)]
async fn a_jump_and_a_click_on_the_open_conversation_go_back_to_the_messages() {
    let mut f = pdf("F1", 30);
    f.shares = vec![
        share("C2", "1700000300.000000"),
        share("C1", "1700000200.000000"),
    ];
    let t = Tab::on(vec![vec![f]], vec![vec![]]).await;
    let back = |v: &ViewState| v.channel_tab == ChannelTab::Messages;
    let to: [Command; 3] = [
        Command::OpenChannel("C1".into()),
        Command::JumpToUnread {
            channel: "C1".into(),
        },
        Command::Files(FilesCommand::Jump {
            id: "F1".into(),
            channel: Some("C1".into()),
        }),
    ];
    for cmd in to {
        t.show(ChannelTab::Files);
        t.shows(&["F1"]).await;
        t.r.core.send(cmd);
        t.r.until(back).await;
    }
    let want = Some(("C1".to_string(), "1700000200.000000".to_string()));
    t.r.until(|v| v.highlight == want).await;
    // The rows were kept, and a view over the tab leaves it.
    t.show(ChannelTab::Files);
    t.r.core.send(Command::OpenView(ViewKind::Unreads));
    t.r.until(|v| v.view.is_some()).await;
    t.r.core.send(Command::OpenView(ViewKind::Home));
    let v = t.r.until(|v| v.view.is_none()).await;
    assert_eq!(tab(&v).unwrap(), ["F1"]);
}

#[tokio::test(start_paused = true)]
async fn live_changes_reload_an_open_tab_once() {
    let t = Tab::on(vec![vec![pdf("F1", 30)]], vec![vec![]]).await;
    // The messages show: nothing to reload.
    t.shared(Some("C1"));
    assert_eq!(t.calls().await, Vec::<String>::new());
    t.show(ChannelTab::Files);
    t.shows(&["F1"]).await;
    t.calls().await;
    *t.r.s.listed.lock().unwrap() = vec![vec![pdf("FNEW", 50), pdf("F1", 30)]];
    // Elsewhere, or not said where.
    t.shared(Some("C2"));
    t.shared(None);
    assert_eq!(t.calls().await, Vec::<String>::new());
    t.shared(Some("C1"));
    t.event(Event::Message {
        channel: "C1".into(),
        message: Message {
            ts: "1700000900.000000".into(),
            user: Some("U1".into()),
            text: "<https://a.io>".into(),
            ..Default::default()
        },
    });
    t.shared(Some("C1"));
    t.shows(&["FNEW", "F1"]).await;
    assert_eq!(t.calls().await, [LINKS, LIST]);
    // One that comes while the reload runs is not lost.
    let gate = t.r.s.gate(LIST);
    t.shared(Some("C1"));
    t.r.called(LIST).await;
    t.shared(Some("C1"));
    t.r.settle().await;
    gate.add_permits(2);
    assert_eq!(t.calls().await, [LINKS, LINKS, LIST, LIST]);
}

#[tokio::test(start_paused = true)]
async fn a_deleted_file_leaves_the_tab_and_the_files_view() {
    let t = Tab::on(vec![vec![pdf("F1", 30), pdf("F2", 20)]], vec![vec![]]).await;
    t.show(ChannelTab::Files);
    t.shows(&["F1", "F2"]).await;
    t.r.core.send(Command::OpenView(ViewKind::Files));
    t.r.shows(&["F1", "F2"]).await;
    t.event(Event::FileDeleted {
        file_id: "F1".into(),
    });
    let v = t.r.shows(&["F2"]).await;
    assert_eq!(tab(&v).unwrap(), ["F2"]);
}

#[tokio::test(start_paused = true)]
async fn a_deleted_file_leaves_the_search() {
    let t = Tab::on(vec![vec![]], vec![vec![]]).await;
    *t.r.s.found.lock().unwrap() = vec![vec![pdf("F1", 30), pdf("F2", 20)]];
    t.r.core.send(Command::Search {
        query: "plan".into(),
        tab: SearchTab::Files,
        page: 1,
    });
    t.r.core.send(Command::RefineSearch {
        query: "plan".into(),
        sort: SearchSort::Newest,
    });
    let rows = |v: &ViewState, ids: &[&str]| {
        let rows = v.search.as_ref().map(|s| s.tabs.files.rows.clone());
        rows.is_some_and(|r| r.iter().map(|f| f.id.as_str()).eq(ids.iter().copied()))
    };
    t.r.until(|v| rows(v, &["F1", "F2"])).await;
    t.event(Event::FileDeleted {
        file_id: "F1".into(),
    });
    t.r.until(|v| rows(v, &["F2"])).await;
}

#[tokio::test(start_paused = true)]
async fn messages_under_the_tab_are_not_read() {
    let t = Tab::on(vec![vec![]], vec![vec![]]).await;
    let arrive = |ts: &str| {
        t.event(Event::Message {
            channel: "C1".into(),
            message: Message {
                ts: ts.into(),
                user: Some("U1".into()),
                text: "hi".into(),
                ..Default::default()
            },
        })
    };
    let unread = |v: &ViewState| {
        let mut rows = v.sections.iter().flat_map(|s| &s.rows);
        rows.any(|r| r.id == "C1" && r.unread)
    };
    t.show(ChannelTab::Files);
    t.shows(&[]).await;
    arrive("1700000900.000000");
    t.r.core.send(Command::ViewedLatest {
        channel: "C1".into(),
    });
    t.r.until(unread).await;
    t.calls().await;
    assert!(unread(&t.r.core.view()));
    t.show(ChannelTab::Messages);
    t.r.core.send(Command::ViewedLatest {
        channel: "C1".into(),
    });
    t.r.until(|v| !unread(v)).await;
}

#[tokio::test(start_paused = true)]
async fn the_demo_tab_lists_its_files_and_the_links_of_its_messages() {
    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, || {});
    let settle = || tokio::time::sleep(Duration::from_secs(1));
    settle().await;
    core.send(Command::OpenChannel("CDEMOGEN".into()));
    settle().await;
    core.send(Command::SetChannelTab(ChannelTab::Files));
    settle().await;
    let mut asks = 0;
    while core.view().channel_files.as_ref().unwrap().more {
        asks += 1;
        assert!(asks < 50, "it ends");
        core.send(Command::LoadMoreChannelFiles);
        settle().await;
    }
    let v = core.view().channel_files.clone().unwrap();
    assert_eq!(v.status, ViewStatus::Ready);
    let has = |f: &dyn Fn(&ChannelFileRow) -> bool| v.rows.iter().any(f);
    assert!(has(&|r| matches!(r, ChannelFileRow::File(_))));
    assert!(has(
        &|r| matches!(r, ChannelFileRow::Link(l) if l.title == "the runbook" && !l.sender.is_empty())
    ));
    assert!(has(
        &|r| matches!(r, ChannelFileRow::Link(l) if l.title == "example.com/status")
    ));
}

#[tokio::test(start_paused = true)]
async fn a_file_of_the_channel_tab_opens_as_text() {
    let t = Tab::on(vec![vec![snippet("F1", 10)]], vec![]).await;
    *t.r.s.media.lock().unwrap() = b"print(2)".to_vec();
    t.show(ChannelTab::Files);
    t.shows(&["F1"]).await;
    assert_eq!(t.r.opens_as_text("F1").await, "print(2)");
}

/// "Start me where I left off": the tab covers the messages as a view does, so the second that
/// waited for the opening reads nothing, also after a quick return.
#[tokio::test(start_paused = true)]
async fn the_tab_ends_the_mark_an_opening_waits_for() {
    let t = Tab::on(vec![vec![]], vec![vec![]]).await;
    let unread = |v: &ViewState| {
        let mut rows = v.sections.iter().flat_map(|s| &s.rows);
        rows.any(|r| r.id == "C1" && r.unread)
    };
    t.r.core.send(Command::SetChoices(Choices {
        on_view: OnView::LeftOff,
        ..Choices::default()
    }));
    t.open("C2").await;
    t.event(Event::Message {
        channel: "C1".into(),
        message: Message {
            ts: "1700000900.000000".into(),
            user: Some("U1".into()),
            text: "hi".into(),
            ..Default::default()
        },
    });
    t.r.until(unread).await;
    t.open("C1").await;
    let seen = |c: Option<&str>| t.r.core.send(Command::ConversationSeen(c.map(Into::into)));
    seen(Some("C1"));
    t.show(ChannelTab::Files);
    seen(None);
    t.show(ChannelTab::Messages);
    seen(Some("C1"));
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(unread(&t.r.core.view()));
}

#[tokio::test(start_paused = true)]
async fn a_deleted_file_in_no_list_is_told_too() {
    let t = Tab::on(vec![], vec![]).await;
    let deleted = |v: &ViewState| v.deleted_files.contains("F1");
    assert!(!deleted(&t.r.core.view()));
    t.event(Event::FileDeleted {
        file_id: "F1".into(),
    });
    t.r.until(deleted).await;
}

/// The tab in a window of its own: a late answer lands in its own window, and closing the tab in
/// one leaves the other's.
#[tokio::test(start_paused = true)]
async fn two_windows_have_a_tab_each() {
    let mut file = pdf("F1", 30);
    file.shares = vec![share("C2", "1700000030.000000")];
    let t = Tab::on(vec![vec![file]], vec![vec![]]).await;
    t.r.core
        .send(Command::Window(WindowCommand::Open("C2".into())));
    t.r.until(|v| v.extra.contains_key("C2")).await;
    let gate = t.r.s.gate(LIST);
    t.show(ChannelTab::Files);
    t.r.settle().await;
    let window = Win::Conv("C2".into());
    let show = |tab| t.r.core.send_in(&window, Command::SetChannelTab(tab));
    show(ChannelTab::Files);
    let ready = |c: &ConvView| {
        let files = c.channel_files.as_ref();
        files.is_some_and(|f| f.status != ViewStatus::Loading && f.rows.len() == 1)
    };
    let v = t.r.until(|v| ready(&v.extra["C2"])).await;
    assert!(!ready(&v.open));
    // The file is in this window's list only, and its message shows in this window.
    let jump = FilesCommand::Jump {
        id: "F1".into(),
        channel: Some("C2".into()),
    };
    t.r.core.send_in(&window, Command::Files(jump));
    t.r.until(|v| v.extra["C2"].channel_files.is_none()).await;
    assert!(!t.r.s.take().contains(&"info F1".to_string()));
    let v = t.r.core.view();
    assert_eq!(v.selected.as_deref(), Some("C1"));
    show(ChannelTab::Files);
    t.r.until(|v| ready(&v.extra["C2"])).await;
    gate.add_permits(1);
    t.shows(&["F1"]).await;
    show(ChannelTab::Messages);
    let v = t.r.until(|v| v.extra["C2"].channel_files.is_none()).await;
    assert!(ready(&v.open));
}
