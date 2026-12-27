use slack_core::*;

// Commands and realtime: a fake source and a channel-fed gateway, no network.

use slack_api::{
    Attachment, AuthTest, Conversation, ConversationCounts, ConversationKind as ConvKind, Counts,
    Event, GatewayEvent, HistoryPage, Team, ThreadCounts, User, UserBoot,
};
use slack_store::{Store, WorkspaceRecord};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

const ME: &str = "U0";
const TS: &str = "1700000000.000100";
const A_URL: &str = "https://example.com/a";
const B_URL: &str = "https://example.com/b";

#[derive(Default)]
struct Shared {
    /// The message Slack serves: its attachments.
    attachments: Mutex<Vec<Attachment>>,
    /// `(channel, ts, id)` of each `chat_delete_attachment` call.
    deletes: Mutex<Vec<(String, String, i64)>>,
    fail: AtomicBool,
    /// Calls wait for `release` while set.
    hold: AtomicBool,
    release: Notify,
}

struct Fake {
    s: Arc<Shared>,
    realtime: Mutex<Option<Realtime>>,
}

fn api_user(id: &str) -> User {
    User {
        id: id.into(),
        name: id.to_lowercase(),
        ..Default::default()
    }
}

fn api_unfurl(id: i64, url: &str) -> Attachment {
    Attachment {
        id: Some(id),
        title: Some(format!("Title {id}")),
        from_url: Some(url.into()),
        original_url: Some(url.into()),
        ..Default::default()
    }
}

fn api_msg(text: &str, attachments: Option<Vec<Attachment>>) -> slack_api::Message {
    slack_api::Message {
        ts: TS.into(),
        user: Some(ME.into()),
        text: text.into(),
        attachments,
        ..Default::default()
    }
}

fn counts(id: &str) -> ConversationCounts {
    ConversationCounts {
        id: id.into(),
        has_unreads: false,
        mention_count: 0,
        latest: Some(TS.into()),
        last_read: Some(TS.into()),
    }
}

impl AppSource for Fake {}
impl slack_core::ChannelAdminSource for Fake {}
impl PeopleSource for Fake {}

impl SlackSource for Fake {
    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        Ok(AuthTest {
            user_id: ME.into(),
            team_id: "T1".into(),
            team: "Acme".into(),
            url: "https://acme.slack.com/".parse().unwrap(),
            user: None,
        })
    }
    async fn user_boot(&self) -> slack_api::Result<UserBoot> {
        Ok(UserBoot {
            self_user: api_user(ME),
            team: Team {
                id: "T1".into(),
                name: "Acme".into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: vec![Conversation {
                id: "C1".into(),
                name: "general".into(),
                kind: ConvKind::Channel,
                is_private: false,
                is_archived: false,
                is_member: true,
                is_open: Some(true),
                is_general: None,
                user: None,
                members: vec![],
                latest: None,
                last_read: None,
            }],
            ims: vec![],
            mpims: vec![],
            is_open: vec![],
            muted: Default::default(),
            channel_sort: None,
            sidebar_behavior: None,
            enterprise_id: None,
            notify_prefs: Default::default(),
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        Ok(Counts {
            channels: vec![counts("C1")],
            mpims: vec![],
            ims: vec![],
            threads: ThreadCounts::default(),
        })
    }
    async fn conversation_history(
        &self,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        let list = self.s.attachments.lock().unwrap().clone();
        Ok(HistoryPage {
            messages: vec![api_msg("see links", Some(list))],
            has_more: false,
            next_cursor: None,
        })
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        Ok(api_user(id))
    }
    async fn history_range(
        &self,
        channel: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        self.conversation_history(channel, 0, None).await
    }
    async fn replies(
        &self,
        channel: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.conversation_history(channel, 0, None).await
    }
    async fn post_message(
        &self,
        _: &str,
        _: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<slack_api::Message> {
        Err(slack_api::Error::Unsupported)
    }
    async fn update_message(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn delete_message(&self, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn mark(&self, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn add_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn remove_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn search(&self, _: &str, _: u32) -> slack_api::Result<slack_api::SearchPage> {
        Err(slack_api::Error::Unsupported)
    }
    async fn chat_delete_attachment(
        &self,
        channel: &str,
        ts: &str,
        attachment_id: i64,
    ) -> slack_api::Result<()> {
        self.s
            .deletes
            .lock()
            .unwrap()
            .push((channel.into(), ts.into(), attachment_id));
        if self.s.hold.load(Ordering::SeqCst) {
            self.s.release.notified().await;
        }
        if self.s.fail.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        Ok(())
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.realtime.lock().unwrap().take()
    }
}

struct Run {
    core: Core,
    n: Arc<Notify>,
    gw: UnboundedSender<GatewayEvent>,
    s: Arc<Shared>,
}

impl Run {
    async fn until(&self, pred: impl Fn(&ViewState) -> bool) -> Arc<ViewState> {
        let wait = async {
            loop {
                let v = self.core.view();
                if pred(&v) {
                    return v;
                }
                self.n.notified().await;
            }
        };
        match tokio::time::timeout(Duration::from_secs(20), wait).await {
            Ok(v) => v,
            Err(_) => panic!("no matching publish; last view: {:?}", self.core.view()),
        }
    }

    async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    fn hide(&self, id: i64) {
        self.core.send(Command::HideUnfurl {
            channel: "C1".into(),
            ts: TS.into(),
            attachment_id: id,
        });
    }

    fn changed(&self, m: slack_api::Message) {
        let e = Event::MessageChanged {
            channel: "C1".into(),
            message: m,
        };
        self.gw.send(GatewayEvent::Event(e)).unwrap();
    }

    fn deletes(&self) -> Vec<(String, String, i64)> {
        self.s.deletes.lock().unwrap().clone()
    }

    /// The open conversation's message: its attachments' (id, title).
    fn shown(v: &ViewState) -> Vec<(i64, Option<String>)> {
        let a = &v.messages[0].attachments;
        a.iter()
            .map(|a| (a.id, a.title.as_ref().map(|t| t.0.clone())))
            .collect()
    }
}

/// A core on a fake serving one message of yours in C1 with `attachments`, opened.
async fn start(attachments: Vec<Attachment>) -> Run {
    start_at(attachments, false).await.1
}

/// As [`start`], on a cache file when `on_disk` (to read back what was stored).
async fn start_at(
    attachments: Vec<Attachment>,
    on_disk: bool,
) -> (tempfile::TempDir, Run, std::path::PathBuf) {
    let (tx, rx) = unbounded_channel();
    let s = Arc::new(Shared::default());
    *s.attachments.lock().unwrap() = attachments;
    let f = Fake {
        s: s.clone(),
        realtime: Mutex::new(Some(Realtime::from_channel(rx))),
    };
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let store = match on_disk {
        true => Store::open(&path).unwrap(),
        false => Store::open_in_memory().unwrap(),
    };
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(
        store,
        f,
        chrono_tz::UTC,
        MediaOptions::default(),
        move || notify.notify_one(),
    );
    let run = Run { core, n, gw: tx, s };
    run.until(|v| v.status == Status::Ready).await;
    run.gw.send(GatewayEvent::Connected).unwrap();
    run.settle().await;
    run.core.send(Command::OpenChannel("C1".into()));
    run.until(|v| v.selected.as_deref() == Some("C1") && v.messages.len() == 1)
        .await;
    (tmp, run, path)
}

#[tokio::test(start_paused = true)]
async fn hide_unfurl_removes_optimistically_and_reverts_on_error() {
    let r = start(vec![api_unfurl(1, A_URL), api_unfurl(2, B_URL)]).await;
    r.hide(1);
    // Removed at once; the one after it takes its place, as Slack renumbers.
    let v = r.until(|v| v.messages[0].attachments.len() == 1).await;
    assert_eq!(Run::shown(&v), [(1, Some("Title 2".into()))]);
    r.settle().await;
    assert_eq!(r.deletes(), [("C1".into(), TS.into(), 1)]);
    assert!(v.toast.is_none());

    // A refusal puts it back, once, with a toast.
    let r = start(vec![api_unfurl(1, A_URL), api_unfurl(2, B_URL)]).await;
    r.s.fail.store(true, Ordering::SeqCst);
    r.hide(2);
    let v = r
        .until(|v| {
            v.toast.as_ref().is_some_and(|t| {
                t.text == "Couldn't remove the preview. Slack had a problem. Please try again."
            })
        })
        .await;
    assert_eq!(
        Run::shown(&v),
        [(1, Some("Title 1".into())), (2, Some("Title 2".into()))]
    );
    r.settle().await;
    assert_eq!(r.deletes().len(), 1, "no retry");
}

#[tokio::test(start_paused = true)]
async fn hide_unfurl_only_offered_on_own_unfurl() {
    // The row side is `can_hide_is_set_only_on_your_own_unfurl`; the command refuses the rest.
    let plain = Attachment {
        id: Some(2),
        title: Some("Bot card".into()),
        ..Default::default()
    };
    let r = start(vec![api_unfurl(1, A_URL), plain]).await;
    r.hide(2);
    r.hide(9);
    r.settle().await;
    assert!(r.deletes().is_empty());
    assert_eq!(r.core.view().messages[0].attachments.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn hide_unfurl_skips_when_id_points_at_another_link() {
    let r = start(vec![api_unfurl(1, A_URL), api_unfurl(2, B_URL)]).await;
    // The message is replaced before the call: id 1 now is another link.
    r.hide(1);
    r.changed(api_msg(
        "see links",
        Some(vec![
            api_unfurl(1, "https://example.com/c"),
            api_unfurl(2, B_URL),
        ]),
    ));
    r.settle().await;
    assert!(r.deletes().is_empty());
    let v = r.core.view();
    assert_eq!(
        Run::shown(&v),
        [(1, Some("Title 1".into())), (2, Some("Title 2".into()))]
    );
}

#[tokio::test(start_paused = true)]
async fn unfurl_in_message_changed_does_not_mark_edited() {
    let r = start(vec![]).await;
    assert!(r.core.view().messages[0].attachments.is_empty());
    // Slack may flag the update as an edit; only attachments changed.
    let mut m = api_msg("see links", Some(vec![api_unfurl(1, A_URL)]));
    m.edited = true;
    r.changed(m);
    let v = r.until(|v| !v.messages[0].attachments.is_empty()).await;
    assert!(!v.messages[0].edited);

    // A real edit is still one, and a later unfurl keeps it.
    let mut m = api_msg("see links, edited", Some(vec![api_unfurl(1, A_URL)]));
    m.edited = true;
    r.changed(m);
    r.until(|v| v.messages[0].edited).await;
    let mut m = api_msg(
        "see links, edited",
        Some(vec![api_unfurl(1, A_URL), api_unfurl(2, B_URL)]),
    );
    m.edited = false;
    r.changed(m);
    let v = r.until(|v| v.messages[0].attachments.len() == 2).await;
    assert!(v.messages[0].edited);
}

#[tokio::test(start_paused = true)]
async fn message_replied_keeps_unfurls() {
    let (_tmp, r, path) = start_at(vec![api_unfurl(1, A_URL)], true).await;
    let mut replied = api_msg("see links", None);
    replied.thread_ts = Some(TS.into());
    replied.reply_count = 2;
    r.changed(replied);
    let v = r.until(|v| v.messages[0].reply_count == 2).await;
    assert_eq!(v.messages[0].attachments.len(), 1);
    r.settle().await;
    let stored = Store::open(&path)
        .unwrap()
        .latest_messages("C1", 10)
        .unwrap();
    assert_eq!(stored[0].attachments.len(), 1);
    drop(r);
}

/// Two quick hides go one after the other, each with the id its link has by then. A refusal of
/// the first puts only that one back.
#[tokio::test(start_paused = true)]
async fn two_quick_hides_name_the_right_links() {
    for refuse_first in [false, true] {
        let c = api_unfurl(3, "https://example.com/c");
        let r = start(vec![api_unfurl(1, A_URL), api_unfurl(2, B_URL), c]).await;
        r.s.hold.store(true, Ordering::SeqCst);
        // The second is the one that took the place of the first.
        for left in [2, 1] {
            r.hide(1);
            r.until(|v| v.messages[0].attachments.len() == left).await;
        }
        r.settle().await;
        assert_eq!(r.deletes().len(), 1, "one call at a time");
        r.s.fail.store(refuse_first, Ordering::SeqCst);
        r.s.release.notify_one();
        r.settle().await;
        r.s.fail.store(false, Ordering::SeqCst);
        r.s.release.notify_one();
        r.settle().await;
        let ids: Vec<_> = r.deletes().iter().map(|d| d.2).collect();
        let v = r.core.view();
        let titles: Vec<_> = Run::shown(&v).into_iter().map(|a| a.1.unwrap()).collect();
        if refuse_first {
            assert_eq!(ids, [1, 2]);
            assert_eq!(titles, ["Title 1", "Title 3"]);
        } else {
            assert_eq!(ids, [1, 1]);
            assert_eq!(titles, ["Title 3"]);
        }
        assert_eq!(v.toast.is_some(), refuse_first);
    }
}
