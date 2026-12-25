//! A channel archived, opened again, made private or deleted, here or elsewhere, and its posting
//! permissions.

use super::*;
use slack_core::ChannelAdminCommand as Admin;

fn admin(r: &Run, cmd: Admin) {
    r.send(Command::ChannelAdmin(cmd));
}

fn archive(r: &Run, id: &str) {
    r.send(Command::Archive {
        conversation: id.into(),
    });
}

fn unarchive(r: &Run, id: &str) {
    admin(r, Admin::Unarchive { channel: id.into() });
}

fn row<'a>(v: &'a ViewState, id: &str) -> Option<&'a ChannelRow> {
    v.sections.iter().flat_map(|s| &s.rows).find(|r| r.id == id)
}

fn bar(v: &ViewState) -> Option<&ArchivedBar> {
    v.composer_bar.as_ref()?.archived()
}

fn live(r: &Run, id: &str, archived: bool) {
    r.event(Event::ChannelArchived {
        channel: id.into(),
        archived,
    });
}

async fn show(r: &Run, id: &str) -> std::sync::Arc<ViewState> {
    r.send(Command::OpenChannel(id.into()));
    r.until(|v| v.selected.as_deref() == Some(id)).await
}

/// The rows of the open browser as `name`, with `*` for a private one.
fn listed(v: &ViewState) -> Vec<String> {
    let rows = v.browser.as_ref().map_or(&[][..], |b| &b.rows);
    let name = |r: &BrowserRow| format!("{}{}", r.name, if r.private { "*" } else { "" });
    rows.iter().map(name).collect()
}

async fn browse(r: &Run, kind: BrowseKind) {
    r.send(Command::BrowseKindOf(kind));
    r.send(Command::BrowseChannels {
        query: String::new(),
    });
    r.until(|v| v.browser.as_ref().is_some_and(|b| b.choices.kind == kind))
        .await;
    r.settle().await;
}

#[tokio::test(start_paused = true)]
async fn an_archived_channel_loses_its_row_and_stays_open_until_it_is_unarchived() {
    let r = start(Shared::plain()).await;
    browse(&r, BrowseKind::Archived).await;
    r.send(Command::CloseBrowser);
    show(&r, "C2").await;
    let key = composer_key("C2", None);
    r.send(Command::SaveDraft {
        key: key.clone(),
        text: "half a thought".into(),
    });
    archive(&r, "C2");
    let v = r.until(|v| bar(v).is_some()).await;
    assert!(row(&v, "C2").is_none());
    assert_eq!(v.selected.as_deref(), Some("C2"));
    assert_eq!(v.channel_title, "#project");
    assert_eq!(bar(&v).unwrap().name, "project");
    browse(&r, BrowseKind::Archived).await;
    assert_eq!(listed(&r.core.view()), ["project"]);

    // You made it, but Slack was asked again when it was archived, and says no.
    assert!(!bar(&r.core.view()).unwrap().can_unarchive);

    // Not before Slack accepts, and a refusal says why.
    r.s.hold.store(true, Ordering::SeqCst);
    unarchive(&r, "C2");
    unarchive(&r, "C2");
    let v = r.until(|v| bar(v).is_some_and(|b| b.unarchiving)).await;
    assert!(row(&v, "C2").is_none());
    *r.s.write_error.lock().unwrap() = Some("restricted_action");
    r.s.release.notify_one();
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "You don't have permission to unarchive this channel."
    );
    assert!(bar(&v).is_some_and(|b| !b.unarchiving));
    assert_eq!(r.s.writes(), ["archive C2", "unarchive C2"]);

    *r.s.write_error.lock().unwrap() = None;
    r.s.hold.store(false, Ordering::SeqCst);
    unarchive(&r, "C2");
    let v = r.until(|v| row(v, "C2").is_some()).await;
    assert_eq!(v.composer_bar, None);
    assert_eq!(
        v.drafts.get(&key).map(String::as_str),
        Some("half a thought")
    );
    assert_eq!(listed(&v), Vec::<String>::new());
    browse(&r, BrowseKind::All).await;
    assert_eq!(listed(&r.core.view()), ["project"]);
}

/// Someone else did it first: done, not an error.
#[tokio::test(start_paused = true)]
async fn archiving_and_unarchiving_twice_is_no_error() {
    let r = start(Shared::plain()).await;
    show(&r, "C2").await;
    *r.s.write_error.lock().unwrap() = Some("already_archived");
    archive(&r, "C2");
    r.until(|v| bar(v).is_some()).await;
    *r.s.write_error.lock().unwrap() = Some("not_archived");
    unarchive(&r, "C2");
    let v = r.until(|v| row(v, "C2").is_some()).await;
    assert_eq!((v.composer_bar.clone(), v.toast.is_some()), (None, false));
}

#[tokio::test(start_paused = true)]
async fn a_sync_that_read_the_list_before_an_archive_does_not_undo_it() {
    let r = start(Shared::plain()).await;
    show(&r, "C2").await;
    let stale_sync = || {
        r.s.hold_boot.store(true, Ordering::SeqCst);
        r.send(Command::Refresh);
    };
    let release = || {
        r.s.hold_boot.store(false, Ordering::SeqCst);
        r.s.release_boot.notify_one();
    };
    stale_sync();
    r.settle().await;
    live(&r, "C2", true);
    r.until(|v| row(v, "C2").is_none()).await;
    release();
    r.settle().await;
    let v = r.core.view();
    assert!(row(&v, "C2").is_none());
    assert!(bar(&v).is_some());

    // The same the other way round.
    r.s.set_archived("C2", true);
    stale_sync();
    r.settle().await;
    unarchive(&r, "C2");
    r.until(|v| row(v, "C2").is_some()).await;
    release();
    r.settle().await;
    let v = r.core.view();
    assert!(row(&v, "C2").is_some());
    assert_eq!(v.composer_bar, None);
}

/// Archived while the connection was down and undone while the sync that tells is under way.
#[tokio::test(start_paused = true)]
async fn an_unarchive_or_a_join_during_a_sync_wins_over_an_archive_it_missed() {
    for join in [true, false] {
        let r = start(Shared::plain()).await;
        show(&r, "C2").await;
        r.settle().await;
        r.s.set_archived("C2", true);
        r.s.hold_boot.store(true, Ordering::SeqCst);
        r.send(Command::Refresh);
        r.settle().await;
        r.s.set_archived("C2", false);
        if join {
            let kind = slack_api::ConversationKind::Channel;
            let conversation = conv("C2", "project", kind, false, None);
            r.event(Event::Joined { conversation });
        } else {
            live(&r, "C2", false);
        }
        r.settle().await;
        r.s.hold_boot.store(false, Ordering::SeqCst);
        r.s.release_boot.notify_one();
        r.settle().await;
        let v = r.core.view();
        assert!(row(&v, "C2").is_some(), "join {join}");
        assert_eq!(v.composer_bar, None, "join {join}");
    }
}

/// The same when you are not in it any more: it can be joined.
#[tokio::test(start_paused = true)]
async fn an_unarchive_during_a_sync_wins_for_a_channel_you_are_out_of() {
    let r = start(Shared::plain()).await;
    show(&r, "C2").await;
    r.settle().await;
    r.s.set_archived("C2", true);
    r.s.hold_boot.store(true, Ordering::SeqCst);
    r.send(Command::Refresh);
    r.settle().await;
    r.s.set_archived("C2", false);
    r.s.info_mut("C2", |i| i.is_member = Some(false));
    live(&r, "C2", false);
    r.settle().await;
    r.s.hold_boot.store(false, Ordering::SeqCst);
    r.s.release_boot.notify_one();
    r.settle().await;
    let v = r.core.view();
    assert!(row(&v, "C2").is_none());
    assert_eq!(bar(&v), None);
    assert!(matches!(v.composer_bar, Some(ComposerBar::Join(_))));
}

/// Archived while the connection was down: only the sync tells.
#[tokio::test(start_paused = true)]
async fn a_sync_that_finds_the_open_channel_archived_keeps_it_open() {
    let r = start(Shared::plain()).await;
    show(&r, "C2").await;
    r.settle().await;
    r.s.set_archived("C2", true);
    r.send(Command::Refresh);
    let v = r.until(|v| row(v, "C2").is_none()).await;
    assert_eq!(v.selected.as_deref(), Some("C2"));
    assert_eq!(bar(&v).unwrap().name, "project");
    assert_eq!(v.channel_title, "#project");
}

#[tokio::test(start_paused = true)]
async fn a_live_unarchive_brings_back_only_a_members_row() {
    let r = start(Shared::plain()).await;
    for member in [true, false] {
        r.s.set_archived("C3", true);
        live(&r, "C3", true);
        r.until(|v| row(v, "C3").is_none()).await;
        r.s.set_archived("C3", false);
        r.s.info_mut("C3", |i| i.is_member = Some(member));
        live(&r, "C3", false);
        r.settle().await;
        assert_eq!(row(&r.core.view(), "C3").is_some(), member);
    }
}

/// Opened again unseen, then joined: from the browser, or on another device.
#[tokio::test(start_paused = true)]
async fn a_join_says_the_channel_is_not_archived() {
    for here in [true, false] {
        let r = start(Shared::plain()).await;
        show(&r, "C2").await;
        live(&r, "C2", true);
        r.until(|v| bar(v).is_some()).await;
        browse(&r, BrowseKind::Archived).await;
        if here {
            r.send(Command::Join {
                channel: "C2".into(),
            });
        } else {
            let conversation = conv(
                "C2",
                "project",
                slack_api::ConversationKind::Channel,
                false,
                None,
            );
            r.event(Event::Joined { conversation });
        }
        let v = r.until(|v| row(v, "C2").is_some()).await;
        assert_eq!(v.composer_bar, None);
        browse(&r, BrowseKind::Archived).await;
        assert_eq!(listed(&r.core.view()), Vec::<String>::new());
    }
}

/// Nothing is known here of a channel archived while another was open.
#[tokio::test(start_paused = true)]
async fn an_unarchive_whose_channel_cannot_be_read_asks_the_whole_list() {
    let r = start(Shared::plain()).await;
    show(&r, "C2").await;
    r.s.set_archived("C3", true);
    live(&r, "C3", true);
    r.until(|v| row(v, "C3").is_none()).await;
    r.s.infos.lock().unwrap().remove("C3");
    unarchive(&r, "C3");
    r.until(|v| row(v, "C3").is_some()).await;
}

#[tokio::test(start_paused = true)]
async fn a_channel_deleted_while_the_list_loads_is_not_listed() {
    let r = start(Shared::plain()).await;
    r.s.hold_list.store(true, Ordering::SeqCst);
    browse(&r, BrowseKind::All).await;
    r.event(Event::ChannelDeleted {
        channel: "C2".into(),
    });
    r.until(|v| row(v, "C2").is_none()).await;
    r.s.release_list.notify_one();
    let v = r
        .until(|v| v.browser.as_ref().is_some_and(|b| !b.loading))
        .await;
    assert_eq!(listed(&v), Vec::<String>::new());
}

/// Archived here, opened again while the connection was down.
#[tokio::test(start_paused = true)]
async fn a_later_sync_wins_over_an_archive_seen_before_it() {
    let r = start(Shared::plain()).await;
    browse(&r, BrowseKind::All).await;
    r.s.set_archived("C2", true);
    live(&r, "C2", true);
    browse(&r, BrowseKind::Archived).await;
    assert_eq!(listed(&r.core.view()), ["project"]);
    r.s.set_archived("C2", false);
    r.send(Command::Refresh);
    r.until(|v| row(v, "C2").is_some()).await;
    assert_eq!(listed(&r.core.view()), Vec::<String>::new());
    browse(&r, BrowseKind::All).await;
    assert_eq!(listed(&r.core.view()), ["project"]);
}

#[tokio::test(start_paused = true)]
async fn an_archived_open_channel_ignores_left_and_a_deleted_one_closes() {
    let r = start(Shared::plain()).await;
    show(&r, "P1").await;
    r.settle().await;
    r.s.set_archived("P1", true);
    live(&r, "P1", true);
    r.event(Event::Left {
        channel: "P1".into(),
    });
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.selected.as_deref(), Some("P1"));
    assert!(bar(&v).is_some_and(|b| b.private));

    r.event(Event::ChannelDeleted {
        channel: "P1".into(),
    });
    r.until(|v| v.selected.is_none()).await;
    show(&r, "C3").await;
    r.event(Event::ChannelDeleted {
        channel: "C3".into(),
    });
    let v = r.until(|v| v.selected.is_none()).await;
    assert!(row(&v, "C3").is_none() && v.composer_bar.is_none());
}

#[tokio::test(start_paused = true)]
async fn closing_an_archived_channel_goes_back_to_one_in_the_sidebar_else_home() {
    let r = start(Shared::plain()).await;
    for id in ["C1", "C3", "C2"] {
        show(&r, id).await;
    }
    for id in ["C3", "C2"] {
        live(&r, id, true);
        r.until(|v| row(v, id).is_none()).await;
    }
    let close = |id: &str| admin(&r, Admin::Close { channel: id.into() });
    close("C2");
    r.until(|v| v.selected.as_deref() == Some("C1")).await;
    live(&r, "C1", true);
    r.until(|v| bar(v).is_some()).await;
    close("C1");
    let v = r.until(|v| v.selected.is_none()).await;
    assert!(v.view.is_none());
}

#[tokio::test(start_paused = true)]
async fn making_a_channel_private_shows_at_once_and_goes_back_when_refused() {
    let s = Shared::plain();
    s.admin.store(true, Ordering::SeqCst);
    s.make_private_on.store(true, Ordering::SeqCst);
    let r = start(s).await;
    browse(&r, BrowseKind::All).await;
    let v = r.open("C2", DetailsTab::Settings).await;
    assert_eq!(details(&v).make_private, SettingRight::Yes);
    r.s.hold.store(true, Ordering::SeqCst);
    let private =
        |v: &ViewState| row(v, "C2").is_some_and(|r| r.kind == ChannelKind::PrivateChannel);
    let go = || {
        admin(
            &r,
            Admin::MakePrivate {
                channel: "C2".into(),
            },
        )
    };
    go();
    let v = r.until(|v| private(v)).await;
    assert!(details(&v).is_private);
    assert_eq!(listed(&v), ["project*"]);
    // A sync meanwhile still reads the old kind.
    r.send(Command::Refresh);
    r.settle().await;
    assert!(private(&r.core.view()));
    *r.s.write_error.lock().unwrap() = Some("not_authorized");
    r.s.release.notify_one();
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "You don't have permission to make this channel private."
    );
    assert!(!private(&v) && !details(&v).is_private);
    assert_eq!(listed(&v), ["project"]);

    *r.s.write_error.lock().unwrap() = None;
    r.s.hold.store(false, Ordering::SeqCst);
    go();
    r.settle().await;
    r.send(Command::Refresh);
    r.settle().await;
    let v = r.core.view();
    assert!(private(&v));
    assert_eq!(details(&v).make_private, SettingRight::No);
}

#[tokio::test(start_paused = true)]
async fn posting_permissions_go_one_at_a_time_and_back_when_refused() {
    let s = Shared::plain();
    s.posting_on.store(true, Ordering::SeqCst);
    let allowed = "MANAGE_CHANNEL_POSTING_PERMISSIONS".to_string();
    s.allowed.lock().unwrap().as_mut().unwrap().push(allowed);
    let r = start(s).await;
    r.open("C2", DetailsTab::Settings).await;
    let posting = |v: &ViewState| details(v).posting;
    let v = r.until(|v| posting(v).is_some()).await;
    assert_eq!(details(&v).edit_posting, SettingRight::Yes);
    let everyone = Posting::default();
    assert_eq!(posting(&v), Some(everyone));
    let set = |posting: Posting| {
        let channel = "C2".into();
        admin(&r, Admin::SetPosting { channel, posting });
    };
    let admins = Posting {
        post: PostingWho::Admins,
        threads: PostingWho::Admins,
        mentions: true,
    };
    r.s.hold.store(true, Ordering::SeqCst);
    set(admins);
    r.until(|v| posting(v) == Some(admins)).await;
    // Everyone may post, so everyone may reply. Waits for the first to be answered.
    let quiet = Posting {
        post: PostingWho::Everyone,
        threads: PostingWho::Admins,
        mentions: false,
    };
    set(quiet);
    let shown = quiet.normal();
    assert_eq!(shown.threads, PostingWho::Everyone);
    r.until(|v| posting(v) == Some(shown)).await;
    assert_eq!(r.s.writes(), ["posting C2 Admins Admins true"]);
    // The first is taken, the second refused: back to the first.
    r.s.release.notify_one();
    r.settle().await;
    assert_eq!(posting(&r.core.view()), Some(shown));
    *r.s.write_error.lock().unwrap() = Some("channel_frozen");
    r.s.release.notify_one();
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(posting(&v), Some(admins));
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "This channel is frozen and can't be changed."
    );
    assert_eq!(r.s.writes().len(), 2);
}

/// What a real account has today: the rows are there for who may change them, disabled.
#[tokio::test(start_paused = true)]
async fn with_the_switches_off_nothing_is_sent() {
    let s = Shared::plain();
    s.admin.store(true, Ordering::SeqCst);
    *s.allowed.lock().unwrap() = None;
    let r = start(s).await;
    let v = r.open("C2", DetailsTab::Settings).await;
    let d = details(&v);
    assert_eq!(
        (d.make_private, d.edit_posting, d.posting),
        (SettingRight::Off, SettingRight::Off, None)
    );
    let channel = || "C2".to_string();
    admin(&r, Admin::MakePrivate { channel: channel() });
    admin(
        &r,
        Admin::SetPosting {
            channel: channel(),
            posting: Posting::default(),
        },
    );
    r.settle().await;
    assert_eq!(r.s.writes(), Vec::<String>::new());
    assert!(!details(&r.core.view()).is_private);
}

#[tokio::test(start_paused = true)]
async fn a_message_to_an_archived_channel_says_why_it_was_not_sent() {
    let r = start(Shared::plain()).await;
    show(&r, "C2").await;
    *r.s.write_error.lock().unwrap() = Some("is_archived");
    r.send(Command::Send {
        channel: "C2".into(),
        text: "hello".into(),
        thread_ts: None,
        broadcast: false,
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "This channel is archived, so your message wasn't sent."
    );
}
