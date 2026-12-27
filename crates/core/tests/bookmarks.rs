//! Bookmarks (D14): loaded once per channel and refreshed by events, folders with their links, and
//! your changes: their checks, shown at once, each taken back alone when Slack refuses it. A fake source and a channel-fed gateway; paused
//! tokio time, no network.

mod pins_support;

use pins_support::*;
use slack_api::Event;
use slack_core::arrange::Side;
use slack_core::*;
use std::sync::atomic::Ordering;

fn titles(v: &ViewState) -> Vec<&str> {
    v.bookmarks.iter().map(|b| b.title.as_str()).collect()
}

/// The titles in the first chip, a folder.
fn inside(v: &ViewState) -> Vec<&str> {
    let folder = &v.bookmarks[0];
    folder.children.iter().map(|b| b.title.as_str()).collect()
}

/// C1 open with the folder Dir (In, Also) and the links One and Two; Slack takes an order.
async fn opened() -> Run {
    let s = Shared::plain();
    s.bookmark_order.store(true, Ordering::SeqCst);
    *s.bookmarks.lock().unwrap() = vec![
        folder("BkD", "Dir", "a"),
        bookmark("BkI", "In", "b", Some("BkD")),
        bookmark("BkJ", "Also", "c", Some("BkD")),
        bookmark("Bk1", "One", "d", None),
        bookmark("Bk2", "Two", "e", None),
    ];
    let r = start(s).await;
    r.open("C1").await;
    r.until(|v| v.bookmarks.len() == 3).await;
    r
}

fn edit(r: &Run, id: &str, title: &str, emoji: Option<&str>) {
    r.send(Command::Bookmark(BookmarkCommand::Edit {
        channel: "C1".into(),
        id: id.into(),
        change: BookmarkChange {
            title: title.into(),
            link: None,
            emoji: emoji.map(Into::into),
        },
    }));
}

fn remove(r: &Run, id: &str) {
    r.send(Command::Bookmark(BookmarkCommand::Remove {
        channel: "C1".into(),
        id: id.into(),
    }));
}

fn shift(r: &Run, id: &str, anchor: &str, side: Side) {
    r.send(Command::Bookmark(BookmarkCommand::Move {
        channel: "C1".into(),
        id: id.into(),
        anchor: anchor.into(),
        side,
    }));
}

fn log(r: &Run) -> Vec<String> {
    r.s.bookmark_log.lock().unwrap().clone()
}

/// Past the refetch that follows a change.
async fn refetched() {
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
}

/// The toast with these words, and the bar as it was.
async fn refused(r: &Run, words: &str) {
    let v = r
        .until(|v| v.toast.as_ref().is_some_and(|t| t.text == words))
        .await;
    assert_eq!(titles(&v), ["Dir", "One", "Two"]);
    assert_eq!(inside(&v), ["In", "Also"]);
    refetched().await;
    assert_eq!(titles(&r.core.view()), ["Dir", "One", "Two"]);
}

#[tokio::test(start_paused = true)]
async fn bookmarks_load_once_per_channel_and_refresh_on_event() {
    let s = Shared::plain();
    let mut docs = bookmark("Bk1", "Docs", "a", None);
    docs.emoji = Some(":books:".into());
    let mut site = bookmark("Bk2", "Site", "b", None);
    site.icon_url = Some("https://example.com/favicon.png".into());
    *s.bookmarks.lock().unwrap() = vec![docs, site, bookmark("Bk3", "Plain", "c", None)];
    let r = start(s).await;
    r.open("C1").await;
    let v = r.until(|v| v.bookmarks.len() == 3).await;
    assert_eq!(titles(&v), ["Docs", "Site", "Plain"]);
    assert_eq!(
        v.bookmarks[0].link.as_deref(),
        Some("https://example.com/Bk1")
    );
    let Some(BookmarkIcon::Emoji(e)) = &v.bookmarks[0].icon else {
        panic!("an emoji icon: {:?}", v.bookmarks[0].icon)
    };
    assert_eq!((e.name.as_str(), e.unicode.is_some()), ("books", true));
    // A site icon goes through the image proxy.
    let Some(BookmarkIcon::Image(key)) = &v.bookmarks[1].icon else {
        panic!("an image icon: {:?}", v.bookmarks[1].icon)
    };
    assert!(key.0.starts_with("https://slack-imgs.com/"), "{key:?}");
    assert_eq!(v.bookmarks[2].icon, None);
    assert_eq!(r.s.bookmark_calls.load(Ordering::SeqCst), 1);

    // Opened again, and after another conversation: no new call for C1; D1 loads its own.
    r.send(Command::OpenChannel("D1".into()));
    r.until(|v| v.selected.as_deref() == Some("D1") && v.messages.len() == 4)
        .await;
    r.send(Command::OpenChannel("C1".into()));
    // A channel seen this run has its bar in the first view of it.
    let v = r.until(|v| v.selected.as_deref() == Some("C1")).await;
    assert_eq!(titles(&v), ["Docs", "Site", "Plain"]);
    r.until(|v| v.selected.as_deref() == Some("C1") && v.messages.len() == 4)
        .await;
    r.settle().await;
    assert_eq!(r.s.bookmark_calls.load(Ordering::SeqCst), 2);
    assert_eq!(titles(&r.core.view()), ["Docs", "Site", "Plain"]);

    // An event loads the list again; one for a channel never opened does not.
    r.s.bookmarks.lock().unwrap().remove(0);
    r.event(Event::BookmarkRemoved {
        channel: "C1".into(),
    });
    let v = r.until(|v| v.bookmarks.len() == 2).await;
    assert_eq!(titles(&v), ["Site", "Plain"]);
    assert_eq!(r.s.bookmark_calls.load(Ordering::SeqCst), 3);
    r.event(Event::BookmarkAdded {
        channel: "C9".into(),
    });
    r.settle().await;
    assert_eq!(r.s.bookmark_calls.load(Ordering::SeqCst), 3);
}

fn folder(id: &str, title: &str, rank: &str) -> slack_api::Bookmark {
    let mut b = bookmark(id, title, rank, None);
    b.kind = "local_folder".into();
    b.link = None;
    b
}

#[tokio::test(start_paused = true)]
async fn a_folder_holds_its_links_and_an_orphan_shows_on_the_bar() {
    let s = Shared::plain();
    let mut file = bookmark("Bk5", "Plan.pdf", "e", None);
    file.kind = "file".into();
    *s.bookmarks.lock().unwrap() = vec![
        folder("Bk1", "Resources", "a"),
        bookmark("Bk2", "Inside", "b", Some("Bk1")),
        bookmark("Bk3", "Top", "c", None),
        bookmark("Bk4", "Orphan", "d", Some("BkGone")),
        file,
    ];
    let r = start(s).await;
    r.open("C1").await;
    let v = r.until(|v| !v.bookmarks.is_empty()).await;
    assert_eq!(titles(&v), ["Resources", "Top", "Orphan", "Plan.pdf"]);
    let kinds: Vec<_> = v.bookmarks.iter().map(|b| (b.kind, b.editable)).collect();
    assert_eq!(
        kinds,
        [
            (BookmarkKind::Folder, true),
            (BookmarkKind::Link, true),
            (BookmarkKind::Link, true),
            (BookmarkKind::Other, false),
        ]
    );
    assert_eq!(inside(&v), ["Inside"]);
    // A folder has no link: not clickable.
    assert_eq!(v.bookmarks[0].link, None);
}

#[tokio::test(start_paused = true)]
async fn add_bookmark_rejects_non_http_links() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.settle().await;
    for (n, bad) in [
        "javascript:alert(1)",
        "ftp://example.com/file",
        "example.com",
        "file:///etc/passwd",
        "",
        "https://",
    ]
    .into_iter()
    .enumerate()
    {
        r.send(Command::Bookmark(BookmarkCommand::Add {
            channel: "C1".into(),
            folder: None,
            title: Some("x".into()),
            link: bad.into(),
            emoji: None,
        }));
        let seq = n as u64 + 1;
        let v = r
            .until(|v| v.bookmark_add.as_ref().is_some_and(|a| a.seq == seq))
            .await;
        assert!(v.bookmark_add.as_ref().unwrap().error.is_some(), "{bad:?}");
        assert!(v.bookmarks.is_empty());
    }
    assert!(r.s.bookmark_writes.lock().unwrap().is_empty());

    // http and https are fine; a blank title is the host.
    r.send(Command::Bookmark(BookmarkCommand::Add {
        channel: "C1".into(),
        folder: None,
        title: Some("  ".into()),
        link: " https://example.com/docs ".into(),
        emoji: None,
    }));
    let v = r
        .until(|v| v.bookmark_add.as_ref().is_some_and(|a| a.seq == 7))
        .await;
    assert_eq!(v.bookmark_add.as_ref().unwrap().error, None);
    assert_eq!(
        *r.s.bookmark_writes.lock().unwrap(),
        [(
            "C1".to_string(),
            "example.com".to_string(),
            "https://example.com/docs".to_string()
        )]
    );
    // Slack's answer gives it its id.
    let v = r
        .until(|v| v.bookmarks.first().is_some_and(|b| b.id == "Bk9"))
        .await;
    assert_eq!(titles(&v), ["example.com"]);
    r.send(Command::Bookmark(BookmarkCommand::Add {
        channel: "C1".into(),
        folder: None,
        title: Some("Org".into()),
        link: "http://example.org".into(),
        emoji: None,
    }));
    let v = r.until(|v| v.bookmarks.len() == 2).await;
    assert_eq!(titles(&v), ["example.com", "Org"]);
}

#[tokio::test(start_paused = true)]
async fn add_bookmark_is_optimistic_and_reverts() {
    let s = Shared::plain();
    s.add_hold.store(true, Ordering::SeqCst);
    s.add_fail.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    r.settle().await;
    r.send(Command::Bookmark(BookmarkCommand::Add {
        channel: "C1".into(),
        folder: None,
        title: Some("Docs".into()),
        link: "https://example.com/docs".into(),
        emoji: None,
    }));
    // Shown before Slack answered, and the form may close.
    let v = r.until(|v| v.bookmarks.len() == 1).await;
    assert_eq!(titles(&v), ["Docs"]);
    assert_eq!(v.bookmark_add.as_ref().unwrap().error, None);
    assert_eq!(r.s.bookmark_writes.lock().unwrap().len(), 1);
    // Refused: gone again, with a toast.
    r.s.add_release.notify_one();
    let v = r
        .until(|v| v.bookmarks.is_empty() && v.toast.is_some())
        .await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't add the bookmark. Slack had a problem. Please try again."
    );
}

#[tokio::test(start_paused = true)]
async fn bookmark_event_burst_fetches_once() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.settle().await;
    let calls = || r.s.bookmark_calls.load(Ordering::SeqCst);
    assert_eq!(calls(), 1);
    // Five events within 100 ms: one trailing fetch, 500 ms after the first.
    for _ in 0..5 {
        r.event(Event::BookmarkAdded {
            channel: "C1".into(),
        });
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(calls(), 1);
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(calls(), 2);
    // An event after that fetch makes another.
    r.event(Event::BookmarkRemoved {
        channel: "C1".into(),
    });
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    assert_eq!(calls(), 3);
}

#[tokio::test(start_paused = true)]
async fn each_refused_change_goes_back_with_the_reason() {
    let r = opened().await;
    let gate = r.s.hold_bookmark_write();
    edit(&r, "Bk1", "Uno", Some(":books:"));
    let v = r.until(|v| titles(v) == ["Dir", "Uno", "Two"]).await;
    assert!(v.bookmarks[1].icon.is_some());
    assert_eq!(v.bookmark_add.as_ref().unwrap().error, None);
    gate.send(Err("permission_denied")).unwrap();
    refused(
        &r,
        "Couldn't change the bookmark. You don't have permission to change this channel's bookmarks.",
    )
    .await;
    assert_eq!(r.core.view().bookmarks[1].icon, None);

    let gate = r.s.hold_bookmark_write();
    remove(&r, "Bk1");
    r.until(|v| titles(v) == ["Dir", "Two"]).await;
    gate.send(Err("not_in_channel")).unwrap();
    refused(
        &r,
        "Couldn't remove the bookmark. You are not in this channel.",
    )
    .await;

    // A folder goes, and comes back, with its links.
    let gate = r.s.hold_bookmark_write();
    remove(&r, "BkD");
    r.until(|v| titles(v) == ["One", "Two"]).await;
    gate.send(Err("folder_not_empty")).unwrap();
    refused(
        &r,
        "Couldn't remove the folder. It holds more than links. Empty it in Slack first.",
    )
    .await;

    let gate = r.s.hold_bookmark_write();
    shift(&r, "Bk2", "BkD", Side::Before);
    r.until(|v| titles(v) == ["Two", "Dir", "One"]).await;
    gate.send(Err("internal_error")).unwrap();
    refused(
        &r,
        "Couldn't move the bookmark. Slack had a problem. Please try again.",
    )
    .await;

    let gate = r.s.hold_bookmark_write();
    r.send(Command::Bookmark(BookmarkCommand::AddFolder {
        channel: "C1".into(),
        title: " Specs ".into(),
        emoji: None,
    }));
    r.until(|v| titles(v) == ["Dir", "One", "Two", "Specs"])
        .await;
    gate.send(Err("too_many_tabs")).unwrap();
    refused(
        &r,
        "Couldn't add the folder. A channel can have at most 15 tabs, and each folder is one.",
    )
    .await;
}

#[tokio::test(start_paused = true)]
async fn only_the_refused_one_of_two_edits_goes_back() {
    let r = opened().await;
    let gate = r.s.hold_bookmark_write();
    edit(&r, "Bk1", "Uno", None);
    r.until(|v| titles(v)[1] == "Uno").await;
    // The form sends the name it shows, which is the first edit's: not a change of this one.
    edit(&r, "Bk1", "Uno", Some(":books:"));
    edit(&r, "Bk2", "Dos", None);
    r.until(|v| v.bookmarks[1].icon.is_some() && titles(v)[2] == "Dos")
        .await;
    // One at a time.
    r.settle().await;
    assert_eq!(log(&r), ["edit Bk1 Uno"]);
    gate.send(Err("internal_error")).unwrap();
    r.until(|v| v.toast.is_some()).await;
    refetched().await;
    let v = r.core.view();
    assert_eq!(titles(&v), ["Dir", "One", "Dos"]);
    assert!(v.bookmarks[1].icon.is_some());
    assert_eq!(log(&r), ["edit Bk1 Uno", "edit Bk1 One", "edit Bk2 Dos"]);
}

#[tokio::test(start_paused = true)]
async fn a_list_read_during_an_edit_neither_undoes_it_nor_is_lost() {
    let r = opened().await;
    let gate = r.s.hold_bookmark_write();
    edit(&r, "Bk1", "Uno", None);
    r.until(|v| titles(v)[1] == "Uno").await;
    // Someone else renames Two and adds an icon to One meanwhile.
    {
        let mut list = r.s.bookmarks.lock().unwrap();
        list[3].emoji = Some(":books:".into());
        list[4].title = "Zwei".into();
    }
    r.event(Event::BookmarkUpdated {
        channel: "C1".into(),
    });
    let v = r.until(|v| titles(v)[2] == "Zwei").await;
    assert_eq!(titles(&v), ["Dir", "Uno", "Zwei"]);
    // Refused after that read: the newer list stays, without the edit.
    gate.send(Err("internal_error")).unwrap();
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(titles(&v), ["Dir", "One", "Zwei"]);
    assert!(v.bookmarks[1].icon.is_some());
}

#[tokio::test(start_paused = true)]
async fn a_list_read_before_a_change_and_landing_after_it_is_not_shown() {
    let r = opened().await;
    let (land, gate) = tokio::sync::oneshot::channel();
    r.s.bookmark_list_gates.lock().unwrap().push_back(gate);
    let calls = r.s.bookmark_calls.load(Ordering::SeqCst);
    r.event(Event::BookmarkUpdated {
        channel: "C1".into(),
    });
    while r.s.bookmark_calls.load(Ordering::SeqCst) == calls {
        r.settle().await;
    }
    remove(&r, "Bk1");
    r.until(|v| titles(v) == ["Dir", "Two"]).await;
    r.settle().await;
    assert_eq!(log(&r), ["remove Bk1"]);
    land.send(()).unwrap();
    r.settle().await;
    assert_eq!(titles(&r.core.view()), ["Dir", "Two"]);
    // Added again by someone else: a later list shows it.
    let again = bookmark("Bk1", "One", "z", None);
    r.s.bookmarks.lock().unwrap().push(again);
    refetched().await;
    assert_eq!(titles(&r.core.view()), ["Dir", "Two", "One"]);
}

#[tokio::test(start_paused = true)]
async fn moves_go_out_in_turn_without_a_refused_one() {
    let r = opened().await;
    let gate = r.s.hold_bookmark_write();
    shift(&r, "BkD", "Bk2", Side::After);
    r.until(|v| titles(v) == ["One", "Two", "Dir"]).await;
    shift(&r, "Bk2", "Bk1", Side::Before);
    r.until(|v| titles(v) == ["Two", "One", "Dir"]).await;
    // Not siblings: nothing.
    shift(&r, "BkI", "Bk1", Side::After);
    r.settle().await;
    assert_eq!(log(&r), ["order Bk1,Bk2,BkD"]);
    gate.send(Err("internal_error")).unwrap();
    r.until(|v| v.toast.is_some()).await;
    refetched().await;
    assert_eq!(titles(&r.core.view()), ["Dir", "Two", "One"]);
    // In a folder, by the menu's step.
    let v = r.core.view();
    assert_eq!(bookmark_step(&v.bookmarks, "BkI", true), None);
    let (anchor, side) = bookmark_step(&v.bookmarks, "BkI", false).unwrap();
    shift(&r, "BkI", &anchor, side);
    r.until(|v| inside(v) == ["Also", "In"]).await;
    refetched().await;
    assert_eq!(inside(&r.core.view()), ["Also", "In"]);
    assert_eq!(
        log(&r)[1..],
        ["order BkD,Bk2,Bk1", "order BkJ,BkI"].map(String::from)
    );
}

#[tokio::test(start_paused = true)]
async fn a_move_with_the_switch_off_sends_nothing() {
    let r = opened().await;
    r.s.bookmark_order.store(false, Ordering::SeqCst);
    shift(&r, "Bk2", "Bk1", Side::Before);
    refetched().await;
    assert_eq!(titles(&r.core.view()), ["Dir", "One", "Two"]);
    assert!(log(&r).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_new_folder_takes_links_before_slack_answers() {
    let r = opened().await;
    let add_folder = |title: &str| {
        r.send(Command::Bookmark(BookmarkCommand::AddFolder {
            channel: "C1".into(),
            title: title.into(),
            emoji: None,
        }))
    };
    let gate = r.s.hold_bookmark_write();
    add_folder("Specs");
    let v = r.until(|v| v.bookmarks.len() == 4).await;
    let local = v.bookmarks[3].id.clone();
    r.send(Command::Bookmark(BookmarkCommand::Add {
        channel: "C1".into(),
        folder: Some(local.clone()),
        title: Some("Spec".into()),
        link: "https://example.com/spec".into(),
        emoji: None,
    }));
    r.until(|v| v.bookmarks[3].children.len() == 1).await;
    gate.send(Ok(())).unwrap();
    let v = r.until(|v| v.bookmarks[3].id == "BkDir").await;
    assert_eq!(v.bookmarks[3].children.len(), 1);
    // A form opened before the answer still knows it by the old id.
    edit(&r, &local, "Papers", None);
    refetched().await;
    let v = r.core.view();
    assert_eq!(titles(&v), ["Dir", "One", "Two", "Papers"]);
    assert_eq!(v.bookmarks[3].children[0].title, "Spec");
    assert_eq!(log(&r), ["folder Specs", "edit BkDir Papers"]);
}

/// The picker gives the bare name, a skin tone and a custom emoji included.
#[tokio::test(start_paused = true)]
async fn a_picked_emoji_goes_out_as_slack_writes_it() {
    let r = opened().await;
    r.send(Command::Bookmark(BookmarkCommand::Add {
        channel: "C1".into(),
        folder: None,
        title: Some("Wave".into()),
        link: "https://example.com/wave".into(),
        emoji: Some("wave::skin-tone-3".into()),
    }));
    r.send(Command::Bookmark(BookmarkCommand::AddFolder {
        channel: "C1".into(),
        title: "Specs".into(),
        emoji: Some("party_parrot".into()),
    }));
    edit(&r, "Bk1", "One", Some("books"));
    r.until(|v| v.bookmarks[1].icon.is_some()).await;
    refetched().await;
    let held = |title: &str| {
        let list = r.s.bookmarks.lock().unwrap();
        let b = list.iter().find(|b| b.title == title).unwrap();
        b.emoji.clone()
    };
    assert_eq!(held("Wave").as_deref(), Some(":wave::skin-tone-3:"));
    assert_eq!(held("Specs").as_deref(), Some(":party_parrot:"));
    assert_eq!(held("One").as_deref(), Some(":books:"));
    // Picked again it is no change; cleared it is.
    let sent = log(&r).len();
    edit(&r, "Bk1", "One", Some("books"));
    refetched().await;
    assert_eq!(log(&r).len(), sent);
    edit(&r, "Bk1", "One", Some(""));
    refetched().await;
    assert_eq!(held("One").as_deref(), Some(""));
}

#[tokio::test(start_paused = true)]
async fn a_refused_folder_takes_every_write_on_its_links_along() {
    let r = opened().await;
    let gate = r.s.hold_bookmark_write();
    r.send(Command::Bookmark(BookmarkCommand::AddFolder {
        channel: "C1".into(),
        title: "Specs".into(),
        emoji: None,
    }));
    let v = r.until(|v| v.bookmarks.len() == 4).await;
    r.send(Command::Bookmark(BookmarkCommand::Add {
        channel: "C1".into(),
        folder: Some(v.bookmarks[3].id.clone()),
        title: Some("Spec".into()),
        link: "https://example.com/spec".into(),
        emoji: None,
    }));
    let v = r.until(|v| v.bookmarks[3].children.len() == 1).await;
    let link = v.bookmarks[3].children[0].id.clone();
    edit(&r, &link, "Draft", None);
    remove(&r, &link);
    r.until(|v| v.bookmarks[3].children.is_empty()).await;
    gate.send(Err("internal_error")).unwrap();
    refused(
        &r,
        "Couldn't add the folder. Slack had a problem. Please try again.",
    )
    .await;
    let toast = r.core.view().toast.clone();
    assert!(toast.is_none_or(
        |t| t.text == "Couldn't add the folder. Slack had a problem. Please try again."
    ));
    assert_eq!(log(&r), ["folder Specs"]);
    assert!(r.s.bookmark_writes.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_form_names_what_is_wrong_and_sends_nothing() {
    let r = opened().await;
    edit(&r, "BkD", "  ", None);
    let v = r.until(|v| v.bookmark_add.is_some()).await;
    let error = v.bookmark_add.as_ref().unwrap().error.as_deref();
    assert_eq!(error, Some("Enter a name."));
    edit(&r, "Bk1", &"x".repeat(257), None);
    let v = r
        .until(|v| v.bookmark_add.as_ref().is_some_and(|a| a.seq == 2))
        .await;
    assert!(v.bookmark_add.as_ref().unwrap().error.is_some());
    // Nothing changed: the form closes.
    edit(&r, "Bk1", "One", None);
    let v = r
        .until(|v| v.bookmark_add.as_ref().is_some_and(|a| a.seq == 3))
        .await;
    assert_eq!(v.bookmark_add.as_ref().unwrap().error, None);
    r.settle().await;
    assert!(log(&r).is_empty());
}
