//! "Delete file..." for your own file: where it is offered, the confirm, and where the focus and
//! the large view go. Headless, on demo data.

use std::sync::Arc;

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{
    ChannelTab, Command, ComposerBar, FilesCommand, MessageRow, SearchStatus, SearchTab, ViewState,
    ViewStatus,
};

use crate::clip_rig::{VIDEO, play, run, tall};
use crate::support;
use support::{
    demo_runtime_keys, demo_state, focused_key, has_key, has_text, hover, info, press, primary,
    settle, type_text, wait,
};

const DESIGN: &str = "CDEMODSN";
/// Yours, in #design: the newest picture, and the older one you sent before.
const LAST: &str = "FDEMO297I";
/// Yours: one message with a picture and `KEPT`, a zip the demo refuses to delete.
const PICTURE: &str = "FDEMO270I";
const KEPT: &str = "FDEMO270F";
/// Somebody else's picture.
const THEIRS: &str = "FDEMO294I";
const CONFIRM: &str = "file-delete-confirm";
const OK: &str = "file-delete-confirm-delete";
const CANCEL: &str = "file-delete-confirm-cancel";
const NOTE: &str = "This file was deleted.";

/// Tall, so a message with a picture and a card is all in sight.
fn design() -> Runtime<State> {
    let mut rt = Runtime::new(
        demo_state(),
        ui::view,
        (1200.0, 1600.0),
        Env::new(true, 1.0),
    );
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.state.open_channel(DESIGN);
    wait(&mut rt, "#design", |s| {
        s.view_state().selected.as_deref() == Some(DESIGN) && with(s.view_state(), LAST).is_some()
    });
    rt.invalidate();
    settle(&mut rt);
    rt
}

fn with<'a>(v: &'a ViewState, file: &str) -> Option<&'a Arc<MessageRow>> {
    v.messages
        .iter()
        .find(|m| m.files.iter().any(|f| f.id == file))
}

/// The ts of the message with `file`, scrolled into view.
fn shown(rt: &mut Runtime<State>, file: &str) -> String {
    let ts = with(rt.state.view_state(), file).expect(file).ts.clone();
    let to = ts.clone();
    rt.update(|_, tx| tx.scroll_into_view(to));
    settle(rt);
    ts
}

fn click(rt: &mut Runtime<State>, k: &str) {
    support::click(rt, k);
    settle(rt);
}

fn key(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::NONE);
    settle(rt);
}

fn message_menu(rt: &mut Runtime<State>, ts: &str) {
    hover(rt, ts);
    click(rt, &format!("more-{ts}"));
    assert!(has_key(rt, "message-menu"));
}

fn item(file: &str) -> String {
    format!("menu-delete-file-{file}")
}

fn deletes(rt: &Runtime<State>) -> Vec<String> {
    (rt.state.sent_commands().iter())
        .filter_map(|c| match c {
            Command::Files(FilesCommand::Delete { id }) => Some(id.clone()),
            _ => None,
        })
        .collect()
}

/// The centre press on the picture `file` of the list.
fn open_viewer(rt: &mut Runtime<State>, file: &str) {
    shown(rt, file);
    let preview = format!("preview-{file}");
    let r = info(rt, &preview).expect("the preview").rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + 20.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
    assert_eq!(rt.state.viewer_file(), Some(file));
}

fn delete_in_viewer(rt: &mut Runtime<State>) {
    click(rt, "viewer-more");
    click(rt, "viewer-menu-delete");
    assert!(has_key(rt, CONFIRM));
}

#[test]
fn the_message_menu_offers_only_your_own_files_by_name_when_there_are_several() {
    let mut rt = design();
    let ts = shown(&mut rt, LAST);
    message_menu(&mut rt, &ts);
    assert!(has_key(&rt, &item(LAST)) && has_text(&rt, "Delete file..."));
    key(&mut rt, Key::Escape);
    let two = shown(&mut rt, KEPT);
    message_menu(&mut rt, &two);
    for (file, label) in [
        (PICTURE, "Delete portrait-270.png..."),
        (KEPT, "Delete icons-270.zip..."),
    ] {
        assert!(has_key(&rt, &item(file)) && has_text(&rt, label), "{label}");
    }
    key(&mut rt, Key::Escape);
    let theirs = shown(&mut rt, THEIRS);
    message_menu(&mut rt, &theirs);
    assert!(!has_key(&rt, &item(THEIRS)));
}

#[test]
fn cancel_and_escape_give_the_focus_back_to_the_more_button() {
    let mut rt = design();
    rt.state.record_commands();
    let ts = shown(&mut rt, LAST);
    for esc in [false, true] {
        message_menu(&mut rt, &ts);
        click(&mut rt, &item(LAST));
        assert!(has_text(
            &rt,
            "square-297.png will be removed for everyone. This cannot be undone."
        ));
        assert_eq!(focused_key(&rt).as_deref(), Some(OK));
        if esc {
            key(&mut rt, Key::Escape);
        } else {
            click(&mut rt, CANCEL);
        }
        assert!(!has_key(&rt, CONFIRM));
        assert_eq!(focused_key(&rt), Some(format!("more-{ts}")));
    }
    assert_eq!(deletes(&rt), Vec::<String>::new());
}

#[test]
fn deleting_from_a_message_drops_the_file_and_focuses_the_message() {
    let mut rt = design();
    let ts = shown(&mut rt, LAST);
    message_menu(&mut rt, &ts);
    click(&mut rt, &item(LAST));
    key(&mut rt, Key::Enter);
    assert_eq!(rt.state.focused_message(), Some(ts.as_str()));
    wait(&mut rt, "deleted", |s| {
        s.view_state().deleted_files.contains(LAST)
    });
    settle(&mut rt);
    assert!(with(rt.state.view_state(), LAST).is_none());
    assert!(!has_key(&rt, &format!("preview-{LAST}")));
}

#[test]
fn a_message_left_with_nothing_says_so() {
    let mut rt = design();
    let ts = shown(&mut rt, LAST);
    let gone = ts.clone();
    let mut view = rt.state.view_state().clone();
    let row = view.messages.iter_mut().find(|m| m.ts == gone).unwrap();
    let row = Arc::make_mut(row);
    row.files.clear();
    row.deleted_note = Some(NOTE);
    rt.update(move |s, tx| s.wake_with(view, tx));
    settle(&mut rt);
    assert!(has_text(&rt, NOTE));
}

#[test]
fn a_refused_delete_brings_the_file_back() {
    let mut rt = design();
    let ts = shown(&mut rt, KEPT);
    let files = |s: &State| {
        let m = s.view_state().messages.iter().find(|m| m.ts == ts);
        m.map_or(0, |m| m.files.len())
    };
    message_menu(&mut rt, &ts);
    click(&mut rt, &item(KEPT));
    click(&mut rt, OK);
    wait(&mut rt, "refused", |s| {
        s.view_state().toast.is_some() && files(s) == 2
    });
    settle(&mut rt);
    assert!(rt.state.view_state().deleted_files.is_empty());
    assert!(has_key(&rt, &format!("file-{KEPT}")));
}

#[test]
fn the_confirm_lies_over_the_viewer_which_a_cancel_leaves_open() {
    let mut rt = design();
    rt.state.record_commands();
    open_viewer(&mut rt, LAST);
    for way in ["escape", "cancel", "outside"] {
        delete_in_viewer(&mut rt);
        // The arrows are the confirm's now.
        key(&mut rt, Key::Left);
        assert_eq!(rt.state.viewer_file(), Some(LAST), "{way}");
        match way {
            "escape" => key(&mut rt, Key::Escape),
            "cancel" => click(&mut rt, CANCEL),
            _ => {
                rt.pointer_move(5.0, 400.0);
                rt.pointer_down(5.0, 400.0);
                rt.pointer_up(5.0, 400.0);
                settle(&mut rt);
            }
        }
        assert!(!has_key(&rt, CONFIRM), "{way}");
        assert_eq!(rt.state.viewer_file(), Some(LAST), "{way}");
        assert_eq!(focused_key(&rt).as_deref(), Some("viewer-more"), "{way}");
    }
    assert_eq!(deletes(&rt), Vec::<String>::new());
}

#[test]
fn deleting_in_the_viewer_steps_to_the_neighbour() {
    let mut rt = design();
    open_viewer(&mut rt, LAST);
    delete_in_viewer(&mut rt);
    click(&mut rt, OK);
    assert_eq!(rt.state.viewer_file(), Some(THEIRS));
    assert_eq!(focused_key(&rt).as_deref(), Some("viewer-more"));
    wait(&mut rt, "deleted", |s| {
        s.view_state().deleted_files.contains(LAST)
    });
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(THEIRS));
    // Theirs: nothing to delete.
    click(&mut rt, "viewer-more");
    assert!(has_key(&rt, "viewer-menu-copy"));
    assert!(!has_key(&rt, "viewer-menu-delete"));
}

#[test]
fn deleting_a_picture_alone_in_the_viewer_closes_it() {
    let mut rt = design();
    let ts = with(rt.state.view_state(), LAST).unwrap().ts.clone();
    rt.state.edit_view(move |v| {
        v.messages.retain(|m| m.files.iter().any(|f| f.id == LAST));
        v.has_older = false;
    });
    rt.invalidate();
    settle(&mut rt);
    open_viewer(&mut rt, LAST);
    delete_in_viewer(&mut rt);
    click(&mut rt, OK);
    assert_eq!(rt.state.viewer_file(), None);
    assert!(!has_key(&rt, "viewer"));
    assert_eq!(rt.state.focused_message(), Some(ts.as_str()));
}

#[test]
fn a_video_deleted_from_its_viewer_closes_it() {
    // The demo has no video of yours: one of somebody's is said to be.
    let (mut rt, _players) = tall();
    play(&mut rt, VIDEO);
    run(&mut rt, 2.0);
    let ts = with(rt.state.view_state(), VIDEO).unwrap().ts.clone();
    // Alone, so there is nothing to step to.
    rt.state.edit_view(|v| {
        v.messages.retain(|m| m.files.iter().any(|f| f.id == VIDEO));
        v.has_older = false;
        for m in &mut v.messages {
            for f in &mut Arc::make_mut(m).files {
                f.can_delete = true;
            }
        }
    });
    rt.state.record_commands();
    rt.click(&format!("clip-large-{VIDEO}"));
    run(&mut rt, 1.0);
    assert_eq!(rt.state.viewer_file(), Some(VIDEO));
    delete_in_viewer(&mut rt);
    click(&mut rt, OK);
    assert_eq!(rt.state.viewer_file(), None);
    assert_eq!(deletes(&rt), [VIDEO]);
    assert_eq!(rt.state.focused_message(), Some(ts.as_str()));
}

#[test]
fn a_file_deleted_elsewhere_takes_its_confirm_along() {
    let mut rt = design();
    let ts = shown(&mut rt, LAST);
    message_menu(&mut rt, &ts);
    click(&mut rt, &item(LAST));
    let mut view = rt.state.view_state().clone();
    view.deleted_files = Arc::new([LAST.to_string()].into());
    rt.update(move |s, tx| s.wake_with(view, tx));
    settle(&mut rt);
    assert!(!has_key(&rt, CONFIRM));
}

/// The ids of the listed files of yours and of others, in order.
fn listed(rows: impl Iterator<Item = (String, bool)>) -> (Vec<String>, String, String) {
    let rows: Vec<(String, bool)> = rows.collect();
    let mine = rows.iter().find(|r| r.1).expect("one of yours").0.clone();
    let theirs = rows.iter().find(|r| !r.1).expect("one of theirs").0.clone();
    (rows.into_iter().map(|r| r.0).collect(), mine, theirs)
}

fn right_click(rt: &mut Runtime<State>, k: &str) {
    let r = info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect;
    let (x, y) = (r[0] + 40.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

/// Both menus of a list row: offered for yours alone, Cancel returns to its More button, and the
/// delete goes on to the row beside it.
fn row_menus(rt: &mut Runtime<State>, ids: &[String], mine: &str, theirs: &str) {
    let row = |id: &str| format!("file-row-{id}");
    hover(rt, &row(theirs));
    if has_key(rt, &format!("{}-more", row(theirs))) {
        click(rt, &format!("{}-more", row(theirs)));
        assert!(!has_key(rt, "row-action-delete"));
        key(rt, Key::Escape);
    }
    hover(rt, &row(mine));
    click(rt, &format!("{}-more", row(mine)));
    click(rt, "row-action-delete");
    key(rt, Key::Escape);
    assert_eq!(focused_key(rt), Some(format!("{}-more", row(mine))));
    right_click(rt, &row(mine));
    click(rt, "row-action-delete");
    click(rt, OK);
    let at = ids.iter().position(|i| i == mine).unwrap();
    let beside = ids.get(at + 1).or_else(|| ids.get(at.wrapping_sub(1)));
    assert_eq!(focused_key(rt), beside.map(|i| row(i)));
    wait(rt, "deleted", |s| {
        s.view_state().deleted_files.contains(mine)
    });
    settle(rt);
    assert!(!has_key(rt, &row(mine)));
}

#[test]
fn the_files_view_offers_it_for_your_own_files() {
    let mut rt = demo_runtime_keys();
    click(&mut rt, "rail-tile-Files");
    let files = |s: &State| {
        let view = s.view_state().view.as_ref()?;
        view.files().map(<[_]>::to_vec)
    };
    wait(&mut rt, "files", |s| {
        !s.view_state().files_bar.loading && files(s).is_some_and(|f| !f.is_empty())
    });
    settle(&mut rt);
    let rows = files(&rt.state).unwrap();
    let (ids, mine, theirs) = listed(rows.iter().map(|f| (f.id.clone(), f.can_delete)));
    row_menus(&mut rt, &ids, &mine, &theirs);
}

#[test]
fn the_channel_files_tab_offers_it_for_your_own_files() {
    let mut rt = design();
    click(&mut rt, "header-tab-files");
    wait(&mut rt, "the tab", |s| {
        let v = s.view_state();
        v.channel_tab == ChannelTab::Files
            && (v.channel_files.as_ref()).is_some_and(|f| f.status == ViewStatus::Ready)
    });
    settle(&mut rt);
    let rows = &rt.state.view_state().channel_files.as_ref().unwrap().rows;
    let files = rows.iter().filter_map(|r| match r {
        slack_core::ChannelFileRow::File(f) => Some((f.id.clone(), f.can_delete)),
        slack_core::ChannelFileRow::Link(_) => None,
    });
    let (ids, mine, theirs) = listed(files);
    row_menus(&mut rt, &ids, &mine, &theirs);
}

#[test]
fn the_search_results_offer_it_for_your_own_files() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('g'), primary());
    settle(&mut rt);
    type_text(&mut rt, "png");
    key(&mut rt, Key::Enter);
    wait(&mut rt, "results", |s| {
        let search = s.view_state().search.as_ref();
        search.is_some_and(|v| v.current().status == SearchStatus::Done)
    });
    settle(&mut rt);
    click(&mut rt, "search-tab-Files");
    let files = |s: &State| {
        let search = s.view_state().search.as_ref()?;
        (search.tab == SearchTab::Files).then(|| search.tabs.files.rows.clone())
    };
    wait(&mut rt, "results", |s| {
        files(s).is_some_and(|f| !f.is_empty())
    });
    settle(&mut rt);
    let rows = files(&rt.state).unwrap();
    let (ids, mine, theirs) = listed(rows.iter().map(|f| (f.id.clone(), f.can_delete)));
    // With a download folder a row takes a press, and so the focus.
    rt.state.edit_view(|v| v.can_download = true);
    rt.invalidate();
    settle(&mut rt);
    row_menus(&mut rt, &ids, &mine, &theirs);
}

/// The message with `file` focused by the keys alone, in the channel or in its thread.
fn focused_by_keys(rt: &mut Runtime<State>, file: &str, thread: bool) -> String {
    let ts = with(rt.state.view_state(), file).expect(file).ts.clone();
    // An empty box, so Shift+Up leaves it for the newest message.
    let up_to = |rt: &mut Runtime<State>| {
        press(rt, Key::Up, Mods::SHIFT);
        settle(rt);
        for _ in 0..40 {
            if rt.state.focused_message() == Some(ts.as_str()) {
                return;
            }
            key(rt, Key::Up);
        }
        panic!("{ts} not reached");
    };
    click(rt, "composer-input");
    press(rt, Key::Command('a'), primary());
    key(rt, Key::Backspace);
    support::pointer_away(rt);
    up_to(rt);
    if thread {
        press(rt, Key::Text("t".into()), Mods::NONE);
        wait(rt, "the thread", |s| s.view_state().thread.is_some());
        settle(rt);
        click(rt, "thread-composer-input");
        up_to(rt);
    }
    ts
}

fn keys_on(rt: &mut Runtime<State>, k: &str, with: Key) {
    let to = k.to_string();
    assert!(has_key(rt, k), "{k}");
    rt.update(move |_, tx| tx.focus(to, true));
    settle(rt);
    key(rt, with);
}

#[test]
fn a_cancel_after_the_keys_keeps_the_message_focused_without_a_hover() {
    for thread in [false, true] {
        for esc in [false, true] {
            let mut rt = design();
            // Keys keep the pointer off the rows.
            let ts = focused_by_keys(&mut rt, LAST, thread);
            let pre = if thread { "thread-" } else { "" };
            keys_on(&mut rt, &format!("{pre}more-{ts}"), Key::Text(" ".into()));
            keys_on(&mut rt, &item(LAST), Key::Text(" ".into()));
            assert!(has_key(&rt, CONFIRM), "{thread} {esc}");
            if esc {
                key(&mut rt, Key::Escape);
            } else {
                keys_on(&mut rt, CANCEL, Key::Enter);
            }
            assert!(!has_key(&rt, CONFIRM));
            let more = format!("{pre}more-{ts}");
            assert!(
                rt.state.focused_message() == Some(ts.as_str()) || focused_key(&rt) == Some(more),
                "{thread} {esc}: {:?}",
                focused_key(&rt)
            );
        }
    }
}

#[test]
fn cancelling_delete_message_with_no_box_keeps_the_message_focused() {
    let mut rt = design();
    let ts = focused_by_keys(&mut rt, LAST, false);
    rt.state.edit_view(|v| {
        v.composer_bar = Some(ComposerBar::Join(slack_core::JoinBar {
            channel: DESIGN.into(),
            name: "design".into(),
            private: false,
            joining: false,
            button_label: "Join".into(),
        }))
    });
    rt.invalidate();
    settle(&mut rt);
    key(&mut rt, Key::Delete);
    assert!(has_key(&rt, "delete-confirm-cancel"));
    key(&mut rt, Key::Escape);
    assert_eq!(rt.state.focused_message(), Some(ts.as_str()));
}

/// Deletes `id` from its row's menu and says where the focus went.
fn delete_row(rt: &mut Runtime<State>, id: &str) -> Option<String> {
    right_click(rt, &format!("file-row-{id}"));
    click(rt, "row-action-delete");
    click(rt, OK);
    focused_key(rt)
}

/// The Files view holding only the files `keep` picks.
fn files_view_of(keep: impl Fn(&mut Vec<slack_core::FileItem>)) -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    click(&mut rt, "rail-tile-Files");
    wait(&mut rt, "files", |s| {
        let view = s.view_state().view.as_ref();
        !s.view_state().files_bar.loading && view.is_some_and(|v| v.files().is_some())
    });
    settle(&mut rt);
    rt.state.edit_view(move |v| {
        let view = Arc::make_mut(v.view.as_mut().unwrap());
        if let slack_core::ViewBody::Files(files) = &mut view.body {
            keep(files);
        }
    });
    rt.invalidate();
    settle(&mut rt);
    rt
}

fn my_file(rt: &Runtime<State>) -> String {
    let view = rt.state.view_state().view.as_ref().unwrap();
    let mine = view.files().unwrap().iter().find(|f| f.can_delete);
    mine.expect("one of yours").id.clone()
}

#[test]
fn deleting_the_only_file_of_a_list_leaves_the_focus_on_its_field_or_tab() {
    let mut rt = files_view_of(|files| {
        files.retain(|f| f.can_delete);
        files.truncate(1);
    });
    let id = my_file(&rt);
    assert_eq!(delete_row(&mut rt, &id).as_deref(), Some("files-find"));

    let mut rt = design();
    click(&mut rt, "header-tab-files");
    wait(&mut rt, "the tab", |s| {
        let files = s.view_state().channel_files.as_ref();
        files.is_some_and(|f| f.status == ViewStatus::Ready)
    });
    settle(&mut rt);
    let mut only = String::new();
    rt.state.edit_view(|v| {
        let files = Arc::make_mut(v.channel_files.as_mut().unwrap());
        let rows = &mut files.rows;
        let mine = |r: &slack_core::ChannelFileRow| {
            matches!(r, slack_core::ChannelFileRow::File(f) if f.can_delete)
        };
        let at = rows.iter().position(mine).expect("one of yours");
        *rows = vec![rows[at].clone()];
        if let slack_core::ChannelFileRow::File(f) = &rows[0] {
            only = f.id.clone();
        }
    });
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(
        delete_row(&mut rt, &only).as_deref(),
        Some("header-tab-files")
    );
}

#[test]
fn a_neighbour_that_is_not_mounted_leaves_the_focus_on_the_field() {
    let mut rt = files_view_of(|files| {
        let at = files.iter().position(|f| f.can_delete).unwrap();
        let mine = files.remove(at);
        let other = files[0].clone();
        *files = vec![mine];
        files.extend((0..200).map(|i| slack_core::FileItem {
            id: format!("FMANY{i}"),
            ..other.clone()
        }));
    });
    let id = my_file(&rt);
    right_click(&mut rt, &format!("file-row-{id}"));
    click(&mut rt, "row-action-delete");
    // It and its neighbour move far down the list while the confirm is open.
    rt.state.edit_view(|v| {
        let view = Arc::make_mut(v.view.as_mut().unwrap());
        if let slack_core::ViewBody::Files(files) = &mut view.body {
            let mine = files.remove(0);
            files.insert(files.len() - 1, mine);
        }
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(
        !has_key(&rt, "file-row-FMANY199"),
        "the neighbour is not mounted"
    );
    click(&mut rt, OK);
    assert_eq!(focused_key(&rt).as_deref(), Some("files-find"));
}
