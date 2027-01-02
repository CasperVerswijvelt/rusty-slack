//! The GIF picker's searches, and sending a GIF alone, with text, after a refusal and never with
//! files, against the shared fake source with paused tokio time. No network.

mod pins_support;

use pins_support::*;
use slack_api::{CommandKind, Event, Message, SlashCommand};
use slack_core::*;
use std::sync::atomic::Ordering;
use std::time::Duration;

fn gif(n: u32) -> Gif {
    Gif {
        url: format!("https://media0.giphy.example/{n}/200w.webp"),
        alt: format!("gif {n}"),
        width: 200,
        height: 150,
        bytes: 1000,
    }
}

fn tile(n: u32) -> GifTile {
    GifTile {
        gif: gif(n),
        picture: MediaKey(format!("demo:gif-{n}")),
    }
}

fn attach(n: u32) -> Command {
    Command::Gif(GifCommand::Attach {
        key: composer_key("C1", None),
        tile: tile(n),
    })
}

fn send_text(text: &str) -> Command {
    Command::SendDoc {
        conversation: "C1".into(),
        thread: None,
        doc: Doc::from_mrkdwn(text),
        broadcast: false,
    }
}

fn search(r: &Run, query: &str) {
    r.send(Command::Gif(GifCommand::Search {
        query: query.into(),
    }));
}

async fn opened() -> Run {
    let s = Shared::plain();
    s.post_ok.store(true, Ordering::SeqCst);
    *s.gifs.lock().unwrap() = Some(vec![gif(1), gif(2)]);
    let r = start(s).await;
    r.open("C1").await;
    r
}

fn strip(v: &ViewState) -> Option<&PendingStrip> {
    v.pending_files.get(&composer_key("C1", None))
}

fn pictures(v: &ViewState) -> usize {
    v.messages
        .iter()
        .filter(|m| m.local_id.is_some())
        .flat_map(|m| &m.attachments)
        .filter(|a| a.picture.is_some())
        .count()
}

#[tokio::test(start_paused = true)]
async fn only_the_query_typing_rests_on_is_searched() {
    let r = opened().await;
    search(&r, "");
    let v = r
        .until(|v| {
            v.gifs
                .as_ref()
                .is_some_and(|g| g.status == GifStatus::Ready)
        })
        .await;
    let found = v.gifs.clone().unwrap();
    assert_eq!(found.query, "");
    let urls: Vec<_> = found.tiles.iter().map(|t| t.gif.url.clone()).collect();
    assert_eq!(urls, [gif(1).url, gif(2).url]);
    // An author's URL goes through the image proxy, as in a message.
    assert!(found.tiles[0].picture.0.contains("slack-imgs.com"));

    search(&r, "ca");
    search(&r, " cat ");
    let v = r
        .until(|v| v.gifs.as_ref().is_some_and(|g| g.query == "cat"))
        .await;
    assert_eq!(v.gifs.as_ref().unwrap().status, GifStatus::Loading);
    r.until(|v| {
        v.gifs
            .as_ref()
            .is_some_and(|g| g.status == GifStatus::Ready)
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(*r.s.gif_calls.lock().unwrap(), ["", "cat"]);

    *r.s.gifs.lock().unwrap() = None;
    search(&r, "dog");
    r.until(|v| {
        v.gifs
            .as_ref()
            .is_some_and(|g| g.status == GifStatus::Failed)
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_gif_goes_with_or_without_text() {
    let r = opened().await;
    r.s.post_hold.store(true, Ordering::SeqCst);
    r.send(attach(1));
    let v = r.until(|v| strip(v).is_some()).await;
    assert!(strip(&v).unwrap().can_send_files);
    r.send(send_text(""));
    // The local row shows the GIF while it is on its way, and the strip is empty.
    let v = r.until(|v| pictures(v) == 1).await;
    assert!(strip(&v).is_none());
    r.s.post_hold.store(false, Ordering::SeqCst);
    r.s.post_release.notify_waiters();
    r.until(|v| v.messages.iter().all(|m| m.local_id.is_none()))
        .await;

    r.send(attach(1));
    r.send(attach(2));
    r.send(send_text("look"));
    r.until(|_| r.s.block_posts.lock().unwrap().len() == 2)
        .await;
    let posts = r.s.block_posts.lock().unwrap().clone();
    assert_eq!(posts[0].blocks, []);
    assert_eq!(
        posts[1].blocks,
        Doc::from_mrkdwn("look").to_blocks(&CustomEmoji::default())
    );
    assert_eq!(
        *r.s.gif_posts.lock().unwrap(),
        [vec![gif(1)], vec![gif(1), gif(2)]]
    );
    // Taking it back would lose the GIFs.
    r.send(Command::TakeBack("C1".into()));
    r.settle().await;
    let v = r.core.view();
    assert_eq!((v.taken_back, v.composer_restores.len()), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn a_refused_gif_is_kept_for_a_retry() {
    let r = opened().await;
    r.s.post_ok.store(false, Ordering::SeqCst);
    r.send(attach(1));
    r.send(send_text(""));
    let failed = |v: &ViewState| {
        let row = v
            .messages
            .iter()
            .find(|m| m.send_state == SendState::Failed)?;
        row.local_id
    };
    let v = r.until(|v| failed(v).is_some()).await;
    assert_eq!(pictures(&v), 1);
    // Another message without text (a file shared elsewhere) is not this one.
    r.event(Event::Message {
        channel: "C1".into(),
        message: Message {
            text: String::new(),
            ..msg("1800000000.000100", ME, &[])
        },
    });
    let v = r
        .until(|v| v.messages.iter().any(|m| m.ts == "1800000000.000100"))
        .await;
    assert_eq!(pictures(&v), 1);
    r.s.post_ok.store(true, Ordering::SeqCst);
    r.send(Command::RetrySend {
        local_id: failed(&v).unwrap(),
    });
    r.until(|v| v.messages.iter().all(|m| m.local_id.is_none()))
        .await;
    assert_eq!(*r.s.gif_posts.lock().unwrap(), [vec![gif(1)], vec![gif(1)]]);
    let posts = r.s.block_posts.lock().unwrap();
    assert_eq!(posts[0].client_msg_id, posts[1].client_msg_id);
}

#[tokio::test(start_paused = true)]
async fn a_gif_is_removed_and_never_joins_files() {
    let r = opened().await;
    r.send(attach(1));
    let v = r.until(|v| strip(v).is_some()).await;
    let bytes = || Command::AttachBytes {
        key: composer_key("C1", None),
        name: Some("a.png".into()),
        bytes: vec![1],
        mime: "image/png".into(),
    };
    let refused = |v: &ViewState| {
        v.toast
            .as_ref()
            .is_some_and(|t| t.text.contains("separate messages"))
    };
    r.send(bytes());
    let after = r.until(refused).await;
    assert!(strip(&after).unwrap().files.is_empty());

    r.send(Command::RemovePending {
        key: composer_key("C1", None),
        local_id: strip(&v).unwrap().gifs[0].local_id,
    });
    r.until(|v| strip(v).is_none()).await;

    r.send(bytes());
    r.until(|v| strip(v).is_some_and(|s| s.files.len() == 1))
        .await;
    r.send(attach(1));
    r.settle().await;
    assert!(strip(&r.core.view()).unwrap().gifs.is_empty());
}

#[tokio::test(start_paused = true)]
async fn slash_gif_asks_for_the_picker() {
    let r = opened().await;
    for (seq, (typed, query)) in [("/gif", ""), ("/gif happy cat", "happy cat")]
        .into_iter()
        .enumerate()
    {
        r.send(Command::RunSlash {
            conversation: "C1".into(),
            thread: Some(T2.into()),
            doc: Doc::from_mrkdwn(typed),
        });
        let seq = seq as u64 + 1;
        let v = r
            .until(|v| v.gif_open.as_ref().is_some_and(|o| o.seq == seq))
            .await;
        let open = v.gif_open.clone().unwrap();
        assert_eq!(open.key, composer_key("C1", Some(T2)));
        assert_eq!(open.query, query);
    }
}

/// The composer offers `/gif`, and the core says the picker is on.
fn offers(v: &ViewState) -> (bool, bool) {
    let listed = v.autocomplete.commands.iter().filter(|c| c.name == "gif");
    (v.gifs_allowed, listed.count() == 1)
}

async fn run_gif(r: &Run) {
    r.send(Command::RunSlash {
        conversation: "C1".into(),
        thread: None,
        doc: Doc::from_mrkdwn("/gif cat"),
    });
    r.settle().await;
}

#[tokio::test(start_paused = true)]
async fn a_workspace_with_gifs_off_has_no_slash_gif() {
    let r = opened().await;
    r.until(|v| offers(v) == (true, true)).await;

    let s = Shared::plain();
    s.gifs_off.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    r.settle().await;
    assert_eq!(offers(&r.core.view()), (false, false));
    run_gif(&r).await;
    assert!(r.core.view().gif_open.is_none());
    assert_eq!(r.s.command_calls.lock().unwrap()[0].command, "/gif");
}

#[tokio::test(start_paused = true)]
async fn a_workspaces_own_slash_gif_wins() {
    let s = Shared::plain();
    *s.commands.lock().unwrap() = Some(vec![SlashCommand {
        name: "/gif".into(),
        desc: String::new(),
        usage: String::new(),
        kind: CommandKind::App,
        app_name: Some("Gifbot".into()),
        aliases: Vec::new(),
        canonical_name: None,
        runnable_in_thread: true,
    }]);
    let r = start(s).await;
    r.open("C1").await;
    let v = r
        .until(|v| {
            let gif = v.autocomplete.commands.iter().find(|c| c.name == "gif");
            gif.is_some_and(|c| c.app.as_deref() == Some("Gifbot"))
        })
        .await;
    // The tab and the "+" menu keep the picker.
    assert_eq!(offers(&v), (true, true));
    run_gif(&r).await;
    assert!(r.core.view().gif_open.is_none());
    assert_eq!(r.s.command_calls.lock().unwrap()[0].command, "/gif");
}

#[tokio::test(start_paused = true)]
async fn closing_the_picker_drops_a_waiting_search() {
    let r = opened().await;
    search(&r, "cat");
    r.until(|v| v.gifs.is_some()).await;
    r.send(Command::Gif(GifCommand::Stop));
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(r.s.gif_calls.lock().unwrap().is_empty());
    r.settle().await;
    assert!(r.core.view().gifs.is_none());
}

async fn reopened(path: &std::path::Path) -> Run {
    let s = Shared::plain();
    s.post_ok.store(true, Ordering::SeqCst);
    let r = start_with(s, slack_store::Store::open(path).unwrap()).await;
    r.open("C1").await;
    r
}

fn kept(r: &Run, key: &str) -> Vec<String> {
    let v = r.core.view();
    let gifs = v.pending_files.get(key).map(|s| s.gifs.clone());
    gifs.into_iter().flatten().map(|g| g.tile.gif.alt).collect()
}

#[tokio::test(start_paused = true)]
async fn chosen_gifs_are_kept_over_a_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let thread = composer_key("C1", Some(T2));
    let r = reopened(&path).await;
    r.send(attach(1));
    r.send(attach(2));
    r.send(Command::Gif(GifCommand::Attach {
        key: thread.clone(),
        tile: tile(3),
    }));
    r.settle().await;
    let chosen = strip(&r.core.view()).unwrap().gifs[0].tile.clone();
    drop(r);

    let r = reopened(&path).await;
    assert_eq!(kept(&r, "C1"), ["gif 1", "gif 2"]);
    assert_eq!(kept(&r, &thread), ["gif 3"]);
    let v = r.core.view();
    assert_eq!(strip(&v).unwrap().gifs[0].tile.gif, chosen.gif);
    r.send(Command::RemovePending {
        key: "C1".into(),
        local_id: strip(&v).unwrap().gifs[0].local_id,
    });
    r.send(Command::DiscardPending {
        key: thread.clone(),
    });
    r.settle().await;
    drop(r);

    let r = reopened(&path).await;
    assert_eq!(kept(&r, "C1"), ["gif 2"]);
    assert!(kept(&r, &thread).is_empty());
    r.send(send_text(""));
    r.until(|_| r.s.gif_posts.lock().unwrap().len() == 1).await;
    r.settle().await;
    drop(r);
    assert!(kept(&reopened(&path).await, "C1").is_empty());
}

/// The kept copy goes in the write that stores the message, or stays until Slack has it.
#[tokio::test(start_paused = true)]
async fn a_gif_the_outbox_cannot_take_stays_kept_until_it_is_posted() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let r = reopened(&path).await;
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TRIGGER block BEFORE INSERT ON outbox
         BEGIN SELECT RAISE(ABORT, 'blocked'); END;",
    )
    .unwrap();
    r.s.post_ok.store(false, Ordering::SeqCst);
    r.send(attach(1));
    r.send(send_text("look"));
    let failed = |v: &ViewState| v.messages.iter().any(|m| m.send_state == SendState::Failed);
    let v = r.until(failed).await;
    r.settle().await;
    let count = || {
        let sql = "SELECT count(*) FROM unsent WHERE name = 'gifs:C1'";
        db.query_row(sql, [], |r| r.get::<_, u32>(0)).unwrap()
    };
    assert_eq!(count(), 1);
    r.s.post_ok.store(true, Ordering::SeqCst);
    let local_id = v.messages.iter().find_map(|m| m.local_id).unwrap();
    r.send(Command::RetrySend { local_id });
    r.until(|v| v.messages.iter().all(|m| m.local_id.is_none()))
        .await;
    r.settle().await;
    assert_eq!(count(), 0);
}
