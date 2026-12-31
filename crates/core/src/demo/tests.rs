use super::slack::api_file;
use super::*;
use crate::source::{ChannelAdminSource, PeopleSource};

/// FNV-1a: a stable digest of the generated data.
fn digest(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Snaps and the scroll bench depend on the main demo's data and ids staying as they are.
/// Phase 5 channels and people come after `build` (`demo_channels`).
/// (T8 gave #firehose one mention of you, near its end and one `@here`, so the default view shows every mention kind.)
#[test]
fn main_demo_unchanged() {
    let d = build();
    assert_eq!(d.convs.len(), 8);
    assert_eq!(d.users.len(), 6);
    assert_eq!(d.messages.len(), 11_472);
    let all = format!("{:?}{:?}{:?}", d.convs, d.users, d.messages);
    // Phase 5 T7 added `is_bot` and `deleted` to users, phase 7 T3a `attachments`, `blocks` and
    // `pinned_to` to messages (all empty here), phase 7 T7a the profile and status fields to
    // users (all `None`), phase 8 T2b `rich_text` to messages (all empty): the data itself did
    // not change. Phase 8 T11b rewrote one #firehose message so the keyword "release" shows
    // highlighted (intended demo data). The image viewer added `permalink` to files (the demo's
    // images carry one for Copy link to file). Interactive blocks added `bot_id` and `app_id`, and
    // bot avatars `bot`, to messages (all `None`). Clips added `clip` to files (all empty). Text previews added `mode`, `preview` and the
    // line fields to files (all empty), of which `lines_more` went again.
    // Files got `alt`: some of #design's pictures have a description (intended demo data).
    // Files got `user` (`None` here; `decorate::fill` sets the author).
    // Messages got `files_deleted` (all false).
    // The reply bar gave messages `reply_users` and #engineering three threads (of 12, 3 and 1
    // replies; intended demo data).
    // Messages got `root` (`None`), and #random and #design one reply also sent to the channel
    // each: of a parent too long for a line, and of one older than a page (intended demo data).
    // Files got `access` (all `None`).
    // One #general message is a `/me` one (intended demo data).
    // Files got `edit_link` (all `None`).
    assert_eq!(digest(&all), 12_986_014_464_223_435_547);
}

/// Each demo workspace mutes a conversation with unreads, and its sidebar row shows it.
#[tokio::test(start_paused = true)]
async fn demo_has_a_muted_channel() {
    for w in [DemoWorkspace::Main, DemoWorkspace::Second] {
        let d = build_for(w);
        assert!(!d.profile.muted.is_empty());
        for id in d.profile.muted {
            let c = d
                .convs
                .iter()
                .find(|c| c.id == *id)
                .expect("muted conversation");
            assert!(c.unread, "{id} has unreads");
        }
        let core = crate::Core::start_demo_in_runtime(false, w, chrono_tz::UTC, || {});
        tokio::time::sleep(Duration::from_millis(50)).await;
        let v = core.view();
        let muted: Vec<_> = v
            .sections
            .iter()
            .flat_map(|s| &s.rows)
            .filter(|r| r.muted)
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(muted, d.profile.muted);
    }
}

/// The messages after a ts come back as one run.
#[tokio::test]
async fn after_is_contiguous() {
    let data = build();
    let src = DemoSource::new(&data, false, chrono_tz::UTC);
    let all = src
        .read(|s| s.latest_messages(GENERAL, usize::MAX))
        .unwrap();
    assert!(all.len() > 120);
    let (msgs, newer) = crate::window::after(&src, GENERAL, &all[10].ts, 25)
        .await
        .unwrap();
    assert!(newer);
    let got: Vec<_> = msgs.iter().map(|m| m.ts.as_str()).collect();
    let want: Vec<_> = all[11..36].iter().map(|m| m.ts.as_str()).collect();
    assert_eq!(got, want);
}

/// `api_file` is the inverse of `sync::file_record` for every demo file.
#[test]
fn demo_files_round_trip() {
    let files: Vec<FileRecord> = build().messages.into_iter().flat_map(|m| m.files).collect();
    assert!(files.iter().any(|f| !f.thumbs.is_empty()));
    for f in files {
        assert_eq!(crate::sync::file_record(api_file(f.clone())), f);
    }
}

/// #links holds one message of each rich kind, every image is generated demo media, and
/// round trip through the API form gives the stored content back.
#[test]
fn links_channel_has_every_kind_with_demo_media() {
    use crate::rows::content::{AttachmentKind, BlockRow};
    let d = build_for(DemoWorkspace::Main);
    let msgs: Vec<_> = d
        .messages
        .iter()
        .filter(|m| m.channel == "CDEMOLNK")
        .collect();
    assert_eq!(msgs.len(), 12);
    let attachments: Vec<_> = msgs.iter().flat_map(|m| &m.attachments).collect();
    assert_eq!(attachments.len(), 8);
    assert!(msgs.iter().any(|m| !m.blocks.is_empty()));
    for m in &msgs {
        let api = api_message((*m).clone());
        let back = crate::sync::records("CDEMOLNK", vec![api]).remove(0);
        assert_eq!(back.attachments, m.attachments);
        assert_eq!(back.blocks, m.blocks);
        assert_eq!(back.bot, m.bot);
    }
    // Every image key is generated (and so never proxied).
    struct N;
    impl crate::mrkdwn::NameLookup for N {
        fn user(&self, _: &str) -> Option<String> {
            None
        }
        fn channel(&self, _: &str) -> Option<String> {
            None
        }
    }
    let owned: Vec<MessageRecord> = msgs.iter().map(|m| (*m).clone()).collect();
    let ctx = crate::RowContext {
        self_id: Some("UDEMO0"),
        ..Default::default()
    };
    let rows = crate::message_rows(&owned, &N, chrono_tz::UTC, ctx);
    let mut keys = Vec::new();
    let mut kinds = Vec::new();
    let mut hideable = 0;
    for r in &rows {
        for a in &r.attachments {
            kinds.push(a.kind);
            hideable += usize::from(a.can_hide);
            keys.extend(a.image.iter().map(|p| p.preview.key.clone()));
            keys.extend(a.thumb.iter().map(|p| p.preview.key.clone()));
            keys.extend(a.footer_icon.clone());
            keys.extend(a.service.iter().filter_map(|s| s.icon.clone()));
            keys.extend(a.author.iter().filter_map(|s| s.icon.clone()));
            if let Some(f) = &a.forward {
                keys.extend(f.avatar.clone());
            }
        }
        for b in &r.blocks {
            match b {
                BlockRow::Section { image, .. } => keys.extend(image.iter().map(|i| i.key.clone())),
                BlockRow::Image { preview, .. } => keys.push(preview.key.clone()),
                BlockRow::Context(items) => {
                    for i in items {
                        if let crate::rows::content::ContextItem::Image { key, .. } = i {
                            keys.push(key.clone());
                        }
                    }
                }
                _ => {}
            }
        }
    }
    assert!(keys.len() >= 10);
    for k in keys {
        assert!(media::generate(&k.0).is_some(), "{}", k.0);
    }
    // The alert has a live link and a disabled control.
    let controls = rows.iter().flat_map(|r| &r.blocks).flat_map(|b| match b {
        BlockRow::Actions(c) => c.as_slice(),
        _ => &[],
    });
    let (live, off): (Vec<_>, Vec<_>) = controls.partition(|c| c.control.enabled);
    assert!(!live.is_empty() && !off.is_empty());
    assert!(kinds.contains(&AttachmentKind::Unfurl));
    assert!(kinds.contains(&AttachmentKind::Bot));
    assert!(kinds.contains(&AttachmentKind::Forward));
    assert_eq!(hideable, 1, "one unfurl of yours");
    let pictures: Vec<_> = rows
        .iter()
        .flat_map(|r| &r.attachments)
        .filter_map(|a| a.picture.as_ref())
        .collect();
    assert_eq!(
        pictures.len(),
        1,
        "the GIF is the one picture-only attachment"
    );
    assert_eq!(pictures[0].title_text().as_deref(), Some("rolling ball"));
    assert_eq!(pictures[0].natural, Some((200, 150)));
}

/// The clips of #help-desk load to disk, the one in the thread too. They have what the drawing
/// needs, and the one that cannot play has no poster.
#[tokio::test]
async fn demo_clips_load_from_a_temporary_folder() {
    use crate::{ClipKey, ClipKind, ClipLoadState, Command};
    let d = build_for(DemoWorkspace::Main);
    let msgs = d.messages.iter().filter(|m| m.channel == "CDEMOHLP");
    let clips: Vec<_> = msgs.filter(|m| !m.files.is_empty()).collect();
    assert_eq!(clips.len(), 6);
    let wake = Arc::new(tokio::sync::Notify::new());
    let woken = wake.clone();
    let main = DemoWorkspace::Main;
    let core = crate::Core::start_demo_in_runtime(false, main, chrono_tz::UTC, move || {
        woken.notify_one();
    });
    let mut seen = Vec::new();
    for m in clips {
        let f = &m.files[0];
        assert_eq!(crate::sync::file_record(api_file(f.clone())), *f);
        let row = crate::view::file_row(f).clip.expect("a clip");
        if let Some(p) = &row.poster {
            assert!(media::generate(&p.key.0).is_some());
        }
        seen.push((row.kind, row.poster.is_some(), row.wave.is_some()));
        core.send(Command::LoadClip(ClipKey {
            channel: m.channel.clone(),
            ts: m.ts.clone(),
            file_id: f.id.clone(),
        }));
        let path = loop {
            let load = core.view().clip_load.clone();
            match load.filter(|l| l.key.file_id == f.id).map(|l| l.state) {
                Some(ClipLoadState::Ready(path)) => break path,
                Some(ClipLoadState::Loading) | None => wake.notified().await,
                Some(s) => panic!("{}: {s:?}", f.id),
            }
        };
        assert!(path.starts_with(clips::media_dir().join("TDEMO")));
        assert_eq!(std::fs::metadata(&path).unwrap().len(), f.size.unwrap());
    }
    let (video, audio) = (ClipKind::Video, ClipKind::Audio);
    let want = [
        (video, true, false),
        (video, true, false),
        (audio, false, true),
        (audio, false, false),
        (video, false, false),
        (audio, false, true),
    ];
    assert_eq!(seen, want);
    crate::remove_demo_media();
    assert!(!clips::media_dir().exists());
}

/// A killed demo's folder goes at the next start, a running one's stays.
#[cfg(target_os = "macos")]
#[test]
fn clips_of_a_dead_demo_are_removed() {
    let folder = |pid: u32| {
        // The folder name a demo of `pid` would use, in the temp folder itself.
        let dir = tempfile::Builder::new()
            .prefix(&format!("rusty-slack-demo-{pid}"))
            .rand_bytes(0)
            .tempdir()
            .unwrap();
        std::fs::create_dir_all(dir.path().join("TDEMO")).unwrap();
        dir
    };
    let mut child = std::process::Command::new("true").spawn().unwrap();
    child.wait().unwrap();
    let dead = folder(child.id());
    // The test runner started this process and waits for it.
    let alive = folder(std::os::unix::process::parent_id());
    clips::remove_dead_media();
    assert!(!dead.path().exists() && alive.path().exists());
}

/// The demo GIF is a real animation: several frames, the size its attachment reports.
#[test]
fn demo_gif_is_animated() {
    let (bytes, mime) = media::generate("demo:image-gif").unwrap();
    assert_eq!(mime, "image/gif");
    let mut dec = gif::DecodeOptions::new()
        .read_info(std::io::Cursor::new(bytes))
        .unwrap();
    assert_eq!((dec.width(), dec.height()), (200, 150));
    let mut frames = 0;
    while dec.read_next_frame().unwrap().is_some() {
        frames += 1;
    }
    assert_eq!(frames, 12);
}

/// A demo forward lands in the destination as a forward card with the note.
#[tokio::test(start_paused = true)]
async fn demo_forward_posts_a_card() {
    let data = build();
    let src = DemoSource::new(&data, false, chrono_tz::UTC);
    let from = data.messages.iter().find(|m| m.channel == GENERAL).unwrap();
    let ts = src
        .chat_share_message(GENERAL, &from.ts, "CDEMOLNK", "see this")
        .await
        .unwrap();
    let got = src.read(|s| s.thread_messages("CDEMOLNK", &ts)).unwrap();
    let m = got.iter().find(|m| m.ts == ts).expect("the card message");
    assert_eq!(m.text, "see this");
    let a = &m.attachments[0];
    assert!(a.is_share && a.is_msg_unfurl);
    assert_eq!(a.ts.as_deref(), Some(from.ts.as_str()));
    assert_eq!(a.text.as_deref(), Some(from.text.as_str()));
    let prefs = src.users_prefs_get(&["emoji_use"]).await.unwrap();
    assert!(prefs["emoji_use"].as_str().unwrap().contains("eyes"));
}

/// The demo starts with two scheduled messages (#general and a DM); writes stay in memory.
#[tokio::test(start_paused = true)]
async fn demo_scheduled_messages_in_memory() {
    let data = build();
    let src = DemoSource::new(&data, false, chrono_tz::UTC);
    let (list, next) = src.chat_scheduled_list(None).await.unwrap();
    assert_eq!(next, None);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].channel, GENERAL);
    assert!(list[1].channel.starts_with('D'));
    let new = src
        .chat_schedule_message(GENERAL, list[0].post_at + 60, "later", None)
        .await
        .unwrap();
    assert_eq!(src.chat_scheduled_list(None).await.unwrap().0.len(), 3);
    src.chat_delete_scheduled(GENERAL, &new.id).await.unwrap();
    assert!(src.chat_delete_scheduled(GENERAL, &new.id).await.is_err());
    assert_eq!(src.chat_scheduled_list(None).await.unwrap().0.len(), 2);
    // A document keeps its blocks, so an edit (#41) starts from them.
    let doc = crate::Doc::from_mrkdwn("edited *text*");
    let blocks = doc.to_blocks(&Default::default());
    let new = src
        .schedule_blocks(GENERAL, list[0].post_at, &blocks, None)
        .await
        .unwrap();
    assert_eq!(new.blocks, blocks);
    assert_eq!(new.text, "edited *text*");
}

/// An uploaded PNG posts as an image preview whose bytes the demo serves back.
#[tokio::test(start_paused = true)]
async fn demo_uploaded_image_posts_as_preview() {
    let data = build();
    let src = DemoSource::new(&data, false, chrono_tz::UTC);
    let (bytes, _) = media::generate("demo:image-wide").unwrap();
    let len = bytes.len() as u64;
    let slot = src
        .get_upload_url("wide.png", len, Some("Low sun"))
        .await
        .unwrap();
    src.upload_bytes(&slot, std::io::Cursor::new(bytes.clone()), len, |_| {})
        .await
        .unwrap();
    let done = src
        .complete_upload(
            &[(slot.file_id.clone(), "wide".into())],
            Some(GENERAL),
            None,
            None,
        )
        .await
        .unwrap();
    let m = src
        .read(|s| s.thread_messages(GENERAL, done.message_ts.as_deref().unwrap()))
        .unwrap();
    let f = &m
        .iter()
        .find(|m| Some(&m.ts) == done.message_ts.as_ref())
        .unwrap()
        .files[0];
    assert_eq!(f.title.as_deref(), Some("wide"));
    assert_eq!(f.alt.as_deref(), Some("Low sun"));
    let key = f.url_private.clone().expect("a media key");
    assert!(key.starts_with("demo:"));
    assert_eq!((f.original_w, f.original_h), (Some(720), Some(405)));
    assert_eq!(f.thumbs[0].url, key);
    assert_eq!(src.get_media(&key, usize::MAX).await.unwrap().bytes, bytes);
}

/// A snippet posts as a message with a text file of its type.
#[tokio::test(start_paused = true)]
async fn demo_snippet_posts_as_a_file_of_its_type() {
    let src = DemoSource::new(&build(), false, chrono_tz::UTC);
    let slot = src.get_snippet_upload_url("a.py", 5, Some("python"));
    let slot = slot.await.unwrap();
    src.upload_bytes(&slot, std::io::Cursor::new(b"x = 1"), 5, |_| {})
        .await
        .unwrap();
    let files = [(slot.file_id.clone(), "a.py".into())];
    let done = src.complete_upload(&files, Some(GENERAL), None, None);
    let ts = done.await.unwrap().message_ts.unwrap();
    let m = src.read(|s| s.thread_messages(GENERAL, &ts)).unwrap();
    let f = &m.iter().find(|m| m.ts == ts).unwrap().files[0];
    assert_eq!(
        (
            f.name.as_deref(),
            f.filetype.as_deref(),
            f.mimetype.as_deref()
        ),
        (Some("a.py"), Some("python"), Some("text/plain"))
    );
}

/// Phase 8 T4: two user groups (you in one), a skin tone pref, and an edge search that knows
/// people the workspace's own users do not include.
#[tokio::test(start_paused = true)]
async fn demo_serves_groups_skin_tone_and_edge_search() {
    let data = build();
    let src = DemoSource::new(&data, false, chrono_tz::UTC);
    let groups = src.usergroups_list(true).await.unwrap();
    assert_eq!(groups.len(), 2);
    assert!(groups[0].users.contains(&SELF.to_string()));
    assert!(!groups[1].users.contains(&SELF.to_string()));
    assert!(
        src.usergroups_list(false).await.unwrap()[0]
            .users
            .is_empty()
    );
    let prefs = src.users_prefs_get(&["preferred_skin_tone"]).await.unwrap();
    assert_eq!(prefs["preferred_skin_tone"], "3");
    let found = src
        .edge_users_search("T1", "ritchie", 25, None)
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    assert!(!data.users.iter().any(|u| u.id == found[0].id));
    // A known person comes back too.
    assert!(
        src.edge_users_search("T1", "ada", 25, None)
            .await
            .unwrap()
            .iter()
            .any(|u| u.id == "UDEMO1")
    );
}

/// Phase 8 T10a: the notification prefs at boot and on read, and writes shown by the next read.
#[tokio::test(start_paused = true)]
async fn demo_notify_prefs_serve_and_write() {
    use crate::notify_prefs::{Level, NotifyPrefs};
    let src = DemoSource::new(&build(), false, chrono_tz::UTC);
    let boot = src.user_boot().await.unwrap();
    let p = NotifyPrefs::from_prefs(&boot.notify_prefs);
    assert_eq!(
        (p.global, p.keywords.clone()),
        (Level::Mentions, vec!["release".into()])
    );
    assert_eq!(p.channels[GENERAL].desktop, Some(Level::Everything));
    assert!(!p.mute_sounds);
    assert_eq!(boot.muted_ids(), ["CDEMORND"]);
    let global = slack_api::NotifyTarget::Global;
    let general = slack_api::NotifyTarget::Channel(GENERAL.into());
    src.prefs_set_notification("global_desktop", "everything", &global, false)
        .await
        .unwrap();
    src.prefs_set_notification("desktop", "nothing", &general, true)
        .await
        .unwrap();
    src.prefs_set_notification(
        "muted",
        "false",
        &slack_api::NotifyTarget::Channel("CDEMORND".into()),
        false,
    )
    .await
    .unwrap();
    src.prefs_set("muted_channels", "").await.unwrap();
    src.prefs_set("mute_sounds", "true").await.unwrap();
    let read = src.users_prefs_get(&slack_api::NOTIFY_PREFS).await.unwrap();
    let p = NotifyPrefs::from_prefs(&read);
    assert_eq!(p.global, Level::Everything);
    assert_eq!(p.channels[GENERAL].desktop, Some(Level::Nothing));
    assert!(p.mute_sounds);
    assert!(src.user_boot().await.unwrap().muted_ids().is_empty());
}

/// Phase 8 T10b: a weekday schedule from 22:00 to 08:00 (off), no snooze at start; snoozes,
/// ends and schedule writes are served locally and shown by the next read.
#[tokio::test(start_paused = true)]
async fn demo_dnd_serves_schedule_and_snooze() {
    use crate::notify_prefs::{Days, DndSchedule};
    let src = DemoSource::new(&build(), false, chrono_tz::UTC);
    let boot = src.user_boot().await.unwrap();
    let s = DndSchedule::from_prefs(&boot.notify_prefs).unwrap();
    assert!(!s.enabled);
    assert_eq!((s.days, s.start, s.end), (Days::Weekdays, (22, 0), (8, 0)));
    let info = src.dnd_info().await.unwrap();
    assert!(!info.snooze_enabled);
    let info = src.dnd_set_snooze(30).await.unwrap();
    assert!(info.snooze_enabled && info.snooze_end.is_some());
    assert!(src.dnd_info().await.unwrap().snooze_enabled);
    src.dnd_end_snooze().await.unwrap();
    assert!(!src.dnd_info().await.unwrap().snooze_enabled);
    let every = DndSchedule {
        days: Days::Every,
        ..s
    };
    src.prefs_set_many(&every.to_prefs()).await.unwrap();
    let read = src.users_prefs_get(&slack_api::NOTIFY_PREFS).await.unwrap();
    assert_eq!(DndSchedule::from_prefs(&read), Some(every));
}

/// Files match by name, newest first, with the message modifiers; people as the edge search.
#[tokio::test(start_paused = true)]
async fn demo_searches_files_and_people() {
    let src = DemoSource::new(&build(), false, chrono_tz::UTC);
    let first = src.search_files("landscape", 1).await.unwrap();
    assert_eq!(first.files.len(), 20);
    assert!(first.has_more);
    let last = src.search_files("landscape", 2).await.unwrap();
    assert!(!last.files.is_empty() && !last.has_more);
    assert_eq!(first.total, Some((20 + last.files.len()) as u32));
    let all: Vec<_> = first.files.iter().chain(&last.files).collect();
    assert!(all.windows(2).all(|w| w[0].created >= w[1].created));
    for f in &all {
        assert!(f.file.name.as_deref().unwrap().contains("landscape"));
        assert!(!f.shares.is_empty());
    }

    let by_ada = src
        .search_files("design from:<@UDEMO1>", 1)
        .await
        .unwrap()
        .files;
    assert!(!by_ada.is_empty());
    assert!(by_ada.iter().all(|f| f.user.as_deref() == Some("UDEMO1")));
    let none = src.search_files("nothing-matches", 1).await.unwrap();
    assert_eq!(
        (none.files.len(), none.total, none.has_more),
        (0, Some(0), false)
    );

    let people = src.search_people("T1", "ada", 1).await.unwrap();
    assert!(people.people.iter().any(|u| u.id == "UDEMO1"));
    assert!(!people.has_more);
    assert!(
        src.search_people("T1", "ada", 2)
            .await
            .unwrap()
            .people
            .is_empty()
    );
}

/// A closed demo DM is not listed open by the next boot, until a message or an open.
#[tokio::test]
async fn closed_dm_leaves_boot_until_opened() {
    let src = DemoSource::new(&build(), false, chrono_tz::UTC);
    let is_open = async |id: &str| {
        let boot = src.user_boot().await.unwrap();
        let own = boot.ims.iter().find(|c| c.id == id).unwrap().is_open;
        let listed = boot.is_open.iter().any(|o| o == id);
        assert_eq!(own, Some(listed));
        listed
    };
    let dm = src
        .convs()
        .unwrap()
        .into_iter()
        .find(|c| c.dm_peer.is_some());
    let dm = dm.unwrap();
    assert!(is_open(&dm.id).await);
    src.conversations_close(&dm.id).await.unwrap();
    assert!(!is_open(&dm.id).await);
    let id = src.open_conversation(&[dm.dm_peer.clone().unwrap()]).await;
    assert_eq!(id.unwrap(), dm.id);
    assert!(is_open(&dm.id).await);
    src.conversations_close(&dm.id).await.unwrap();
    src.resume_conversation(&dm.id).await.unwrap();
    assert!(is_open(&dm.id).await);
    src.conversations_close(&dm.id).await.unwrap();
    let newer = ConversationRecord {
        latest_ts: Some(src.next_ts()),
        ..dm.clone()
    };
    src.write(|s| s.put_conversations(&[newer])).unwrap();
    assert!(is_open(&dm.id).await);
    assert!(src.conversations_close(MAIN.open).await.is_err());
}

/// Every demo person has invented contact data, and a profile edit shows in the next read.
#[tokio::test(start_paused = true)]
async fn demo_profiles_read_and_change() {
    let mut data = build();
    channels::extend(&mut data);
    let src = DemoSource::new(&data, false, chrono_tz::UTC);
    let team = src.team_profile().await.unwrap();
    let edge = src.edge_users_search("T1", "", 100, None).await.unwrap();
    let ids = data
        .users
        .iter()
        .filter(|u| !u.is_bot)
        .map(|u| u.id.clone());
    let mut phones = std::collections::HashSet::new();
    for id in ids.chain(edge.iter().map(|u| u.id.clone())) {
        let p = src.profile_get(&id).await.unwrap();
        assert!(p.title.is_some(), "{id}");
        assert!(p.email.unwrap().ends_with("@example.com"), "{id}");
        let phone = p.phone.unwrap();
        assert!(phone.starts_with("+1 555 01"), "{id} {phone}");
        phones.insert((id, phone));
        assert!(
            p.fields
                .keys()
                .all(|k| team.fields.iter().any(|f| &f.id == k))
        );
        assert_eq!(p.fields.len(), 5);
    }
    let numbers: std::collections::HashSet<_> = phones.iter().map(|p| &p.1).collect();
    let people: std::collections::HashSet<_> = phones.iter().map(|p| &p.0).collect();
    assert_eq!(numbers.len(), people.len());

    let before = src.profile_get(SELF).await.unwrap();
    let field = before.fields.keys().next().unwrap().clone();
    let change = slack_api::ProfileChange {
        title: Some("Lead".into()),
        phone: Some(String::new()),
        fields: [(field.clone(), Default::default())].into(),
        ..Default::default()
    };
    let answer = src.profile_set(&change).await.unwrap();
    assert_eq!(answer, src.profile_get(SELF).await.unwrap());
    assert_eq!(answer.title.as_deref(), Some("Lead"));
    assert_eq!(answer.phone, None);
    assert!(!answer.fields.contains_key(&field));
    assert_eq!(answer.email, before.email);
    let user = src.user_info(SELF).await.unwrap();
    assert_eq!(user.title.as_deref(), Some("Lead"));
}

/// A group's members, and a message that mentions a group.
#[tokio::test(start_paused = true)]
async fn demo_groups_have_members_and_a_mention() {
    let mut data = build();
    channels::extend(&mut data);
    let src = DemoSource::new(&data, false, chrono_tz::UTC);
    let groups = src.usergroups_list(true).await.unwrap();
    for g in &groups {
        assert_eq!(src.usergroup_users(&g.id).await.unwrap(), g.users);
    }
    assert!(src.usergroup_users("SNOPE").await.is_err());
    assert!(data.messages.iter().any(|m| {
        groups.iter().any(|g| {
            m.text
                .contains(&format!("<!subteam^{}|@{}>", g.id, g.handle))
        })
    }));
}

#[tokio::test(start_paused = true)]
async fn demo_orders_bookmarks_and_removes_a_folder_with_its_links() {
    const GENERAL: &str = "CDEMOGEN";
    let src = DemoSource::new(&build(), false, chrono_tz::UTC);
    let ids = async || -> Vec<String> {
        let list = src.bookmarks_list(GENERAL).await.unwrap();
        list.into_iter().map(|b| b.id).collect()
    };
    let folder = src.bookmark_folder_add(GENERAL, "Specs", None).await;
    let folder = folder.unwrap().unwrap().id;
    src.bookmarks_add(GENERAL, "Spec", "https://example.com", None, Some(&folder))
        .await
        .unwrap();
    assert_eq!(
        ids().await,
        [
            "BkDemo1",
            "BkDemo2",
            "BkDemo3",
            "BkDemoDir",
            "BkDemoDir1",
            "BkDemoDir2",
            "BkDemo4",
            "BkDemo5"
        ]
    );

    let wanted = [folder.clone(), "BkDemo2".into(), "BkDemo1".into()];
    src.bookmark_reorder(GENERAL, &wanted).await.unwrap();
    // The three trade places; the others stay.
    assert_eq!(
        ids().await,
        [
            "BkDemo4",
            "BkDemo2",
            "BkDemo3",
            "BkDemoDir",
            "BkDemoDir1",
            "BkDemoDir2",
            "BkDemo1",
            "BkDemo5"
        ]
    );

    src.bookmark_remove(GENERAL, &folder).await.unwrap();
    src.bookmark_remove(GENERAL, "BkDemoDir").await.unwrap();
    assert_eq!(ids().await, ["BkDemo2", "BkDemo3", "BkDemo1"]);
}

#[tokio::test(start_paused = true)]
async fn demo_channel_list_follows_archive_and_private() {
    const CHANNEL: &str = "CDEMORND";
    let src = DemoSource::new(&build(), false, chrono_tz::UTC);
    let listed = async |private, archived| {
        let listing = slack_api::ChannelListing { private, archived };
        let page = src.conversations_list(None, 200, listing).await.unwrap();
        page.channels.into_iter().find(|c| c.id == CHANNEL)
    };
    src.archive(CHANNEL).await.unwrap();
    assert!(listed(true, false).await.is_none());
    assert!(listed(false, true).await.unwrap().is_archived);
    src.conversation_unarchive(CHANNEL).await.unwrap();
    assert!(!listed(false, false).await.unwrap().is_archived);
    src.conversation_make_private(CHANNEL).await.unwrap();
    assert!(listed(false, true).await.is_none());
    assert!(listed(true, false).await.unwrap().is_private);
}

/// Archive a channel, see it under Archived, open it again: each time a sync agrees.
#[tokio::test(start_paused = true)]
async fn demo_archives_a_channel_and_brings_it_back() {
    const CHANNEL: &str = "CDEMORND";
    let core =
        crate::Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, || {});
    let settle = async || tokio::time::sleep(Duration::from_secs(1)).await;
    let listed = |v: &crate::ViewState| {
        let mut rows = v.sections.iter().flat_map(|s| &s.rows);
        rows.any(|r| r.id == CHANNEL)
    };
    let browsed = |v: &crate::ViewState| {
        let browser = v.browser.as_ref().expect("the browser");
        browser.rows.iter().any(|r| r.id == CHANNEL)
    };
    settle().await;
    core.send(crate::Command::OpenChannel(CHANNEL.into()));
    core.send(crate::Command::Archive {
        conversation: CHANNEL.into(),
    });
    core.send(crate::Command::BrowseKindOf(crate::BrowseKind::Archived));
    core.send(crate::Command::BrowseChannels {
        query: String::new(),
    });
    settle().await;
    core.send(crate::Command::Refresh);
    settle().await;
    let v = core.view();
    assert!(!listed(&v) && browsed(&v));
    let bar = v.composer_bar.as_ref().and_then(|b| b.archived());
    assert!(bar.is_some_and(|b| b.can_unarchive), "{bar:?}");

    core.send(crate::Command::ChannelAdmin(
        crate::ChannelAdminCommand::Unarchive {
            channel: CHANNEL.into(),
        },
    ));
    settle().await;
    core.send(crate::Command::Refresh);
    settle().await;
    let v = core.view();
    assert!(listed(&v) && !browsed(&v));
    assert_eq!(v.composer_bar, None);
    assert_eq!(v.selected.as_deref(), Some(CHANNEL));
}
