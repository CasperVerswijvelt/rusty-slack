//! The full profile and its edit (People T2): loading, refresh, the edit form, what is sent
//! and what is kept. A fake source, paused tokio time, no network.

mod fake;

use fake::*;
use slack_api::{Event, GatewayEvent, ProfileChange, User};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

struct Run {
    core: Core,
    n: Arc<Notify>,
    s: Arc<Shared>,
    gw: UnboundedSender<GatewayEvent>,
}

impl Run {
    fn send(&self, cmd: Command) {
        self.core.send(cmd);
    }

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
            Err(_) => panic!(
                "no matching publish; full profile: {:?}",
                self.core.view().full_profile
            ),
        }
    }

    async fn profile_when(&self, pred: impl Fn(&FullProfileView) -> bool) -> FullProfileView {
        let v = self
            .until(|v| v.full_profile.as_ref().is_some_and(&pred))
            .await;
        v.full_profile.clone().unwrap()
    }

    fn open(&self, user: &str) {
        self.send(Command::OpenFullProfile {
            user_id: user.into(),
        });
    }

    /// The loaded profile of `user`.
    async fn loaded(&self, user: &str) -> FullProfileView {
        self.open(user);
        self.profile_when(|p| p.user_id == user && p.load == Loadable::Ready(()) && p.name != user)
            .await
    }

    async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    fn gets(&self) -> usize {
        self.s.gets.lock().unwrap().len()
    }

    fn sets(&self) -> Vec<ProfileChange> {
        self.s.sets.lock().unwrap().clone()
    }

    fn save(&self, form: &EditForm) {
        self.send(Command::SaveProfile(form.clone()));
    }

    /// The view once the save numbered above `before` was answered.
    async fn saved(&self, before: u64) -> FullProfileView {
        self.profile_when(|p| p.save_seq > before && p.save != SaveState::Saving)
            .await
    }
}

async fn start_with(shared: Shared, store: Store) -> Run {
    let s = Arc::new(shared);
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
    let (gw, rx) = unbounded_channel();
    let fake = Fake(s.clone(), Mutex::new(Some(Realtime::from_channel(rx))));
    let core = Core::start_in_runtime(
        store,
        fake,
        chrono_tz::UTC,
        MediaOptions::default(),
        move || notify.notify_one(),
    );
    let run = Run { core, n, s, gw };
    run.until(|v| v.status == Status::Ready).await;
    run
}

async fn start() -> Run {
    start_with(Shared::default(), Store::open_in_memory().unwrap()).await
}

fn set(form: &mut EditForm, id: FieldId, value: &str) {
    assert!(form.set(&id, value), "{id:?} cannot be set");
}

fn custom(id: &str) -> FieldId {
    FieldId::Custom(id.into())
}

#[tokio::test(start_paused = true)]
async fn shows_fields_in_team_order_without_hidden_or_empty() {
    let r = start().await;
    let mut p = r.loaded("U1").await;
    if p.fields[1].text == "U2" {
        p = r
            .profile_when(|p| p.fields.get(1).is_some_and(|f| f.text != "U2"))
            .await;
    }
    let shown: Vec<(&str, &str)> = p
        .fields
        .iter()
        .map(|f| (f.label.as_str(), f.text.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Desk", SECRET_FIELD),
            ("Manager", "Bo"),
            ("Website", "https://example.com/zed"),
            ("Start date", "March 5, 2021"),
        ]
    );
    assert_eq!(p.fields[1].people[0].user, "U2");
    assert_eq!(p.fields[2].link.as_deref(), Some("https://example.com/zed"));
    assert_eq!(p.contact.email.as_deref(), Some(EMAIL));
    assert_eq!(p.contact.phone.as_deref(), Some(PHONE));
    assert_eq!(p.pronouns, "they/them");
    assert!(p.dm_available && !p.is_self);
    assert!(p.edit_form().is_none(), "only your own profile is edited");
}

#[tokio::test(start_paused = true)]
async fn refetches_only_after_a_minute_and_team_once() {
    let r = start().await;
    r.loaded("U1").await;
    r.send(Command::CloseFullProfile);
    r.until(|v| v.full_profile.is_none()).await;
    r.loaded("U1").await;
    r.settle().await;
    assert_eq!(r.gets(), 1);
    tokio::time::sleep(Duration::from_secs(61)).await;
    r.send(Command::CloseFullProfile);
    r.open("U1");
    r.settle().await;
    assert_eq!(r.gets(), 2);
    assert_eq!(*r.s.teams.lock().unwrap(), 1);
}

#[tokio::test(start_paused = true)]
async fn stale_answer_for_another_person_is_ignored() {
    let r = start().await;
    r.s.held.lock().unwrap().insert("U1".into());
    r.open("U1");
    r.settle().await;
    let b = r.loaded("U2").await;
    r.s.release.notify_one();
    r.settle().await;
    let now = r.core.view().full_profile.clone().unwrap();
    assert_eq!(now, b);
}

#[tokio::test(start_paused = true)]
async fn sign_out_drops_everything_and_late_answers() {
    let r = start().await;
    r.loaded("U2").await;
    r.s.held.lock().unwrap().insert("U1".into());
    r.open("U1");
    r.settle().await;
    r.send(Command::SignOut);
    r.until(|v| matches!(v.status, Status::SignedOut { .. }))
        .await;
    r.s.release.notify_one();
    r.settle().await;
    assert!(r.core.view().full_profile.is_none());
}

#[tokio::test(start_paused = true)]
async fn failed_refresh_keeps_the_old_data() {
    let r = start().await;
    let first = r.loaded("U1").await;
    r.send(Command::CloseFullProfile);
    tokio::time::sleep(Duration::from_secs(61)).await;
    *r.s.fail_get.lock().unwrap() = true;
    r.open("U1");
    let p = r
        .profile_when(|p| matches!(p.load, Loadable::Failed(_)))
        .await;
    assert_eq!(p.contact, first.contact);
    assert_eq!(p.name, first.name);
    // Try again asks once more.
    *r.s.fail_get.lock().unwrap() = false;
    let before = r.gets();
    r.loaded("U1").await;
    assert_eq!(r.gets(), before + 1);
}

#[tokio::test(start_paused = true)]
async fn bots_and_slackbot_ask_nothing() {
    let r = start().await;
    for id in ["USLACKBOT", "UBOT"] {
        r.open(id);
        r.profile_when(|p| p.user_id == id && p.name != id && p.is_bot)
            .await;
    }
    r.settle().await;
    let asked = r.s.gets.lock().unwrap().clone();
    // UBOT is only known to be a bot once users.info answered.
    assert!(!asked.contains(&"USLACKBOT".to_string()), "{asked:?}");
}

#[tokio::test(start_paused = true)]
async fn save_sends_changes_only_and_an_empty_string_to_clear() {
    let r = start().await;
    let mine = r.loaded(ME).await;
    let mut form = mine.edit_form().expect("your own profile");
    set(&mut form, FieldId::Title, "Research & Design");
    set(&mut form, FieldId::Phone, "  ");
    r.save(&form);
    let p = r.saved(mine.save_seq).await;
    assert_eq!(p.save, SaveState::Saved);
    assert_eq!(p.title.as_deref(), Some("Research & Design"));
    assert_eq!(p.contact.phone, None);
    let sent = ProfileChange {
        title: Some("Research & Design".into()),
        phone: Some(String::new()),
        ..Default::default()
    };
    assert!(r.sets() == [sent]);
}

#[tokio::test(start_paused = true)]
async fn saved_name_reaches_the_user_record() {
    let r = start().await;
    let mine = r.loaded(ME).await;
    let mut form = mine.edit_form().unwrap();
    set(&mut form, FieldId::FullName, "Zed Marsh");
    r.save(&form);
    r.saved(mine.save_seq).await;
    r.send(Command::OpenProfile { user_id: ME.into() });
    r.until(|v| v.profile.as_ref().is_some_and(|p| p.name == "Zed Marsh"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn no_change_sends_nothing() {
    let r = start().await;
    let mine = r.loaded(ME).await;
    let mut form = mine.edit_form().unwrap();
    set(&mut form, FieldId::Phone, &format!(" {PHONE} "));
    r.save(&form);
    assert_eq!(r.saved(mine.save_seq).await.save, SaveState::Saved);
    assert!(r.sets().is_empty());
}

#[tokio::test(start_paused = true)]
async fn refused_save_says_why_and_keeps_the_form() {
    let r = start().await;
    let mine = r.loaded(ME).await;
    *r.s.set.lock().unwrap() = Set::Refuse("reserved_name");
    let mut form = mine.edit_form().unwrap();
    set(&mut form, FieldId::DisplayName, "admin");
    r.save(&form);
    let p = r.saved(mine.save_seq).await;
    assert_eq!(
        p.save,
        SaveState::Failed("That name is reserved. Choose another.".into())
    );
    let held = p.edit_form().unwrap();
    let shown = (held.fields.iter()).find(|f| f.id == FieldId::DisplayName);
    assert_eq!(shown.map(|f| f.value.as_str()), Some("Zed"));
    assert_eq!(form.diff().display_name.as_deref(), Some("admin"));
}

#[tokio::test(start_paused = true)]
async fn an_answer_without_the_change_says_so() {
    let r = start().await;
    let mine = r.loaded(ME).await;
    *r.s.set.lock().unwrap() = Set::Ignore;
    let mut form = mine.edit_form().unwrap();
    set(&mut form, FieldId::Title, "Captain");
    r.save(&form);
    let p = r.saved(mine.save_seq).await;
    assert!(matches!(p.save, SaveState::Failed(_)), "{:?}", p.save);
    assert_eq!(p.title.as_deref(), Some("Engineer"));
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_reads_the_profile_and_then_judges() {
    let r = start().await;
    let mine = r.loaded(ME).await;
    *r.s.set.lock().unwrap() = Set::Lose;
    let mut form = mine.edit_form().unwrap();
    set(&mut form, FieldId::Title, "Captain");
    let before = r.gets();
    r.save(&form);
    let p = r.saved(mine.save_seq).await;
    assert_eq!(p.save, SaveState::Saved);
    assert_eq!(p.title.as_deref(), Some("Captain"));
    assert_eq!(r.gets(), before + 1);
}

#[tokio::test(start_paused = true)]
async fn double_save_sends_once() {
    let r = start().await;
    let mine = r.loaded(ME).await;
    *r.s.set.lock().unwrap() = Set::Hold;
    let mut form = mine.edit_form().unwrap();
    set(&mut form, FieldId::Title, "Captain");
    r.save(&form);
    r.save(&form);
    r.settle().await;
    assert_eq!(r.sets().len(), 1);
    // Closed and opened again meanwhile: still saving.
    r.send(Command::CloseFullProfile);
    r.open(ME);
    r.profile_when(|p| p.save == SaveState::Saving).await;
    r.save(&form);
    r.settle().await;
    r.s.release.notify_one();
    r.profile_when(|p| p.save == SaveState::Saved).await;
    assert_eq!(r.sets().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn save_after_close_is_answered_as_failed() {
    let r = start().await;
    let mine = r.loaded(ME).await;
    let mut form = mine.edit_form().unwrap();
    set(&mut form, FieldId::Title, "Captain");
    r.send(Command::CloseFullProfile);
    r.save(&form);
    let v = r.until(|v| v.profile_saved.is_some()).await;
    let answer = v.profile_saved.clone().unwrap();
    assert!(answer.seq > mine.save_seq);
    assert!(answer.failed.is_some());
    assert!(r.sets().is_empty());
}

#[tokio::test(start_paused = true)]
async fn custom_field_change_on_a_real_account_is_never_sent() {
    let r = start().await;
    let mine = r.loaded(ME).await;
    let mut form = mine.edit_form().unwrap();
    assert!(!form.set(&custom("Xdesk"), "Window seat"));
    // Also not when a form says it may.
    let field = form
        .fields
        .iter_mut()
        .find(|f| f.id == custom("Xdesk"))
        .unwrap();
    assert!(!field.enabled && field.reason.is_some());
    field.enabled = true;
    field.value = "Window seat".into();
    r.save(&form);
    assert_eq!(r.saved(mine.save_seq).await.save, SaveState::Saved);
    assert!(r.sets().is_empty());
}

#[tokio::test(start_paused = true)]
async fn custom_fields_are_sent_where_they_can_be_edited() {
    let shared = Shared {
        editable: true,
        ..Default::default()
    };
    let r = start_with(shared, Store::open_in_memory().unwrap()).await;
    let mine = r.loaded(ME).await;
    let mut form = mine.edit_form().unwrap();
    // A user field stays read only; an empty one is offered.
    assert!(!form.set(&custom("Xboss"), "U1"));
    set(&mut form, custom("Xempty"), "now filled");
    set(&mut form, custom("Xsite"), "example.com/new");
    set(&mut form, custom("Xday"), "soon");
    assert_eq!(form.check()[0].0, custom("Xday"));
    r.save(&form);
    assert!(matches!(
        r.saved(mine.save_seq).await.save,
        SaveState::Failed(_)
    ));
    assert!(r.sets().is_empty());
    set(&mut form, custom("Xday"), "2022-01-09");
    let seq = r.core.view().full_profile.as_ref().unwrap().save_seq;
    r.save(&form);
    assert_eq!(r.saved(seq).await.save, SaveState::Saved);
    let sent = &r.sets()[0];
    let value = |id: &str| sent.fields[id].value.as_str();
    assert_eq!(sent.fields.len(), 3);
    assert_eq!(value("Xempty"), "now filled");
    assert_eq!(value("Xsite"), "https://example.com/new");
    assert_eq!(value("Xday"), "2022-01-09");
}

#[tokio::test(start_paused = true)]
async fn check_names_and_limits() {
    let r = start().await;
    let mine = r.loaded(ME).await;
    let words = |id: FieldId, value: &str| {
        let mut form = mine.edit_form().unwrap();
        set(&mut form, id.clone(), value);
        let bad = form.check();
        assert!(bad.iter().all(|b| b.0 == id), "{bad:?}");
        !bad.is_empty()
    };
    for id in [FieldId::FullName, FieldId::DisplayName] {
        assert!(words(id.clone(), "   "));
        assert!(words(id.clone(), "@zed"));
        assert!(words(id.clone(), "see https://example.com"));
        assert!(words(id.clone(), "www.example.com"));
    }
    assert!(words(FieldId::FullName, ""));
    assert!(!words(FieldId::DisplayName, ""));
    assert!(!words(FieldId::FullName, &"é".repeat(50)));
    assert!(words(FieldId::FullName, &"é".repeat(51)));
    assert!(!words(FieldId::DisplayName, &"a".repeat(80)));
    assert!(words(FieldId::DisplayName, &"a".repeat(81)));
}

#[tokio::test(start_paused = true)]
async fn a_change_elsewhere_updates_the_view_but_not_an_open_form() {
    let r = start().await;
    let mine = r.loaded(ME).await;
    let mut form = mine.edit_form().unwrap();
    set(&mut form, FieldId::Phone, NEW_PHONE);
    let mut other = profile(ME);
    other.title = Some("Pilot".into());
    other.email = Some("new@example.com".into());
    r.s.profiles.lock().unwrap().insert(ME.into(), other);
    let event = User {
        title: Some("Pilot".into()),
        ..person(ME)
    };
    r.gw.send(GatewayEvent::Event(Event::UserChange(event)))
        .unwrap();
    let p = r
        .profile_when(|p| p.contact.email.as_deref() == Some("new@example.com"))
        .await;
    assert_eq!(p.title.as_deref(), Some("Pilot"));
    // The form still holds what it was opened with: only what you changed is sent.
    r.save(&form);
    r.saved(p.save_seq).await;
    let sent = ProfileChange {
        phone: Some(NEW_PHONE.into()),
        ..Default::default()
    };
    assert!(r.sets() == [sent]);
}

#[tokio::test(start_paused = true)]
async fn message_closes_the_full_profile() {
    let r = start().await;
    r.loaded("U1").await;
    r.send(Command::OpenDm {
        users: vec!["U1".into()],
    });
    r.until(|v| v.selected.as_deref() == Some("D1") && v.full_profile.is_none())
        .await;
}

#[tokio::test(start_paused = true)]
async fn opening_closes_the_card_and_the_details() {
    let r = start().await;
    r.send(Command::OpenDetails {
        conversation: "C1".into(),
        tab: DetailsTab::Members,
    });
    r.send(Command::OpenProfile {
        user_id: "U1".into(),
    });
    r.until(|v| v.details.is_some() && v.profile.is_some())
        .await;
    r.open("U1");
    r.until(|v| v.full_profile.is_some() && v.details.is_none() && v.profile.is_none())
        .await;
}

#[tokio::test(start_paused = true)]
async fn nothing_private_is_stored_or_printed() {
    let dir = std::env::temp_dir().join(format!("people-t2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cache.sqlite");
    let r = start_with(Shared::default(), Store::open(&path).unwrap()).await;
    r.loaded("U1").await;
    let mine = r.loaded(ME).await;
    let mut form = mine.edit_form().unwrap();
    set(&mut form, FieldId::Phone, NEW_PHONE);
    set(&mut form, FieldId::Title, "Stored title");
    let printed = format!(
        "{form:?} {mine:?} {:?} {:?}",
        Command::SaveProfile(form.clone()),
        r.core.view()
    );
    r.save(&form);
    let p = r.saved(mine.save_seq).await;
    let printed = format!("{printed} {p:?} {:?} {:?}", p.fields, p.contact);
    let secrets = [EMAIL, PHONE, NEW_PHONE, SECRET_FIELD, "they/them"];
    for secret in secrets {
        assert!(!printed.contains(secret), "printed: {printed}");
    }
    let mut bytes = Vec::new();
    for file in std::fs::read_dir(&dir).unwrap() {
        bytes.extend(std::fs::read(file.unwrap().path()).unwrap());
    }
    let found = |s: &str| bytes.windows(s.len()).any(|w| w == s.as_bytes());
    // The title is stored, so the search does see what was written.
    assert!(found("Stored title"));
    for secret in secrets {
        assert!(!found(secret), "stored: {secret}");
    }
}

#[tokio::test(start_paused = true)]
async fn demo_profile_edits_custom_fields() {
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_demo_in_runtime(
        false,
        DemoWorkspace::Main,
        chrono_tz::Europe::Brussels,
        move || notify.notify_one(),
    );
    let until = async |pred: &dyn Fn(&FullProfileView) -> bool| loop {
        if let Some(p) = core.view().full_profile.clone().filter(|p| pred(p)) {
            return p;
        }
        n.notified().await;
    };
    core.send(Command::OpenFullProfile {
        user_id: "UDEMO0".into(),
    });
    let id = until(&|p| p.is_self && p.load == Loadable::Ready(())).await;
    let mut form = id.edit_form().unwrap();
    let site = form.fields.iter().find(|f| f.label == "Website").unwrap();
    let site = site.id.clone();
    set(&mut form, site, "example.com/mine");
    core.send(Command::SaveProfile(form));
    let p = until(&|p| p.save == SaveState::Saved).await;
    assert!(
        p.fields
            .iter()
            .any(|f| f.link.as_deref() == Some("https://example.com/mine"))
    );
}

/// `user_change` of you, with Slack now holding `title`.
fn elsewhere(r: &Run, title: &str) {
    let mut now = profile(ME);
    now.title = Some(title.into());
    r.s.profiles.lock().unwrap().insert(ME.into(), now);
    let user = User {
        title: Some(title.into()),
        ..person(ME)
    };
    r.gw.send(GatewayEvent::Event(Event::UserChange(user)))
        .unwrap();
}

/// The title in the user record, as the profile card reads it.
async fn cached_title(r: &Run) -> Option<String> {
    r.send(Command::OpenProfile { user_id: ME.into() });
    let v = r.until(|v| v.profile.is_some()).await;
    v.profile.as_ref().and_then(|p| p.title.clone())
}

/// Starts a read of your profile that waits for `release`; later reads answer at once.
async fn held_read(r: &Run) {
    r.s.held.lock().unwrap().insert(ME.into());
    r.open(ME);
    r.settle().await;
    r.s.held.lock().unwrap().remove(ME);
}

#[tokio::test(start_paused = true)]
async fn a_read_older_than_a_user_change_is_read_again() {
    let r = start().await;
    held_read(&r).await;
    elsewhere(&r, "Pilot");
    r.settle().await;
    r.s.release.notify_one();
    r.settle().await;
    let p = r.profile_when(|p| p.load == Loadable::Ready(())).await;
    assert_eq!(p.title.as_deref(), Some("Pilot"));
    assert_eq!(cached_title(&r).await.as_deref(), Some("Pilot"));
    assert_eq!(r.gets(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_read_older_than_a_save_does_not_undo_it() {
    let r = start().await;
    let mine = r.loaded(ME).await;
    let mut form = mine.edit_form().unwrap();
    set(&mut form, FieldId::Title, "Captain");
    r.send(Command::CloseFullProfile);
    tokio::time::sleep(Duration::from_secs(61)).await;
    held_read(&r).await;
    r.save(&form);
    r.saved(mine.save_seq).await;
    r.s.release.notify_one();
    r.settle().await;
    let p = r.profile_when(|p| p.load == Loadable::Ready(())).await;
    assert_eq!(p.title.as_deref(), Some("Captain"));
    assert_eq!(cached_title(&r).await.as_deref(), Some("Captain"));
    assert_eq!(r.gets(), 3);
}

#[tokio::test(start_paused = true)]
async fn the_profile_and_the_thread_take_each_others_place() {
    let r = start().await;
    r.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.selected.is_some()).await;
    let thread = Command::OpenThread {
        channel: "C1".into(),
        ts: T1.into(),
    };
    r.send(thread.clone());
    r.until(|v| v.thread.is_some()).await;
    r.loaded("U2").await;
    assert!(r.core.view().thread.is_none());
    r.send(thread.clone());
    let v = r.until(|v| v.thread.is_some()).await;
    assert!(v.full_profile.is_none());
    // Asked right after a thread that is still opening: the profile keeps the pane.
    r.send(Command::CloseThread);
    r.send(thread);
    r.open("U2");
    r.settle().await;
    let v = r.core.view();
    assert!(v.thread.is_none() && v.full_profile.is_some());
}
