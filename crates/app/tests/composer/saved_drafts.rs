//! "Save as draft" in the box, the saved drafts button over it and their rows under Drafts.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, Doc, DraftsCommand, SavedDraftCommand};
use support::{
    click, count, demo_runtime, has_key, has_text, hover, press, settle, type_text, wait,
    wait_synced,
};

const DM: &str = "DDEMO4";
const RANDOM: &str = "CDEMORND";

fn runtime_at(id: &str) -> Runtime<State> {
    let mut rt = demo_runtime();
    rt.poll = Some(ui::poll);
    wait_synced(&mut rt);
    rt.state.open_channel(id);
    let id = id.to_string();
    wait(&mut rt, "the conversation", move |s| {
        s.view_state().selected.as_deref() == Some(id.as_str())
    });
    settle(&mut rt);
    rt
}

fn saved(rt: &Runtime<State>, key: &str) -> Vec<(i64, String)> {
    let of = rt.state.view_state().saved_drafts.get(key);
    let of = of.map(|b| b.items.as_slice()).unwrap_or_default().iter();
    of.map(|d| (d.id, d.line.clone())).collect()
}

fn save_from_plus(rt: &mut Runtime<State>) {
    click(rt, "composer-plus");
    settle(rt);
    click(rt, "save-draft");
    settle(rt);
}

#[test]
fn save_as_draft_empties_the_box_and_open_brings_back_its_formatting() {
    let mut rt = runtime_at(RANDOM);
    assert!(!has_key(&rt, "composer-saved-drafts"));
    let doc = Doc::from_mrkdwn("*bold* for <@UDEMO1>");
    rt.state.set_composer_doc(&doc);
    settle(&mut rt);
    let held = rt.state.composer_doc();
    save_from_plus(&mut rt);
    assert_eq!(rt.state.composer_text(), "");
    assert!(rt.state.composer_focused());
    wait(&mut rt, "the button", |s| {
        s.view_state().saved_drafts.contains_key(RANDOM)
    });
    settle(&mut rt);
    assert!(has_text(&rt, "1 draft"));

    // Esc on the menu gives the box the focus back.
    click(&mut rt, "composer-saved-drafts");
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(rt.state.composer_focused());

    type_text(&mut rt, "newer");
    click(&mut rt, "composer-saved-drafts");
    settle(&mut rt);
    let id = saved(&rt, RANDOM)[0].0;
    click(&mut rt, &format!("saved-draft-{id}"));
    settle(&mut rt);
    assert_eq!(rt.state.composer_doc(), held);
    assert!(rt.state.composer_focused());
    wait(&mut rt, "the swap", |s| {
        let of = s.view_state().saved_drafts.get(RANDOM);
        of.is_some_and(|b| b.items.len() == 1 && b.items[0].line == "newer")
    });
    // The caret is at the end.
    type_text(&mut rt, "!");
    assert!(rt.state.composer_text().ends_with('!'));
}

#[test]
fn save_is_off_without_text() {
    let mut rt = runtime_at(RANDOM);
    save_from_plus(&mut rt);
    assert_eq!(count(&rt, |c| matches!(c, Command::Drafts(_))), 0);
}

#[test]
fn a_refused_save_keeps_the_text_in_the_box() {
    let mut rt = runtime_at(RANDOM);
    type_text(&mut rt, "precious");
    settle(&mut rt);
    rt.state.refuse_writes(true);
    save_from_plus(&mut rt);
    wait(&mut rt, "the text back", |s| {
        s.composer_text() == "precious"
    });
    assert!(saved(&rt, RANDOM).is_empty());
}

/// A saved draft in #random holding `text`, as the core stores it.
fn put_aside(rt: &mut Runtime<State>, text: &str) -> i64 {
    let (key, text) = (RANDOM.into(), text.into());
    let swap = SavedDraftCommand::Swap {
        key,
        text,
        open: None,
    };
    rt.state.send(Command::Drafts(DraftsCommand::Saved(swap)));
    wait(rt, "the saved draft", |s| {
        s.view_state().saved_drafts.contains_key(RANDOM)
    });
    saved(rt, RANDOM)[0].0
}

/// Also with a text the box does not hold exactly as it is stored: it keeps no list's first
/// number.
#[test]
fn a_refused_open_leaves_the_box_empty() {
    let mut rt = runtime_at(RANDOM);
    let id = put_aside(&mut rt, "\u{1}3. third");
    rt.state.refuse_writes(true);
    click(&mut rt, "composer-saved-drafts");
    settle(&mut rt);
    click(&mut rt, &format!("saved-draft-{id}"));
    wait(&mut rt, "the refusal", |s| {
        !s.view_state().draft_reverts.is_empty()
    });
    assert_eq!(rt.state.composer_text(), "");
    assert_eq!(saved(&rt, RANDOM).len(), 1);
}

/// The core refuses a swap whose saved draft is gone before the view says so.
#[test]
fn a_refused_send_from_the_list_sends_nothing() {
    let mut rt = runtime_at(RANDOM);
    let id = put_aside(&mut rt, "gone soon");
    let key = format!("saved-{id}");
    click(&mut rt, "top-drafts");
    wait(&mut rt, "the row", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.drafts().iter().any(|r| r.saved.is_some()))
    });
    hover(&mut rt, &format!("draft-open-{key}"));
    settle(&mut rt);
    let delete = SavedDraftCommand::Delete { id };
    rt.state.send(Command::Drafts(DraftsCommand::Saved(delete)));
    click(&mut rt, &format!("draft-send-{key}"));
    wait(&mut rt, "the refusal", |s| {
        !s.view_state().draft_reverts.is_empty() && s.view_state().view.is_none()
    });
    let sent = count(&rt, |c| matches!(c, Command::SendDoc { .. }));
    assert_eq!(sent, 0);
}

#[test]
fn sending_a_saved_draft_from_the_list_removes_only_it() {
    let mut rt = runtime_at(RANDOM);
    click(&mut rt, "top-drafts");
    wait(&mut rt, "the drafts", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.drafts().iter().any(|r| r.saved.is_some()))
    });
    let drafts = |rt: &Runtime<State>| {
        let view = rt.state.view_state().view.as_ref();
        view.map_or_else(Vec::new, |d| d.drafts().to_vec())
    };
    let all = drafts(&rt).len();
    let row = drafts(&rt)
        .into_iter()
        .find(|r| r.text.starts_with("Should"));
    let key = row.expect("a saved draft").key;
    hover(&mut rt, &format!("draft-open-{key}"));
    settle(&mut rt);
    click(&mut rt, &format!("draft-send-{key}"));
    settle(&mut rt);
    wait(&mut rt, "the send", |s| {
        let mut sent = s.sent_commands().iter();
        sent.any(|c| matches!(c, Command::SendDoc { .. }))
    });
    settle(&mut rt);
    // The box's own draft was put aside, not sent or lost.
    wait(&mut rt, "the swap", |s| {
        let of = s.view_state().saved_drafts.get(DM);
        of.is_some_and(|b| b.items.iter().any(|d| d.line.starts_with("Lunch")))
    });
    assert_eq!(rt.state.composer_text(), "");
    click(&mut rt, "top-drafts");
    wait(&mut rt, "the drafts again", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.drafts().len() == all - 1)
    });

    // Deleting one asks first.
    let row = drafts(&rt).into_iter().find(|r| r.saved.is_some()).unwrap();
    hover(&mut rt, &format!("draft-open-{}", row.key));
    settle(&mut rt);
    click(&mut rt, &format!("draft-delete-{}", row.key));
    settle(&mut rt);
    assert!(has_text(&rt, "Delete draft?"));
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the row to go", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.drafts().len() == all - 2)
    });
}
