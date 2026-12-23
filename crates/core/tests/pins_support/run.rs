//! The running `Core` on the fake, and the waits of a test.

use super::*;

pub struct Run {
    pub core: Core,
    pub n: Arc<Notify>,
    gw: UnboundedSender<GatewayEvent>,
    pub s: Arc<Shared>,
}

impl Run {
    pub fn send(&self, cmd: Command) {
        self.core.send(cmd);
    }

    pub fn event(&self, e: Event) {
        self.gateway(GatewayEvent::Event(e));
    }

    pub fn gateway(&self, e: GatewayEvent) {
        self.gw.send(e).unwrap();
    }

    pub async fn until(&self, pred: impl Fn(&ViewState) -> bool) -> Arc<ViewState> {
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

    /// Opens `id` and waits for its four messages and their authors' names.
    pub async fn open(&self, id: &str) -> Arc<ViewState> {
        self.send(Command::OpenChannel(id.into()));
        self.until(|v| {
            v.selected.as_deref() == Some(id)
                && v.messages.len() == 4
                && v.messages
                    .iter()
                    .all(|m| m.author != "U1" && m.author != "U2")
        })
        .await
    }

    /// Lets queued calls and publishes finish (paused time).
    pub async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub async fn start(s: Shared) -> Run {
    start_with(s, Store::open_in_memory().unwrap()).await
}

/// A core on a cache that does not say who is signed in, and a `auth.test` that fails: it
/// knows C1 only.
pub async fn start_unknown_self(s: Shared) -> Run {
    s.auth_fail.store(true, Ordering::SeqCst);
    let (tx, rx) = unbounded_channel();
    let s = Arc::new(s);
    let f = Fake {
        s: s.clone(),
        realtime: Mutex::new(Some(Realtime::from_channel(rx))),
    };
    let store = Store::open_in_memory().unwrap();
    store
        .replace_conversations(&[slack_store::ConversationRecord {
            id: "C1".into(),
            name: "general".into(),
            kind: slack_store::ConversationKind::Channel,
            is_private: false,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: None,
            mpim_members: Vec::new(),
            last_read: None,
        }])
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
    run.settle().await;
    run
}

/// [`start`] on `store`, which keeps what an earlier run left.
pub async fn start_with(s: Shared, store: Store) -> Run {
    let (tx, rx) = unbounded_channel();
    let s = Arc::new(s);
    let f = Fake {
        s: s.clone(),
        realtime: Mutex::new(Some(Realtime::from_channel(rx))),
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
    run
}
