//! New message (Cmd+N, the compose icon): the To field with people chips, then Send. Headless, on
//! the main demo.

use crate::support;
use rune::{ClipboardContent, ClipboardImage, Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{
    Command, ComposerRestore, Doc, FilesCommand, NEW_MESSAGE_KEY, NewMessageOutcome,
    PLUS_NEW_MESSAGE, SlashOpen, SlashOpened,
};
use std::path::PathBuf;
use std::sync::Arc;
use support::{count, demo_runtime_keys, focused_key, has_key, press, settle, type_text, wait};

fn ready() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt
}

fn open(rt: &mut Runtime<State>) {
    press(rt, Key::Command('n'), Mods::CMD);
}

/// Types `query` in the To field, waits for core's people and picks the first with Enter.
/// Returns its id.
fn pick(rt: &mut Runtime<State>, query: &str) -> String {
    type_text(rt, query);
    // Core's answer for this query (the last one may still be on screen): someone not chipped
    // yet whose name has the query.
    let matches = |s: &State| {
        let chips = s.new_message_people().unwrap_or_default();
        let has = |n: &str| n.to_lowercase().contains(query);
        s.view_state()
            .people
            .iter()
            .find(|p| !chips.contains(&p.id) && (has(&p.name) || has(&p.second_name)))
            .map(|p| p.id.clone())
    };
    wait(rt, "the people", |s| matches(s).is_some());
    let id = rt
        .state
        .view_state()
        .people
        .iter()
        .find(|p| {
            rt.state
                .new_message_people()
                .is_some_and(|c| !c.contains(&p.id))
        })
        .map(|p| p.id.clone())
        .unwrap();
    assert!(has_key(rt, &format!("new-person-{id}")), "the dropdown row");
    press(rt, Key::Enter, Mods::NONE);
    id
}

/// The pane says it is on screen: files kept for it from the last run upload only then.
#[test]
fn an_opened_pane_says_so() {
    let mut rt = ready();
    let shown = |c: &Command| matches!(c, Command::Files(FilesCommand::NewMessageShown));
    assert_eq!(count(&rt, shown), 0);
    open(&mut rt);
    assert_eq!(count(&rt, shown), 1);
}

#[test]
fn cmd_n_opens_new_message() {
    let mut rt = ready();
    assert!(!has_key(&rt, "new-message-header"));
    open(&mut rt);
    assert!(has_key(&rt, "new-message-header"));
    assert!(has_key(&rt, "new-message-hint"), "the empty-state hint");
    assert_eq!(focused_key(&rt).as_deref(), Some("new-message-to"));
    assert!(has_key(&rt, "composer-input"), "the normal composer below");
}

#[test]
fn compose_icon_opens_new_message() {
    let mut rt = ready();
    rt.click("sidebar-compose");
    rt.frame(1.0 / 60.0);
    assert!(has_key(&rt, "new-message-header"));
    assert_eq!(focused_key(&rt).as_deref(), Some("new-message-to"));
}

#[test]
fn to_field_search_and_enter_adds_chip() {
    let mut rt = ready();
    open(&mut rt);
    type_text(&mut rt, "gr");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::PeopleSearch { query: "gr".into() })
    );
    // Enter takes the first row.
    wait(&mut rt, "the people", |s| !s.view_state().people.is_empty());
    press(&mut rt, Key::Enter, Mods::NONE);
    let id = rt.state.new_message_people().unwrap().remove(0);
    assert_eq!(rt.state.new_message_people(), Some(vec![id.clone()]));
    assert!(has_key(&rt, &format!("new-chip-{id}")));
    assert!(!has_key(&rt, "new-message-dropdown"), "the query is empty");
    // Nobody is picked twice.
    type_text(&mut rt, "gr");
    wait(&mut rt, "the people", |s| {
        s.view_state().people.iter().any(|p| p.id == id)
    });
    assert!(!has_key(&rt, &format!("new-person-{id}")));
}

#[test]
fn a_chip_follows_the_names_setting() {
    let mut rt = ready();
    open(&mut rt);
    let id = pick(&mut rt, "ada");
    let remove = |rt: &Runtime<State>| {
        let key = format!("new-chip-remove-{id}");
        let found = rt.elements().into_iter();
        let mut found = found.filter(|e| e.key.as_deref() == Some(key.as_str()));
        found.next().and_then(|e| e.label)
    };
    assert_eq!(remove(&rt).as_deref(), Some("Remove ada"));
    press(&mut rt, Key::Command(','), Mods::CMD);
    rt.click("prefs-nav-messages");
    settle(&mut rt);
    rt.click("prefs-names-full");
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "the full name", |s| {
        s.view_state().pill_names.user(&id) == Some("Ada Lovelace")
    });
    settle(&mut rt);
    assert_eq!(remove(&rt).as_deref(), Some("Remove Ada Lovelace"));
}

#[test]
fn backspace_removes_last_chip() {
    let mut rt = ready();
    open(&mut rt);
    let first = pick(&mut rt, "gr");
    let second = pick(&mut rt, "ad");
    assert_ne!(first, second);
    assert_eq!(
        rt.state.new_message_people(),
        Some(vec![first.clone(), second])
    );
    press(&mut rt, Key::Backspace, Mods::NONE);
    assert_eq!(rt.state.new_message_people(), Some(vec![first]));
}

#[test]
fn cmd_n_two_people_opens_group_dm_and_sends() {
    let mut rt = ready();
    let before = rt.state.view_state().selected.clone();
    open(&mut rt);
    let first = pick(&mut rt, "gr");
    let second = pick(&mut rt, "ad");
    rt.click("composer-input");
    type_text(&mut rt, "hello both");
    press(&mut rt, Key::Enter, Mods::NONE);
    let sent = Command::OpenDmAndSendDoc {
        users: vec![first, second],
        doc: Doc::from_mrkdwn("hello both"),
    };
    assert_eq!(count(&rt, |c| *c == sent), 1);
    wait(&mut rt, "the group DM", |s| {
        s.view_state().selected != before && s.view_state().messages.iter().any(|m| m.is_own)
    });
    assert!(!has_key(&rt, "new-message-header"), "the pane closed");
}

#[test]
fn esc_closes_new_message() {
    let mut rt = ready();
    open(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "new-message-header"));
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    // Opening a conversation closes it too.
    open(&mut rt);
    rt.click("CDEMOENG");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    assert!(!has_key(&rt, "new-message-header"));
}

/// A real file in a temp dir: the demo core reads it.
/// The guard removes it when it drops: keep it bound.
fn file() -> (tempfile::TempDir, PathBuf) {
    let (tmp, dir) = support::scratch();
    let p = dir.join("notes.txt");
    std::fs::write(&p, b"abc").unwrap();
    (tmp, p)
}

fn pending(s: &State) -> usize {
    let strip = s.view_state().pending_files.get(NEW_MESSAGE_KEY);
    strip.map_or(0, |p| p.files.len())
}

/// Picks a file through the "+" menu's dialog and waits for its tile.
fn attach(rt: &mut Runtime<State>, path: PathBuf) {
    press(rt, Key::Command('o'), Mods::CMD);
    rt.resolve_file_dialog_files(Some(vec![path])).unwrap();
    rt.frame(1.0 / 60.0);
    wait(rt, "the file", |s| pending(s) == 1);
    wait(rt, "the upload", |s| {
        let strip = s.view_state().pending_files.get(NEW_MESSAGE_KEY);
        strip.is_some_and(|p| p.files.iter().all(|f| f.progress.is_none()))
    });
    settle(rt);
}

#[test]
fn plus_menu_and_drop_attach_to_the_pane() {
    let mut rt = ready();
    open(&mut rt);
    rt.click("composer-plus");
    settle(&mut rt);
    assert!(has_key(&rt, "upload-computer"), "the channel's menu");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    let header = support::info(&rt, "new-message-header").unwrap().rect;
    let at = (header[0] + header[2] / 2.0, header[1] + header[3] / 2.0);
    let (_tmp, notes) = file();
    rt.drop_files(vec![notes], Some(at));
    rt.frame(1.0 / 60.0);
    wait(&mut rt, "the file", |s| pending(s) == 1);
}

#[test]
fn files_alone_are_sent_to_the_picked_person() {
    let mut rt = ready();
    let before = rt.state.view_state().selected.clone();
    open(&mut rt);
    let (_tmp, notes) = file();
    attach(&mut rt, notes);
    // No one to send to yet.
    rt.click("composer-send");
    let sends = |c: &Command| matches!(c, Command::OpenDmAndSendDoc { .. });
    assert_eq!(count(&rt, sends), 0);
    rt.click("new-message-to");
    pick(&mut rt, "gr");
    settle(&mut rt);
    rt.click("composer-send");
    assert_eq!(count(&rt, sends), 1);
    wait(&mut rt, "the message", |s| {
        s.view_state().selected != before
            && s.view_state().pending_files.is_empty()
            && s.view_state()
                .messages
                .iter()
                .any(|m| m.is_own && !m.files.is_empty())
    });
    assert!(!has_key(&rt, "new-message-header"), "the pane closed");
}

#[test]
fn closing_drops_the_files_as_it_drops_the_text() {
    let mut rt = ready();
    open(&mut rt);
    let (_tmp, notes) = file();
    attach(&mut rt, notes);
    // Changing who it goes to keeps them.
    rt.click("new-message-to");
    pick(&mut rt, "gr");
    press(&mut rt, Key::Backspace, Mods::NONE);
    assert_eq!(pending(&rt.state), 1);
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "the files gone", |s| pending(s) == 0);
    open(&mut rt);
    assert!(!has_key(&rt, "pending-strip"));
}

#[test]
fn switching_workspace_keeps_each_panes_files() {
    // Two demo workspaces.
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let mut rt = support::launch(state, true);
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    open(&mut rt);
    let (_tmp, notes) = file();
    attach(&mut rt, notes);
    let team = rt.state.view_state().team_id.clone();
    press(&mut rt, Key::Command('2'), Mods::CMD);
    wait(&mut rt, "the other team", |s| {
        s.view_state().team_id != team
    });
    assert_eq!(pending(&rt.state), 0);
    press(&mut rt, Key::Command('1'), Mods::CMD);
    settle(&mut rt);
    assert_eq!(rt.state.view_state().team_id, team);
    assert!(has_key(&rt, "new-message-header"));
    assert_eq!(pending(&rt.state), 1);
}

/// Core's answer to the pane's Send, published by hand: the demo never refuses an open.
fn answer(rt: &mut Runtime<State>, opened: Option<String>) {
    let mut v = rt.state.view_state().clone();
    v.new_message = Some(NewMessageOutcome {
        seq: 1,
        opened,
        refused: false,
    });
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(rt);
}

/// Picks someone, types `text` and presses Enter; returns who.
fn send(rt: &mut Runtime<State>, text: &str) -> String {
    open(rt);
    let id = pick(rt, "gr");
    rt.click("composer-input");
    type_text(rt, text);
    press(rt, Key::Enter, Mods::NONE);
    id
}

#[test]
fn a_failed_open_brings_the_closed_pane_back() {
    let mut rt = ready();
    let id = send(&mut rt, "keep me");
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(rt.state.new_message_people(), None);
    answer(&mut rt, None);
    open(&mut rt);
    assert_eq!(rt.state.new_message_people(), Some(vec![id.clone()]));
    // Its text is there to send again.
    rt.click("composer-send");
    let sent = Command::OpenDmAndSendDoc {
        users: vec![id],
        doc: Doc::from_mrkdwn("keep me"),
    };
    assert_eq!(count(&rt, |c| *c == sent), 2);
}

#[test]
fn text_typed_while_opening_goes_to_the_opened_composer() {
    let mut rt = ready();
    send(&mut rt, "one");
    type_text(&mut rt, "two");
    let channel = rt.state.view_state().selected.clone();
    answer(&mut rt, channel);
    assert!(!has_key(&rt, "new-message-header"));
    assert_eq!(rt.state.composer_text(), "two");
}

#[test]
fn a_failed_open_puts_the_sent_text_back_before_what_was_typed() {
    let mut rt = ready();
    let id = send(&mut rt, "one");
    type_text(&mut rt, "two");
    answer(&mut rt, None);
    rt.click("composer-send");
    let sent = Command::OpenDmAndSendDoc {
        users: vec![id],
        doc: Doc::from_mrkdwn("one\n\ntwo"),
    };
    assert_eq!(count(&rt, |c| *c == sent), 1);
}

#[test]
fn text_handed_over_comes_before_what_was_typed_since() {
    let mut rt = ready();
    send(&mut rt, "one");
    type_text(&mut rt, "two");
    let id = rt.state.view_state().selected.clone().unwrap();
    let mut v = rt.state.view_state().clone();
    v.new_message = Some(NewMessageOutcome {
        seq: 1,
        opened: Some(id.clone()),
        refused: false,
    });
    v.composer_restores = Arc::new(vec![ComposerRestore {
        key: id,
        text: "one".into(),
        doc: Some(Doc::from_mrkdwn("one")),
        seq: 1,
    }]);
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(rt.state.composer_text(), "one\n\ntwo");
}

#[test]
fn a_text_only_send_shows_sending() {
    let mut rt = ready();
    open(&mut rt);
    assert!(!has_key(&rt, "pending-sending"));
    pick(&mut rt, "gr");
    rt.click("composer-input");
    type_text(&mut rt, "hi");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert!(has_key(&rt, "pending-sending"));
}

#[test]
fn an_image_pastes_into_the_pane() {
    let mut rt = ready();
    open(&mut rt);
    rt.click("composer-input");
    rt.frame(1.0 / 60.0);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend([0, 0, 0, 13]);
    png.extend(b"IHDR");
    png.extend([0, 0, 0, 1, 0, 0, 0, 1]);
    let image = ClipboardImage::from_png(png).expect("a valid png header");
    rt.paste_content(ClipboardContent::new("").with_image(image));
    rt.frame(1.0 / 60.0);
    wait(&mut rt, "the image", |s| pending(s) == 1);
}

#[test]
fn a_pane_brought_back_takes_cmd_o_from_a_thread_reply() {
    let mut rt = ready();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    let messages = &rt.state.view_state().messages;
    let root = messages
        .iter()
        .find(|m| m.reply_count > 0)
        .unwrap()
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    settle(&mut rt);
    send(&mut rt, "one");
    press(&mut rt, Key::Escape, Mods::NONE);
    // The message's DM, once sent, would replace the thread.
    support::settle_frames(&mut rt);
    rt.click("thread-composer-input");
    rt.frame(1.0 / 60.0);
    assert_eq!(focused_key(&rt).as_deref(), Some("thread-composer-input"));
    // A reply has the message focus, not the reply field.
    press(&mut rt, Key::Up, Mods::SHIFT);
    support::settle_frames(&mut rt);
    assert_ne!(focused_key(&rt).as_deref(), Some("thread-composer-input"));
    open(&mut rt);
    assert_eq!(rt.state.new_message_people().map(|p| p.len()), Some(1));
    press(&mut rt, Key::Command('o'), Mods::CMD);
    let (_tmp, notes) = file();
    rt.resolve_file_dialog_files(Some(vec![notes])).unwrap();
    rt.frame(1.0 / 60.0);
    let keys: Vec<&str> = rt
        .state
        .sent_commands()
        .iter()
        .filter_map(|c| match c {
            Command::AttachFiles { key, .. } => Some(key.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(keys, [NEW_MESSAGE_KEY]);
}

/// A New message with a file and text, refused since its DM has 10 files waiting. Returns the
/// person and the DM, with another channel open and the refused pane on screen.
fn refused(rt: &mut Runtime<State>) -> (Vec<tempfile::TempDir>, String, String) {
    let before = rt.state.view_state().selected.clone();
    let person = send(rt, "hi");
    wait(rt, "the DM", |s| s.view_state().selected != before);
    settle(rt);
    let dm = rt.state.view_state().selected.clone().unwrap();
    let (mut files, paths): (Vec<_>, Vec<_>) = (0..10).map(|_| file()).unzip();
    press(rt, Key::Command('o'), Mods::CMD);
    rt.resolve_file_dialog_files(Some(paths)).unwrap();
    rt.frame(1.0 / 60.0);
    wait(rt, "the files there", |s| {
        let strip = s.view_state().pending_files.get(&dm);
        strip.is_some_and(|p| p.files.len() == 10 && p.files.iter().all(|f| f.progress.is_none()))
    });
    rt.click("CDEMOENG");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    open(rt);
    pick(rt, "gr");
    let (tmp, notes) = file();
    files.push(tmp);
    attach(rt, notes);
    rt.click("composer-input");
    type_text(rt, "keep me");
    let seq = |s: &State| s.view_state().new_message.as_ref().map(|o| o.seq);
    let last = seq(&rt.state);
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, "the refusal", |s| seq(s) != last);
    settle(rt);
    assert!(has_key(rt, "new-message-header"));
    (files, person, dm)
}

#[test]
fn a_refused_new_message_survives_leaving_the_pane() {
    let mut rt = ready();
    let (_files, person, dm) = refused(&mut rt);
    rt.click(&dm);
    wait(&mut rt, "the DM", |s| {
        s.view_state().selected.as_deref() == Some(dm.as_str())
    });
    settle(&mut rt);
    let id = rt.state.view_state().pending_files[&dm].files[0].local_id;
    rt.click(&format!("pending-remove-{id}"));
    wait(&mut rt, "one gone", |s| {
        s.view_state().pending_files[&dm].files.len() == 9
    });
    open(&mut rt);
    assert_eq!(rt.state.new_message_people(), Some(vec![person.clone()]));
    assert_eq!(pending(&rt.state), 1);
    rt.click("composer-send");
    let sent = Command::OpenDmAndSendDoc {
        users: vec![person],
        doc: Doc::from_mrkdwn("keep me"),
    };
    assert_eq!(count(&rt, |c| *c == sent), 2);
    wait(&mut rt, "handed over", |s| {
        pending(s) == 0 && s.view_state().pending_files[&dm].files.len() == 10
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "new-message-header"));
    assert_eq!(rt.state.composer_text(), "keep me");
}

#[test]
fn esc_discards_a_refused_new_message() {
    let mut rt = ready();
    let (_files, ..) = refused(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "the files gone", |s| pending(s) == 0);
    open(&mut rt);
    assert_eq!(rt.state.new_message_people(), Some(Vec::new()));
}

/// `/msg` ran in the pane and its conversation is there: what was typed and added since goes
/// along, unsent.
#[test]
fn what_is_added_while_a_command_leaves_the_pane_goes_along() {
    let mut rt = ready();
    open(&mut rt);
    let (_tmp, notes) = file();
    attach(&mut rt, notes);
    rt.click("composer-input");
    type_text(&mut rt, "and one more thing");
    let to = rt.state.view_state().selected.clone().unwrap();
    let mut v = rt.state.view_state().clone();
    v.slash_open = Some(SlashOpened {
        seq: 1,
        open: SlashOpen::LeavePane(to.clone()),
        conversation: String::new(),
        thread: None,
        window: None,
    });
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    assert!(!has_key(&rt, "new-message-header"));
    assert_eq!(rt.state.composer_text(), "and one more thing");
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    wait(&mut rt, "the file", |s| {
        let strip = s.view_state().pending_files.get(&to);
        strip.is_some_and(|p| p.files.len() == 1 && !p.sending)
    });
    assert_eq!(pending(&rt.state), 0);
}

#[test]
fn a_plus_emoji_alone_is_not_sent() {
    let mut rt = ready();
    open(&mut rt);
    pick(&mut rt, "gr");
    settle(&mut rt);
    rt.click("composer-input");
    type_text(&mut rt, "+:thumbsup:");
    settle(&mut rt);
    let text = rt.state.new_message_text().map(str::to_string);
    rt.click("composer-send");
    settle(&mut rt);
    let sends = |c: &Command| matches!(c, Command::OpenDmAndSendDoc { .. });
    assert_eq!(count(&rt, sends), 0);
    assert_eq!(rt.state.new_message_text().map(str::to_string), text);
    let said = |c: &Command| matches!(c, Command::ShowToast { text } if text == PLUS_NEW_MESSAGE);
    assert_eq!(count(&rt, said), 1);
}
