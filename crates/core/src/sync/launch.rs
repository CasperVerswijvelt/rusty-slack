//! Starting a core: the launch variants, session and store plumbing, and sign-out cleanup.

use super::recording::{refuse_queued, refuse_signed_out};
use super::sections::SORT_PREF;
#[cfg(feature = "test-support")]
use super::serve::serve;
use super::serve::{Ctx, run};
use super::users::{authors, peers};
use super::{
    ClosedDms, Command, Core, FlushTicket, KEYCHAIN_UNREADABLE, Shared, Status, ViewState,
};
use crate::autocomplete::AcPerson;
use crate::compose::Outgoing;
use crate::custom_emoji::CustomEmoji;
use crate::demo::{self, DemoSource};
use crate::drafts::composer_key;
use crate::media::{ClipKey, ClipLoad, ClipLoadState, next_seq};
use crate::media::{DownloadFolder, MediaOptions};
use crate::model::Model;
use crate::on_view::Prefs;
use crate::source::{DemoWorkspace, SessionClient, SlackSource, Source, api_base};
use crate::uploads::Uploads;
use crate::view_sidebar::Sort;
use crate::vip::VIP_PREF;
use chrono_tz::Tz;
use slack_auth::{SessionStore, StoredSession};
use slack_store::{Store, UserRecord};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tokio::sync::mpsc::UnboundedReceiver;

impl Core {
    /// The app's entry. A session syncs into `<data_dir>/cache-<team_id>.sqlite`
    /// (in memory if that file cannot be opened) and caches media in
    /// `<data_dir>/media/<team_id>`; demo
    /// builds its data here, so the first [`Core::view`] is complete, and keeps media in
    /// memory, clips in a temporary folder ([`crate::remove_demo_media`]). Downloads go to
    /// `downloads`; with none they fail. `on_change` runs on the sync thread after each publish
    /// and media arrival: it should only wake the UI, which then calls [`Core::view`].
    pub fn start(
        data_dir: PathBuf,
        source: Source,
        tz: Tz,
        downloads: impl Into<DownloadFolder>,
        prefs: Prefs,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        let downloads = downloads.into();
        match source {
            Source::Demo { live, workspace } => {
                let (core, ctx, rx) = Self::demo(live, workspace, tz, downloads, prefs, on_change);
                std::thread::Builder::new()
                    .name("slack-core".into())
                    .spawn(move || {
                        // Once a process: it reads the whole temp folder, and the tests start
                        // hundreds of demos in one.
                        static SWEPT: std::sync::Once = std::sync::Once::new();
                        if workspace == DemoWorkspace::Main {
                            SWEPT.call_once(demo::remove_dead_media);
                        }
                        run(ctx, rx)
                    })
                    .expect("spawn sync thread");
                core
            }
            Source::Session(s) => {
                let (store, in_memory) = open_store(&data_dir, &s.team_id);
                let team = s.team_id.clone();
                let media = media_options(&data_dir, Some(&team), downloads);
                let client = session_client(&store, s);
                let team = Some(team);
                Self::start_thread(store, client, tz, media, prefs, on_change, in_memory, team)
            }
        }
    }

    /// The signed-in app's entry. Returns at once with status `Loading`; everything that can
    /// block runs on the sync thread. There the cache of the first team in `sessions` (known
    /// without the Keychain) is published first, then the session is read (which may wait on a
    /// Keychain prompt) and sync starts on the first team that has one; its cache replaces the
    /// preview when that is another team. No session publishes [`Status::NoSession`]; a failed
    /// read publishes an error and reads again on [`Command::Refresh`]; [`Command::SignOut`]
    /// there forgets the previewed team. Media stays in memory (the team is not known yet);
    /// downloads as in [`Core::start`].
    pub fn launch(
        data_dir: PathBuf,
        sessions: impl SessionStore + Send + 'static,
        tz: Tz,
        downloads: impl Into<DownloadFolder>,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        let media = media_options(&data_dir, None, downloads.into());
        let (core, mut rx) = Self::new(ViewState::default(), media, on_change);
        let shared = core.shared.clone();
        std::thread::Builder::new()
            .name("slack-core".into())
            .spawn(move || {
                let team = sessions.team_ids().ok().and_then(|t| t.into_iter().next());
                let mut cached = team.map(|t| {
                    let (store, in_memory) = open_store(&data_dir, &t);
                    let mut model = load_cache(&store);
                    if !model.convs.is_empty() {
                        shared.publish(model.view(tz));
                    }
                    (t, (store, in_memory), model)
                });
                // Errors carry no secrets. A failed read is not "no session": signing in again
                // could replace a session that still exists.
                let mut prefs = Prefs::default();
                let first = loop {
                    if let Ok(s) = sessions.load_all() {
                        break s.into_iter().next();
                    }
                    let preview = |cached: &mut Option<(String, (Store, bool), Model)>,
                                   prefs: &Prefs,
                                   status| {
                        if let Some(c) = cached {
                            c.2.set_prefs(prefs.clone());
                        }
                        let mut v = cached.as_mut().map(|c| c.2.view(tz)).unwrap_or_default();
                        v.status = status;
                        v
                    };
                    let unreadable = Status::Error(KEYCHAIN_UNREADABLE.into());
                    shared.publish(preview(&mut cached, &prefs, unreadable));
                    let mut none = Uploads::default();
                    let (store, uploads) = match &mut cached {
                        Some((_, (store, _), model)) => (Some(&*store), &mut model.uploads),
                        None => (None, &mut none),
                    };
                    match wait_without_session(&mut rx, &shared, true, store, uploads, &mut prefs) {
                        Waited::Retry => {
                            shared.publish(preview(&mut cached, &prefs, Status::Loading))
                        }
                        // Forgets the previewed team, the one the index lists first.
                        Waited::SignOut => {
                            let mut model = match cached {
                                Some((t, store, model)) => {
                                    shared.sign_out();
                                    drop(store);
                                    forget_team(data_dir, t, sessions)();
                                    model
                                }
                                None => Model::default(),
                            };
                            model.status = Status::SignedOut { by_user: true };
                            shared.publish(model.view(tz));
                            return refuse_queued(&mut rx, &shared);
                        }
                        Waited::Gone => return,
                    }
                };
                let Some(s) = first else {
                    let mut model = cached.map(|c| c.2).unwrap_or_default();
                    model.status = Status::NoSession;
                    shared.publish(model.view(tz));
                    return refuse_queued(&mut rx, &shared);
                };
                let ((store, in_memory), mut model) = match cached {
                    Some((t, store, model)) if t == s.team_id => (store, model),
                    previewed => {
                        let store = open_store(&data_dir, &s.team_id);
                        let mut model = load_cache(&store.0);
                        // Another team than the preview: show its cache now, not after sync.
                        if previewed.is_some() {
                            shared.publish(model.view(tz));
                        }
                        (store, model)
                    }
                };
                model.set_prefs(prefs);
                let team = s.team_id.clone();
                model.home_team = Some(team.clone());
                let client = session_client(&store, s);
                let ctx = Ctx::new(store, model, client, shared, tz);
                ctx.in_memory.store(in_memory, Ordering::SeqCst);
                *ctx.forget.lock().unwrap() = Some(forget_team(data_dir, team, sessions));
                run(ctx, rx);
            })
            .expect("spawn sync thread");
        core
    }

    /// One workspace of [`Core::launch_all`]: returns at once with status `Loading` and
    /// `team_id` set. On the sync thread it publishes the team's cache, then reads its saved
    /// session (only this team's Keychain item, which may wait on a prompt) and syncs. No
    /// session publishes [`Status::NoSession`]; a failed read publishes an error and reads
    /// again on [`Command::Refresh`]. [`Command::SignOut`] works in both. Media and
    /// downloads as in [`Core::start`].
    pub fn launch_team(
        data_dir: PathBuf,
        team: String,
        sessions: impl SessionStore + Send + 'static,
        tz: Tz,
        downloads: impl Into<DownloadFolder>,
        prefs: Prefs,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        let media = media_options(&data_dir, Some(&team), downloads.into());
        let first = ViewState {
            team_id: team.clone(),
            ..ViewState::default()
        };
        let (core, mut rx) = Self::new(first, media, on_change);
        // Known before the thread opens it: a quit during a Keychain prompt writes there.
        core.shared
            .unsaved
            .set_path(Some(cache_path(&data_dir, &team)));
        let shared = core.shared.clone();
        std::thread::Builder::new()
            .name("slack-core".into())
            .spawn(move || {
                let (store, in_memory) = open_store(&data_dir, &team);
                let mut model = load_cache(&store);
                let mut prefs = prefs;
                model.set_prefs(prefs.clone());
                model.home_team = Some(team.clone());
                if !model.convs.is_empty() {
                    shared.publish(model.view(tz));
                }
                // Errors carry no secrets. A failed read is not "no session": signing in again
                // could replace a session that still exists.
                let session = loop {
                    let unreadable = match sessions.load(&team) {
                        Ok(Some(s)) => break s,
                        Ok(None) => false,
                        Err(_) => true,
                    };
                    model.status = if unreadable {
                        Status::Error(KEYCHAIN_UNREADABLE.into())
                    } else {
                        Status::NoSession
                    };
                    shared.publish(model.view(tz));
                    let cache = Some(&store);
                    let uploads = &mut model.uploads;
                    let waited = wait_without_session(
                        &mut rx, &shared, unreadable, cache, uploads, &mut prefs,
                    );
                    model.set_prefs(prefs.clone());
                    match waited {
                        Waited::Retry => {
                            model.status = Status::Loading;
                            shared.publish(model.view(tz));
                        }
                        Waited::SignOut => {
                            shared.sign_out();
                            drop(store);
                            forget_team(data_dir, team, sessions)();
                            model.status = Status::SignedOut { by_user: true };
                            shared.publish(model.view(tz));
                            return refuse_queued(&mut rx, &shared);
                        }
                        Waited::Gone => return,
                    }
                };
                let client = session_client(&store, session);
                let ctx = Ctx::new(store, model, client, shared, tz);
                ctx.in_memory.store(in_memory, Ordering::SeqCst);
                *ctx.forget.lock().unwrap() = Some(forget_team(data_dir, team, sessions));
                run(ctx, rx);
            })
            .expect("spawn sync thread");
        core
    }

    /// One [`Core::launch_team`] per team in `sessions.json`, in its order. Reads only the
    /// index here, never a secret. An unreadable index gives none. First deletes the media
    /// earlier builds kept flat in `<data_dir>/media`.
    pub fn launch_all(
        data_dir: PathBuf,
        sessions: impl SessionStore + Clone + Send + 'static,
        tz: Tz,
        downloads: impl Into<DownloadFolder>,
        prefs: Prefs,
        on_change: impl Fn() + Clone + Send + Sync + 'static,
    ) -> Vec<Core> {
        let downloads: DownloadFolder = downloads.into();
        remove_flat_media(&data_dir);
        let teams = sessions.team_ids().unwrap_or_default();
        teams
            .into_iter()
            .map(|team| {
                Self::launch_team(
                    data_dir.clone(),
                    team,
                    sessions.clone(),
                    tz,
                    downloads.clone(),
                    prefs.clone(),
                    on_change.clone(),
                )
            })
            .collect()
    }

    /// Syncs `source` into `store`, media and downloads per `media`. The first [`Core::view`]
    /// shows the cache with status `Loading`; `on_change` is not called for it.
    pub fn start_with<S: SlackSource + 'static>(
        store: Store,
        source: S,
        tz: Tz,
        media: MediaOptions,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        Self::start_thread(
            store,
            source,
            tz,
            media,
            Prefs::default(),
            on_change,
            false,
            None,
        )
    }

    /// [`Core::start_with`]; `in_memory`: the cache file could not be opened. `team`: the team
    /// it runs for, when known before the cache.
    #[allow(clippy::too_many_arguments)]
    fn start_thread<S: SlackSource + 'static>(
        store: Store,
        source: S,
        tz: Tz,
        media: MediaOptions,
        prefs: Prefs,
        on_change: impl Fn() + Send + Sync + 'static,
        in_memory: bool,
        team: Option<String>,
    ) -> Core {
        let mut model = load_cache(&store);
        model.set_prefs(prefs);
        model.home_team = team;
        let (core, rx) = Self::new(model.view(tz), media, on_change);
        let ctx = Ctx::new(store, model, source, core.shared.clone(), tz);
        ctx.in_memory.store(in_memory, Ordering::SeqCst);
        std::thread::Builder::new()
            .name("slack-core".into())
            .spawn(move || run(ctx, rx))
            .expect("spawn sync thread");
        core
    }

    /// [`Source::Demo`] on the current tokio runtime instead of a thread of its own, so a test
    /// can drive the 5 s events with paused time. Panics outside a runtime.
    #[cfg(feature = "test-support")]
    pub fn start_demo_in_runtime(
        live: bool,
        workspace: DemoWorkspace,
        tz: Tz,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        let (core, ctx, rx) = Self::demo(
            live,
            workspace,
            tz,
            None.into(),
            Prefs::default(),
            on_change,
        );
        tokio::spawn(serve(ctx, rx));
        core
    }

    /// [`Core::start_with`] on the current tokio runtime instead of a thread of its own, so a
    /// test can drive its timers with paused time. Panics outside a runtime.
    #[cfg(feature = "test-support")]
    pub fn start_in_runtime<S: SlackSource + 'static>(
        store: Store,
        source: S,
        tz: Tz,
        media: MediaOptions,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        let mut model = load_cache(&store);
        let (core, rx) = Self::new(model.view(tz), media, on_change);
        let ctx = Ctx::new(store, model, source, core.shared.clone(), tz);
        tokio::spawn(serve(ctx, rx));
        core
    }

    /// Every demo workspace, main first, each a [`Source::Demo`] core of its own. Downloads
    /// and `on_change` as in [`Core::start`].
    pub fn demo_workspaces(
        live: bool,
        tz: Tz,
        downloads: impl Into<DownloadFolder>,
        prefs: Prefs,
        on_change: impl Fn() + Send + Sync + Clone + 'static,
    ) -> Vec<Core> {
        let downloads: DownloadFolder = downloads.into();
        [DemoWorkspace::Main, DemoWorkspace::Second]
            .into_iter()
            .map(|workspace| {
                let source = Source::Demo { live, workspace };
                Core::start(
                    PathBuf::new(),
                    source,
                    tz,
                    downloads.clone(),
                    prefs.clone(),
                    on_change.clone(),
                )
            })
            .collect()
    }

    /// The demo: an in-memory [`DemoSource`] run by the normal loop (D27). The cache starts
    /// warm with the same data and the profile's open conversation in full, so the first view
    /// is complete.
    fn demo(
        live: bool,
        workspace: DemoWorkspace,
        tz: Tz,
        downloads: DownloadFolder,
        prefs: Prefs,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> (Core, Arc<Ctx<DemoSource>>, UnboundedReceiver<Command>) {
        let data = demo::build_for(workspace);
        let profile = data.profile;
        let media = MediaOptions {
            clip_dir: Some(demo::media_dir().join(profile.team_id)),
            downloads,
            ..MediaOptions::default()
        };
        let store = Store::open_in_memory().expect("in-memory SQLite");
        demo::fill(&store, &data).expect("demo cache");
        store
            .set_pref(VIP_PREF, &profile.vips.join(","))
            .expect("demo cache");
        // In memory like the rest: the demo writes no file.
        for (key, text, at) in demo::drafts(&data) {
            store.save_draft(&key, text, at).expect("demo cache");
        }
        if workspace == DemoWorkspace::Main {
            store
                .replace_status_recents(&demo::recent_statuses())
                .expect("demo cache");
        }
        let source = DemoSource::new(&data, live, tz);
        source.remember_scheduled(&store).expect("demo cache");
        let mut model = load_cache(&store);
        model.set_prefs(prefs);
        // The first view is built before the context.
        model.vip.writable = crate::vip::vip_writable(true);
        model.status = Status::Ready;
        let msgs = store
            .latest_messages(profile.open, usize::MAX)
            .expect("demo cache");
        for u in store
            .users(&authors(&msgs).into_iter().collect::<Vec<_>>())
            .unwrap_or_default()
        {
            model.users.insert(u.id.clone(), u);
        }
        model.open(profile.open.into(), msgs, false);
        // The whole history is shown.
        model.older.on_server = false;
        let (core, rx) = Self::new(model.view(tz), media, on_change);
        let ctx = Ctx::new(store, model, source, core.shared.clone(), tz);
        (core, ctx, rx)
    }
}

/// What a core without a session got while it waited.
enum Waited {
    /// "Try again": read the session again.
    Retry,
    SignOut,
    /// The [`Core`] was dropped.
    Gone,
}

/// Waits for a command a core without a session can act on: [`Command::SignOut`], and
/// [`Command::Refresh`] when `retry`. Drafts go into `store` (the team's cache) at once, so a
/// flush has nothing left to wait for. A message goes back to its box through `uploads`.
fn wait_without_session(
    rx: &mut UnboundedReceiver<Command>,
    shared: &Shared,
    retry: bool,
    store: Option<&Store>,
    uploads: &mut Uploads,
    prefs: &mut Prefs,
) -> Waited {
    let write = || {
        if let Some(store) = store {
            let _disk = shared.unsaved.lock_disk();
            shared.unsaved.write_into(store);
        }
    };
    let mut unsent = |channel: &str, thread: Option<&str>, out: Outgoing| {
        write();
        let key = composer_key(channel, thread);
        shared.unsaved.taken(&key, &out.typed());
        uploads.restore(&key, out);
        shared.republish(|v| v.composer_restores = uploads.restores.list());
    };
    loop {
        match rx.blocking_recv() {
            Some(Command::Refresh) if retry => return Waited::Retry,
            Some(Command::SignOut) => return Waited::SignOut,
            // The cached rows show: a clip pressed there must not wait for ever.
            Some(Command::LoadClip(key)) => refuse_clip(shared, key),
            Some(cmd @ Command::SendRecording { .. }) => refuse_signed_out(shared, cmd),
            Some(Command::Send {
                channel,
                thread_ts,
                text,
                ..
            }) => unsent(&channel, thread_ts.as_deref(), Outgoing::Text(text)),
            Some(Command::SendDoc {
                conversation,
                thread,
                doc,
                ..
            }) => unsent(&conversation, thread.as_deref(), Outgoing::Doc(doc)),
            Some(Command::SaveDraft { key, .. }) => {
                shared.unsaved.handled(&key);
                write();
            }
            Some(Command::FlushDrafts(FlushTicket(t))) => {
                write();
                shared.flushed(t);
            }
            Some(Command::SetChoices(c)) => prefs.choices = c,
            Some(Command::SetDisplay(d)) => prefs.display = d,
            Some(_) => {}
            None => return Waited::Gone,
        }
    }
}

/// Publishes the shown view again with `key`'s load failed.
fn refuse_clip(shared: &Shared, key: ClipKey) {
    shared.republish(|view| {
        view.clip_load = Some(ClipLoad {
            key,
            state: ClipLoadState::Failed,
            seq: next_seq(),
        });
    });
}

/// What [`Command::SignOut`] removes from disk once the cache is closed.
pub(super) type Forget = Box<dyn FnOnce() + Send>;

/// Deletes `team`'s cache files and media folder, then its saved session (platform store
/// item and `sessions.json` entry). File errors are ignored; a session that could not be
/// deleted comes back at the next launch.
fn forget_team(
    data_dir: PathBuf,
    team: String,
    sessions: impl SessionStore + Send + 'static,
) -> Forget {
    Box::new(move || {
        let path = cache_path(&data_dir, &team);
        for suffix in ["", "-wal", "-shm"] {
            let mut p = path.clone().into_os_string();
            p.push(suffix);
            let _ = std::fs::remove_file(p);
        }
        if let Some(media) = team_media_dir(&data_dir, &team) {
            remove_media_dir(&media);
        }
        let _ = sessions.delete(&team);
    })
}

/// Deletes a team's media folder. Renamed first: a clip download cancelled by the sign-out may
/// still be creating its file, which then fails instead of keeping the folder.
fn remove_media_dir(dir: &Path) {
    let gone = dir.with_extension(GONE);
    let _ = std::fs::remove_dir_all(&gone);
    let renamed = std::fs::rename(dir, &gone).is_ok();
    let _ = std::fs::remove_dir_all(if renamed { &gone } else { dir });
}

/// The extension of a media folder being deleted. Team folders have none.
const GONE: &str = "gone";

/// A client for `s`, aimed at the team url `auth.test` last gave, else the stored one.
fn session_client(store: &Store, s: StoredSession) -> SessionClient {
    let cached = store.workspace().ok().flatten();
    let api = cached
        .and_then(|w| w.team_url.parse().ok())
        .and_then(|u| api_base(&u))
        .unwrap_or_else(|| {
            let mut api = s.team_url.clone();
            api.set_path("/api/");
            api
        });
    let session = slack_api::Session {
        token: s.token,
        d_cookie: s.d_cookie,
    };
    SessionClient::new(session, api)
}

/// Media cached in [`team_media_dir`]; memory only without a data dir (demo) or a team.
fn media_options(data_dir: &Path, team: Option<&str>, downloads: DownloadFolder) -> MediaOptions {
    MediaOptions {
        cache_dir: team.and_then(|t| team_media_dir(data_dir, t)),
        downloads,
        ..MediaOptions::default()
    }
}

/// `<data_dir>/cache-<team>.sqlite`, the team id kept to letters and digits.
fn cache_path(data_dir: &Path, team_id: &str) -> PathBuf {
    data_dir.join(format!("cache-{}.sqlite", file_team(team_id)))
}

/// `<data_dir>/media/<team>`, the team's disk media, the team id kept to letters and digits.
/// `None` without a data dir or a team id left (never the shared `media` folder itself).
pub fn team_media_dir(data_dir: &Path, team_id: &str) -> Option<PathBuf> {
    let team = file_team(team_id);
    (!data_dir.as_os_str().is_empty() && !team.is_empty())
        .then(|| data_dir.join("media").join(team))
}

/// Deletes the files directly in `<data_dir>/media` (every team's media, kept there by earlier
/// builds) and what is left of a signed-out team's folder; the team folders stay. Errors are
/// ignored: the cache is disposable.
fn remove_flat_media(data_dir: &Path) {
    if data_dir.as_os_str().is_empty() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(data_dir.join("media")) else {
        return;
    };
    for e in entries.flatten() {
        if e.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(e.path());
        } else if e.path().extension() == Some(GONE.as_ref()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// The team id as used in file names: letters and digits only.
fn file_team(team_id: &str) -> String {
    team_id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

/// The team's cache file, or an in-memory cache (`true`) when it cannot be opened.
fn open_store(data_dir: &Path, team_id: &str) -> (Store, bool) {
    // A missing directory makes `Store::open` fail, which falls back below.
    let _ = std::fs::create_dir_all(data_dir);
    match Store::open(&cache_path(data_dir, team_id)) {
        Ok(store) => (store, false),
        Err(_) => (Store::open_in_memory().expect("in-memory SQLite"), true),
    }
}

/// The prefs, real and handle names of every cached user, lowercased.
fn cached_names(users: &[UserRecord]) -> HashSet<String> {
    let people = users
        .iter()
        .map(|u| AcPerson::from_record(u, false, Default::default()));
    people
        .flat_map(|p| [p.name, p.real_name, p.handle])
        .map(|n| n.chars().flat_map(char::to_lowercase).collect())
        .collect()
}

/// The cached sidebar. An unreadable cache starts empty; sync refills it.
fn load_cache(store: &Store) -> Model {
    let mut m = Model::default();
    if let Ok(Some(ws)) = store.workspace() {
        m.workspace_name = ws.team_name;
        m.workspace_url = ws.team_url;
        m.self_id = Some(ws.self_user_id).filter(|id| !id.is_empty());
        m.team_id = Some(ws.team_id).filter(|id| !id.is_empty());
        m.workspace_icon = ws.icon_url;
    }
    m.convs = store.conversations().unwrap_or_default();
    m.set_emoji(CustomEmoji::from_pairs(
        store.custom_emoji().unwrap_or_default(),
    ));
    let peers = peers(&m.convs);
    for u in store.users(&peers).unwrap_or_default() {
        m.users.insert(u.id.clone(), u);
    }
    let known = store.known_users().unwrap_or_default();
    m.users.set_cached(&known);
    m.cached_names = Arc::new(cached_names(&known));
    m.load_drafts(store.drafts_timed().unwrap_or_default());
    crate::outbox::load(store, &mut m);
    m.recents = store.recents().unwrap_or_default();
    m.searches = store.searches().unwrap_or_default();
    m.status_kept.recents = store.status_recents().unwrap_or_default();
    m.status_kept.pause = store.status_pause().unwrap_or_default();
    let sort = store.pref(SORT_PREF).unwrap_or_default();
    let sort = sort.map_or(Sort::default(), |s| Sort::from_pref(&s));
    let vips = store.pref(VIP_PREF).ok().flatten().unwrap_or_default();
    m.start_changes(store.muted().unwrap_or_default(), sort, &vips);
    for u in store.users(&m.vip.users).unwrap_or_default() {
        m.users.insert(u.id.clone(), u);
    }
    super::vip::load(store, &mut m);
    let sections = store.sections().unwrap_or_default();
    m.layout.sections = (!sections.is_empty()).then_some(sections);
    m.closed = ClosedDms::load(store);
    m.layout.collapsed = store.collapsed().unwrap_or_default().into_iter().collect();
    super::sidebar_filter::load(store, &mut m);
    super::section_layout::load(store, &mut m);
    super::side_choices::load(store, &mut m);
    m
}

#[cfg(all(test, unix))]
mod bench;
#[cfg(test)]
mod lock_order;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::on_view::Choices;
    use crate::{Display, OnView};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn a_choice_made_while_signed_out_is_kept() {
        let media = MediaOptions::default();
        let (core, mut rx) = Core::new(ViewState::default(), media, || {});
        let prefs = Prefs {
            display: Display {
                clock: crate::HourClock::Twelve,
                ..Display::default()
            },
            choices: Choices {
                on_view: OnView::NewestUnread,
                ..Choices::default()
            },
        };
        assert_ne!(prefs.display, Display::default());
        core.send(Command::SetChoices(prefs.choices.clone()));
        core.send(Command::SetDisplay(prefs.display));
        core.send(Command::Refresh);
        let mut kept = Prefs::default();
        let uploads = &mut Uploads::default();
        wait_without_session(&mut rx, &core.shared, true, None, uploads, &mut kept);
        assert_eq!(kept, prefs);
    }

    /// A view built before a newer one is never stored after it, however the publishing threads
    /// are scheduled.
    #[test]
    fn publishes_from_several_threads_never_go_back() {
        let (core, ctx, _rx) = Core::demo(
            false,
            DemoWorkspace::Main,
            chrono_tz::UTC,
            None.into(),
            Prefs::default(),
            || {},
        );
        let number = || core.view().workspace_name.parse::<u64>().unwrap_or(0);
        // An empty model builds a view fast, so the threads meet often.
        *ctx.model.lock().unwrap() = Model::default();
        ctx.model.lock().unwrap().workspace_name = "0".into();
        ctx.publish();
        let done = AtomicBool::new(false);
        std::thread::scope(|s| {
            let writers: Vec<_> = (0..16)
                .map(|_| {
                    s.spawn(|| {
                        for _ in 0..2000 {
                            {
                                let mut m = ctx.model.lock().unwrap();
                                let n: u64 = m.workspace_name.parse().unwrap();
                                m.workspace_name = (n + 1).to_string();
                            }
                            ctx.publish();
                        }
                    })
                })
                .collect();
            s.spawn(|| {
                let mut newest = 0;
                while !done.load(Ordering::SeqCst) {
                    let seen = number();
                    assert!(seen >= newest, "view {seen} after view {newest}");
                    newest = seen;
                }
            });
            for w in writers {
                w.join().unwrap();
            }
            done.store(true, Ordering::SeqCst);
        });
        assert_eq!(number(), 16 * 2000);
    }
}
