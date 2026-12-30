//! The channel's "Files and links" tab. Headless, on demo data.

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{
    ChannelFileRow, ChannelTab, Command, Doc, DocBlock, FileItem, FilesCommand, Inline, LinkItem,
    ViewStatus,
};

use crate::support;
use support::{
    channel, click, demo_runtime_keys, demo_state, focused_key, has_key, has_text, hover, info,
    press, settle, step, topmost_in, type_text, wait,
};

const LIST: &str = "message-list";

fn loaded(s: &State) -> bool {
    let v = s.view_state();
    v.channel_tab == ChannelTab::Files
        && (v.channel_files.as_ref()).is_some_and(|f| f.status == ViewStatus::Ready)
}

fn messages(s: &State) -> bool {
    s.view_state().channel_tab == ChannelTab::Messages
}

/// The tab lies over element `k`: a press there reaches the tab.
fn covered(rt: &Runtime<State>, k: &str) -> bool {
    let r = info(rt, k).unwrap().rect;
    topmost_in(rt, r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, "channel-files")
}

/// A demo window with the open conversation's messages in and `poll` wired, as the app runs.
fn start() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(ui::poll);
    rt.window_focus(true);
    wait(&mut rt, "messages", |s| !s.view_state().messages.is_empty());
    rt
}

/// Opens the tab of #general, which has files and links.
fn general_tab() -> Runtime<State> {
    let mut rt = start();
    rt.state.open_channel("CDEMOGEN");
    wait(&mut rt, "#general", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
            && !s.view_state().messages.is_empty()
    });
    open_tab(&mut rt);
    rt
}

fn open_tab(rt: &mut Runtime<State>) {
    click(rt, "header-tab-files");
    wait(rt, "the files and links", loaded);
}

fn close_tab(rt: &mut Runtime<State>) {
    click(rt, "header-tab-messages");
    wait(rt, "the messages", messages);
}

fn sent(rt: &Runtime<State>, f: impl Fn(&Command) -> bool) -> Vec<Command> {
    (rt.state.sent_commands().iter())
        .filter(|c| f(c))
        .cloned()
        .collect()
}

fn viewed(rt: &Runtime<State>) -> usize {
    (rt.state.sent_reads().iter())
        .filter(|c| matches!(c, Command::ViewedLatest { .. }))
        .count()
}

fn rows(rt: &Runtime<State>) -> &[ChannelFileRow] {
    &rt.state.view_state().channel_files.as_ref().unwrap().rows
}

fn first_link(rt: &Runtime<State>) -> LinkItem {
    rows(rt)
        .iter()
        .find_map(|r| match r {
            ChannelFileRow::Link(l) => Some(l.clone()),
            _ => None,
        })
        .expect("a link")
}

fn first_file(rt: &Runtime<State>) -> FileItem {
    rows(rt)
        .iter()
        .find_map(|r| match r {
            ChannelFileRow::File(f) => Some(f.clone()),
            _ => None,
        })
        .expect("a file")
}

fn link_key(l: &LinkItem) -> String {
    format!("link-row-{}-{}", l.ts, l.url)
}

/// Changes the tab's view, as core would publish it.
fn edit(rt: &mut Runtime<State>, f: impl Fn(&mut slack_core::ChannelFilesView)) {
    rt.state
        .edit_view(|v| f(std::sync::Arc::make_mut(v.channel_files.as_mut().unwrap())));
    rt.invalidate();
    settle(rt);
}

#[test]
fn a_row_is_one_tab_stop_with_its_actions_behind_it() {
    let mut rt = general_tab();
    let first = link_key(&first_link(&rt));
    rt.update(|_, tx| tx.focus(first.clone(), true));
    settle(&mut rt);
    press(&mut rt, Key::Tab, Mods::NONE);
    let on = focused_key(&rt).expect("an action");
    assert!(on.starts_with(&first), "{on}");
    rt.update(|_, tx| tx.focus(first.clone(), true));
    settle(&mut rt);
    press(&mut rt, Key::Down, Mods::NONE);
    let on = focused_key(&rt).expect("a row");
    assert!(on.contains("-row-") && !on.starts_with(&first), "{on}");
}

#[test]
fn the_messages_come_back_with_their_place_and_draft() {
    let mut rt = start();
    type_text(&mut rt, "half a thought");
    let end = rt.scroll_max_f64(LIST).unwrap().1;
    assert!(end > 300.0, "a list to scroll");
    rt.update(|_, tx| tx.scroll_to_instant(LIST, 0.0, (end - 300.0) as f32));
    settle(&mut rt);
    let at = rt.scroll_offset_f64(LIST).unwrap().1;
    open_tab(&mut rt);
    assert!(has_key(&rt, "channel-files-list"));
    assert!(covered(&rt, "composer-input"), "the box is out of reach");
    assert!(covered(&rt, LIST));
    close_tab(&mut rt);
    assert!(!has_key(&rt, "channel-files-list"));
    assert_eq!(rt.scroll_offset_f64(LIST).unwrap().1, at);
    assert_eq!(rt.state.composer_text(), "half a thought");
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}

#[test]
fn a_message_arriving_under_the_tab_is_not_read() {
    let mut rt = start();
    open_tab(&mut rt);
    let before = viewed(&rt);
    let rows = rt.state.view_state().messages.len();
    let conversation = channel(&rt);
    rt.state.send(Command::SendDoc {
        conversation,
        thread: None,
        doc: Doc {
            blocks: vec![DocBlock::Paragraph(vec![Inline::Text {
                text: "arrives unseen".into(),
                style: Default::default(),
            }])],
        },
        broadcast: false,
    });
    wait(&mut rt, "the message", |s| {
        s.view_state().messages.len() > rows
    });
    rt.window_focus(false);
    rt.window_focus(true);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(viewed(&rt), before);
    assert!(sent(&rt, |c| matches!(c, Command::MarkRead { .. })).is_empty());
    close_tab(&mut rt);
    assert_eq!(viewed(&rt), before + 1, "back at the bottom, it is seen");
}

#[test]
fn the_keys_of_the_box_and_the_messages_do_nothing() {
    let mut rt = start();
    open_tab(&mut rt);
    press(&mut rt, Key::Command('o'), Mods::CMD);
    assert!(rt.file_dialog().is_none(), "no upload");
    press(&mut rt, Key::Command('\\'), Mods::CMD.union(Mods::SHIFT));
    settle(&mut rt);
    assert!(!has_key(&rt, "emoji-picker"), "no reaction");
    type_text(&mut rt, "r");
    close_tab(&mut rt);
    assert_eq!(rt.state.composer_text(), "");
}

#[test]
fn more_is_asked_near_the_end_and_with_no_row_yet() {
    let loads =
        |rt: &Runtime<State>| sent(rt, |c| matches!(c, Command::LoadMoreChannelFiles)).len();
    let mut rt = general_tab();
    let file = first_file(&rt);
    edit(&mut rt, |v| {
        v.rows = (0..60)
            .map(|i| {
                let mut f = file.clone();
                f.id = format!("F{i}");
                ChannelFileRow::File(f)
            })
            .collect();
        v.more = true;
    });
    let before = loads(&rt);
    let end = rt.scroll_max_f64("channel-files-list").unwrap().1;
    rt.update(|_, tx| tx.scroll_to_instant("channel-files-list", 0.0, end as f32));
    settle(&mut rt);
    assert!(loads(&rt) > before);
    let empty = "No files or links in this conversation yet";
    edit(&mut rt, |v| v.rows.clear());
    assert!(!has_text(&rt, empty), "more may still come");
    let before = loads(&rt);
    let view = std::sync::Arc::new(rt.state.view_state().clone());
    rt.state.publish_view(view);
    assert!(loads(&rt) > before, "asked with no row");
    edit(&mut rt, |v| v.more = false);
    assert!(has_text(&rt, empty));
}

#[test]
fn a_source_that_failed_offers_retry() {
    let mut rt = general_tab();
    edit(&mut rt, |v| v.links_error = Some("Couldn't load links."));
    assert!(has_text(&rt, "Couldn't load links."));
    assert!(has_key(&rt, "channel-files-list"), "the files still show");
    click(&mut rt, "tab-links-retry");
    assert_eq!(
        sent(&rt, |c| matches!(c, Command::RetryChannelFiles)).len(),
        1
    );
    edit(&mut rt, |v| {
        v.rows.clear();
        v.more = false;
    });
    assert!(!has_text(&rt, "No files or links in this conversation yet"));
}

/// Publishes the tab with this error line for the links, as core's wake-up does.
fn links_line(rt: &mut Runtime<State>, line: Option<&'static str>) {
    let mut v = rt.state.view_state().clone();
    std::sync::Arc::make_mut(v.channel_files.as_mut().unwrap()).links_error = line;
    let before = rt.state.view_state().clone();
    rt.state.publish_view(std::sync::Arc::new(v));
    let eases = rt.state.channel_files_turned(&before);
    rt.update(|_, tx| {
        if eases {
            tx.animated();
        }
    });
}

/// The top of the list in each of `n` frames of a 60th of a second.
fn tops(rt: &mut Runtime<State>, n: usize) -> Vec<f32> {
    (0..n)
        .map(|_| {
            step(rt, 1.0 / 60.0);
            info(rt, "channel-files-list").unwrap().rect[1]
        })
        .collect()
}

#[test]
fn an_error_line_comes_and_goes_without_a_jump() {
    let mut rt = general_tab();
    rt.core_mut().enable_motion_needs_cause();
    let shut = info(&rt, "channel-files-list").unwrap().rect[1];
    let mut from = shut;
    for line in [Some("Couldn't load links."), None] {
        links_line(&mut rt, line);
        let y = tops(&mut rt, 30);
        let end = y[29];
        let way = (end - from).abs();
        assert!(way > 20.0, "it moves: {y:?}");
        // MEDIUM is 250 ms: under way at 100 ms, there at 300 ms.
        assert!(
            (y[5] - from).abs() > 2.0 && (y[5] - end).abs() > 2.0,
            "{y:?}"
        );
        assert!((y[17] - end).abs() < 0.5, "{y:?}");
        let mut last = from;
        for y in &y {
            assert!((y - last).abs() < way * 0.5, "a jump: {from} {y:?}");
            last = *y;
        }
        from = end;
    }
    assert!((from - shut).abs() < 0.5);
}

/// The messages fade out over the first half of `MEDIUM` and back in over the second.
#[test]
fn the_messages_fade_under_the_tab_and_back() {
    let mut rt = start();
    let messages_at = |rt: &Runtime<State>| info(rt, LIST).unwrap().opacity;
    assert_eq!(messages_at(&rt), 1.0);
    for tab in [ChannelTab::Files, ChannelTab::Messages] {
        rt.state.edit_view(|v| {
            v.channel_tab = tab;
        });
        rt.update(|_, tx| tx.animated());
        step(&mut rt, 0.06);
        let early = messages_at(&rt);
        step(&mut rt, 0.08);
        let half = messages_at(&rt);
        step(&mut rt, 0.12);
        let end = messages_at(&rt);
        match tab {
            ChannelTab::Files => {
                assert!(early > 0.0 && early < 1.0, "{early}");
                assert_eq!((half, end), (0.0, 0.0));
            }
            ChannelTab::Messages => {
                assert_eq!(early, 0.0, "the tab goes first");
                assert!(half < 1.0, "{half}");
                assert_eq!(end, 1.0);
            }
        }
    }
}

#[test]
fn a_link_row_follows_shares_and_jumps() {
    let mut rt = general_tab();
    let link = first_link(&rt);
    let key = link_key(&link);
    hover(&mut rt, &key);
    click(&mut rt, &format!("{key}-share"));
    settle(&mut rt);
    assert!(has_text(&rt, "Share this link"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(key.as_str()));
    rt.take_url_requests();
    click(&mut rt, &key);
    settle(&mut rt);
    let asked = format!("{:?}", rt.take_url_requests());
    assert!(asked.contains(&link.url), "{asked}");
    hover(&mut rt, &key);
    // A link cannot be downloaded: nothing offers it.
    assert!(!has_key(&rt, &format!("{key}-download")));
    click(&mut rt, &format!("{key}-more"));
    settle(&mut rt);
    assert!(!has_key(&rt, "row-action-download"));
    click(&mut rt, "row-action-jump");
    wait(&mut rt, "the messages", messages);
    assert_eq!(
        sent(&rt, |c| matches!(c, Command::JumpToMessage { .. })),
        [Command::JumpToMessage {
            channel: link.channel.clone(),
            ts: link.ts.clone(),
            thread_ts: link.thread_ts.clone(),
        }]
    );
}

#[test]
fn jump_to_a_file_returns_to_its_message() {
    let mut rt = general_tab();
    let file = first_file(&rt);
    let key = format!("file-row-{}", file.id);
    hover(&mut rt, &key);
    click(&mut rt, &format!("{key}-more"));
    settle(&mut rt);
    click(&mut rt, "row-action-jump");
    assert_eq!(
        sent(&rt, |c| matches!(
            c,
            Command::Files(FilesCommand::Jump { .. })
        )),
        [Command::Files(FilesCommand::Jump {
            id: file.id.clone(),
            channel: Some(channel(&rt)),
        })]
    );
    wait(&mut rt, "the message", |s| {
        messages(s) && s.view_state().highlight.is_some()
    });
    let (_, ts) = rt.state.view_state().highlight.clone().unwrap();
    let row = info(&rt, &ts).expect("the message row").rect;
    let list = info(&rt, LIST).unwrap().rect;
    assert!(
        row[1] >= list[1] - 1.0 && row[1] < list[1] + list[3],
        "{row:?} is out of {list:?}"
    );
}

#[test]
fn cmd_j_and_the_open_conversation_return_to_the_messages() {
    let mut rt = start();
    let conversation = channel(&rt);
    open_tab(&mut rt);
    press(&mut rt, Key::Command('j'), Mods::CMD);
    wait(&mut rt, "the messages", messages);
    let back = |c: &Command| matches!(c, Command::SetChannelTab(ChannelTab::Messages));
    assert_eq!(sent(&rt, back).len(), 1);
    open_tab(&mut rt);
    click(&mut rt, &conversation);
    wait(&mut rt, "the messages", messages);
    assert_eq!(sent(&rt, back).len(), 2);
}

#[test]
fn a_narrow_pane_has_the_tab_in_the_header_menu() {
    let mut rt = Runtime::new(demo_state(), ui::view, (320.0, 600.0), Env::new(true, 1.0));
    rt.poll = Some(ui::poll);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    wait(&mut rt, "messages", |s| !s.view_state().messages.is_empty());
    assert!(!has_key(&rt, "header-tab-files"), "not narrow enough");
    click(&mut rt, "header-kebab");
    settle(&mut rt);
    click(&mut rt, "header-menu-files");
    wait(&mut rt, "the files and links", loaded);
    assert!(has_key(&rt, "channel-files-list"));
}
