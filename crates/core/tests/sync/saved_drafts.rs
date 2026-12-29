//! Saved drafts: the swap with a box, the rows of the Drafts tab, and a disk that refuses.

use crate::sync_support::*;
use slack_core::*;
use slack_store::Store;

const DRAFTS: ViewKind = ViewKind::Drafts(DraftsTab::Drafts);

fn typed(key: &str, text: &str) -> Command {
    Command::SaveDraft {
        key: key.into(),
        text: text.into(),
    }
}

fn saved(command: SavedDraftCommand) -> Command {
    Command::Drafts(DraftsCommand::Saved(command))
}

fn swap(key: &str, text: &str, open: Option<i64>) -> Command {
    let (key, text) = (key.into(), text.into());
    saved(SavedDraftCommand::Swap { key, text, open })
}

fn items<'a>(v: &'a ViewState, key: &str) -> Vec<&'a str> {
    let of = v.saved_drafts.get(key).map(|b| b.items.as_slice());
    let of = of.unwrap_or_default().iter();
    of.map(|d| d.text.as_str()).collect()
}

fn on_disk(path: &std::path::Path) -> (Vec<String>, Vec<String>) {
    let store = Store::open(path).unwrap();
    let boxed = store.drafts_timed().unwrap().into_iter().map(|d| d.1);
    let kept = store.saved_drafts().unwrap().into_iter().map(|d| d.text);
    (boxed.collect(), kept.collect())
}

#[test]
fn save_and_open_move_the_text_and_no_older_write_brings_it_back() {
    let (_tmp, store, path) = file_store();
    let (core, rx) = start(store, fake(AuthResult::Ok));
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    // Still waiting out its delay when the swap comes.
    core.send(typed("C1", "**first**"));
    core.send(swap("C1", "**first**", None));
    let v = wait_for(&core, &rx, |v| v.saved_drafts.contains_key("C1"));
    assert!(!v.drafts.contains_key("C1"));
    let kept = &v.saved_drafts["C1"];
    assert_eq!(
        (kept.label.as_str(), kept.a11y.as_str()),
        ("1 draft", "1 draft, saved")
    );
    assert_eq!(kept.items[0].line, "*first*");
    core.flush_drafts();
    assert_eq!(on_disk(&path), (vec![], vec!["**first**".into()]));

    // Opening it puts the box's text aside.
    core.send(typed("C1", "second"));
    core.send(swap("C1", "second", Some(kept.items[0].id)));
    let v = wait_for(&core, &rx, |v| items(v, "C1") == ["second"]);
    assert_eq!(v.drafts["C1"], "**first**");
    core.flush_drafts();
    assert_eq!(
        on_disk(&path),
        (vec!["**first**".into()], vec!["second".into()])
    );
}

#[test]
fn two_saved_drafts_of_a_thread_survive_a_restart_and_are_listed_and_deleted() {
    let (_tmp, store, path) = file_store();
    let thread = composer_key("C1", Some(HELLO));
    {
        let (core, rx) = start(store, fake(AuthResult::Ok));
        wait_for(&core, &rx, |v| v.status == Status::Ready);
        for text in ["one", "two"] {
            core.send(typed(&thread, text));
            core.send(swap(&thread, text, None));
        }
        core.send(typed(&thread, "in the box"));
        wait_for(&core, &rx, |v| items(v, &thread).len() == 2);
        core.flush_drafts();
    }
    let (core, rx) = start(Store::open(&path).unwrap(), fake(AuthResult::Ok));
    core.send(Command::OpenView(DRAFTS));
    let rows = |v: &ViewState| {
        v.view
            .as_ref()
            .map_or_else(Vec::new, |d| d.drafts().to_vec())
    };
    let v = wait_for(&core, &rx, |v| rows(v).len() == 3);
    let mut texts: Vec<_> = rows(&v).iter().map(|r| r.text.clone()).collect();
    texts.sort();
    assert_eq!(texts, ["in the box", "one", "two"]);
    let item = v.top_items.iter().find(|t| t.title == "Drafts & sent");
    assert_eq!(item.unwrap().plain, 3);
    let row = rows(&v).into_iter().find(|r| r.text == "one").unwrap();
    assert_eq!(row.thread_ts.as_deref(), Some(HELLO));
    assert!(
        row.action_label("Delete")
            .starts_with("Delete saved draft to ")
    );
    assert_eq!(row.copy.as_deref(), Some("one"));
    let id = row.saved.unwrap().id;
    core.send(saved(SavedDraftCommand::Delete { id }));
    let v = wait_for(&core, &rx, |v| rows(v).len() == 2);
    assert_eq!(items(&v, &thread), ["two"]);
    assert_eq!(v.drafts[&thread], "in the box");
}

#[test]
fn a_refused_swap_gives_the_text_back_and_holds_a_quit() {
    let (_tmp, store, path) = file_store();
    let (core, rx) = start(store, fake(AuthResult::Ok));
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(typed("C1", "precious"));
    core.flush_drafts();
    core.refuse_writes(true);
    core.send(swap("C1", "precious", None));
    let v = wait_for(&core, &rx, |v| !v.draft_reverts.is_empty());
    let back = &v.draft_reverts[0];
    assert_eq!(
        (back.key.as_str(), back.back.as_str(), back.shown.as_str()),
        ("C1", "precious", "")
    );
    assert_eq!(items(&v, "C1"), Vec::<&str>::new());
    // Not yet back in the box, so a quit counts it.
    assert!(core.text_at_risk());
    assert_eq!(core.flush_for_quit(), 1);
    assert_eq!(on_disk(&path), (vec!["precious".into()], vec![]));
    // Typed back and told: nothing is held twice.
    core.refuse_writes(false);
    core.send(typed("C1", "precious"));
    core.send(saved(SavedDraftCommand::Reverted {
        key: "C1".into(),
        text: "precious".into(),
    }));
    assert_eq!(core.flush_for_quit(), 0);
    assert_eq!(on_disk(&path), (vec!["precious".into()], vec![]));
}
