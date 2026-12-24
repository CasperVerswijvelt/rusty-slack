//! Bookmarks (D14): loaded once per channel and refreshed by events, folder children hidden,
//! adding a link with its checks and rollback. A fake source and a channel-fed gateway; paused
//! tokio time, no network.

mod pins_support;

use pins_support::*;
use slack_api::Event;
use slack_core::*;
use std::sync::atomic::Ordering;

fn titles(v: &ViewState) -> Vec<&str> {
    v.bookmarks.iter().map(|b| b.title.as_str()).collect()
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

#[tokio::test(start_paused = true)]
async fn folder_children_are_hidden() {
    let s = Shared::plain();
    let mut folder = bookmark("Bk1", "Resources", "a", None);
    folder.kind = "local_folder".into();
    folder.link = None;
    *s.bookmarks.lock().unwrap() = vec![
        folder,
        bookmark("Bk2", "Inside", "b", Some("Bk1")),
        bookmark("Bk3", "Top", "c", None),
    ];
    let r = start(s).await;
    r.open("C1").await;
    let v = r.until(|v| !v.bookmarks.is_empty()).await;
    assert_eq!(titles(&v), ["Resources", "Top"]);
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
        "Could not add the bookmark."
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
