//! Demo workspaces and the demo loop.

use crate::sync_support::*;
use slack_core::autocomplete::{Autocomplete, FieldText, trigger};
use slack_core::*;
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::mpsc::channel;

#[derive(Default)]
struct Kinds {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    code_block: bool,
    link_label: bool,
    link_bare: bool,
    user_known: bool,
    user_unknown: bool,
    channel: bool,
    emoji: bool,
    emoji_alias: bool,
    emoji_unknown: bool,
    entity: bool,
}

#[test]
fn second_demo_workspace_has_own_team_and_data() {
    let (main, _) = demo_core(DemoWorkspace::Main);
    let (second, rx) = demo_core(DemoWorkspace::Second);
    // The saved list, and with it the due reminder, loads after the first view.
    let (m, v) = (main.view(), wait_for(&second, &rx, |v| v.saved_arrived));
    assert_eq!(v.status, Status::Ready);
    assert_eq!(v.team_id, "TDEMO2");
    assert_eq!(v.workspace_name, "Northwind Labs");
    assert_ne!(v.team_id, m.team_id);
    assert_ne!(v.workspace_name, m.workspace_name);
    assert!(row_ids(&v).is_disjoint(&row_ids(&m)));
    assert_eq!(v.channel_title, "#general");
    // Your own messages carry the second workspace's self user, not the main one's.
    let names: HashSet<&str> = v.messages.iter().map(|r| r.author.as_str()).collect();
    assert!(names.contains("Sam Rivera"), "{names:?}");
    assert!(!names.contains("You"), "{names:?}");
    assert!(v.last_own_ts.is_some());
    assert_eq!(
        v.rail_badge(),
        RailBadge {
            unread: true,
            mentions: 1,
            reminders: 1,
        }
    );
    // No icon: the rail draws each workspace's initial.
    assert_eq!((&v.workspace_icon, &m.workspace_icon), (&None, &None));
}

#[test]
fn demo_workspaces_returns_main_then_second() {
    let cores = Core::demo_workspaces(false, chrono_tz::UTC, None, Default::default(), || {});
    let teams: Vec<String> = cores.iter().map(|c| c.view().team_id.clone()).collect();
    assert_eq!(teams, ["TDEMO", "TDEMO2"]);
    assert_eq!(cores[0].view().channel_title, "#firehose");
}

#[test]
fn demo_start_is_complete_and_selects_firehose() {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::start(
        std::path::PathBuf::new(),
        Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        },
        chrono_tz::Europe::Brussels,
        None,
        Default::default(),
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    let v = core.view();
    assert_eq!(v.status, Status::Ready);
    assert_eq!(v.channel_title, "#firehose");
    assert_eq!(v.messages.len(), 10_000);
    // The demo's sections are in the first view, not swapped in by the first sync.
    let layout: Vec<_> = v.sections.iter().map(|s| s.rows.len()).collect();
    // Channels: announcements, help-desk, releases, from phase 7 #links, and
    // #app-controls (#103). DMs: five more with
    // people who have a profile (T7b) or a notice above the box, last by recency, then
    // three group messages quiet for months ("Active only").
    assert_eq!(layout, [3, 3, 5, 10], "Starred, Projects, Channels, DMs");
    let rows: Vec<_> = v.sections.iter().flat_map(|s| &s.rows).collect();
    let firehose = rows.iter().find(|r| r.name == "firehose").unwrap();
    assert_eq!(v.selected.as_deref(), Some(firehose.id.as_str()));
    let drafted: Vec<_> = rows.iter().filter(|r| r.has_draft).collect();
    let names: Vec<&str> = drafted.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        ["general", "Dennis Ritchie", "Grace Hopper, maggie"],
        "the demo's drafts outside threads"
    );

    let mut k = Kinds::default();
    for row in &v.messages {
        for s in &row.spans {
            match s {
                Span::Text { text, style } => {
                    k.bold |= style.bold;
                    k.italic |= style.italic;
                    k.strike |= style.strike;
                    k.code |= style.code;
                    k.emoji_unknown |= text.contains(":not_a_real_emoji:");
                    k.entity |= text.contains('&') || text.contains('<');
                }
                Span::CodeBlock(_) => k.code_block = true,
                Span::QuoteStart | Span::QuoteEnd => {}
                Span::Link { url, text, .. } => {
                    k.link_label |= url != text;
                    k.link_bare |= url == text;
                }
                Span::UserMention { name, .. } => {
                    k.user_known |= name != "Unknown user";
                    k.user_unknown |= name == "Unknown user";
                }
                Span::ChannelMention { id, name, style: _ } => k.channel |= id != name,
                Span::Broadcast { .. } | Span::GroupMention { .. } => {}
                Span::Emoji(e) => {
                    k.emoji |= e.unicode.is_some();
                    k.emoji_alias |= e.name == "thumbsup" && e.unicode.is_some();
                }
            }
        }
    }
    let k = [
        k.bold,
        k.italic,
        k.strike,
        k.code,
        k.code_block,
        k.link_label,
        k.link_bare,
        k.user_known,
        k.user_unknown,
        k.channel,
        k.emoji,
        k.emoji_alias,
        k.emoji_unknown,
        k.entity,
    ];
    assert_eq!(k, [true; 14]);
    let days = v.messages.iter().filter(|r| r.day.is_some()).count();
    assert!(days >= 3, "{days} days");
    assert!(v.messages.iter().any(|r| !r.show_header));
    let authors: std::collections::HashSet<_> = v.messages.iter().map(|r| &r.author).collect();
    assert!(authors.len() >= 4);

    let general = rows
        .iter()
        .find(|r| r.name == "general")
        .unwrap()
        .id
        .clone();
    core.send(Command::OpenChannel(general.clone()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some(&general));
    assert_eq!(v.channel_title, "#general");
    assert!(!v.messages.is_empty() && v.messages.len() < 10_000);
}

#[test]
fn demo_runs_through_the_normal_loop() {
    let (core, rx) = start_demo();
    let general = demo_id(&core.view(), "general");
    core.send(Command::OpenChannel(general.clone()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some(&general));
    let first = v.messages.len();
    assert!(v.has_older, "older pages in #general");
    // Older pages come from the demo source until the start of the history.
    let mut pages = 0;
    let mut v = v;
    while v.has_older {
        let n = v.messages.len();
        core.send(Command::LoadOlder);
        v = wait_for(&core, &rx, |v| v.messages.len() > n || !v.has_older);
        pages += 1;
        assert!(pages < 10, "paging never ends");
    }
    assert!(pages >= 2, "{pages} older pages");
    assert!(v.messages.len() > first);
    // A refresh syncs against the demo source and stays ready.
    core.send(Command::Refresh);
    core.send(Command::OpenChannel(general.clone()));
    let v = wait_for(&core, &rx, |v| v.status == Status::Ready);
    assert_eq!(v.workspace_name, "Demo workspace");
}

#[test]
fn demo_design_channel_has_images() {
    let (core, rx) = start_demo();
    let v = core.view();
    // Every DM row shows its person's avatar. Any section: the sync may have loaded Slack's.
    let dms: Vec<_> = v
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .filter(|r| r.kind == ChannelKind::Im)
        .collect();
    assert!(!dms.is_empty());
    for r in dms {
        let key = r.avatar.as_ref().expect("dm avatar");
        assert!(key.0.starts_with("demo:avatar-"), "{key:?}");
    }
    let design = demo_id(&v, "design");
    core.send(Command::OpenChannel(design.clone()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some(&design) && !v.messages.is_empty()
    });
    assert!(v.messages.iter().all(|r| {
        r.avatar
            .as_ref()
            .is_some_and(|k| k.0.starts_with("demo:avatar-"))
    }));
    let images: Vec<_> = v
        .messages
        .iter()
        .flat_map(|r| &r.files)
        .filter_map(|f| f.preview.as_ref())
        .collect();
    let cards = v
        .messages
        .iter()
        .flat_map(|r| &r.files)
        .filter(|f| f.preview.is_none())
        .count();
    let n = v.messages.len();
    assert!(images.len() >= n / 3 - 1, "{} images in {n}", images.len());
    assert!(cards >= n / 10 - 1, "{cards} cards in {n}");
    let mut kinds: Vec<&str> = images.iter().map(|p| p.key.0.as_str()).collect();
    kinds.sort();
    kinds.dedup();
    assert_eq!(
        kinds,
        [
            "demo:image-landscape",
            "demo:image-portrait",
            "demo:image-square",
            "demo:image-wide"
        ]
    );
    for p in images {
        assert!(p.display_w <= 288 && p.display_h <= 288 && p.display_w.max(p.display_h) == 288);
    }
}

#[test]
fn demo_thread_has_replies() {
    let (core, rx) = start_demo();
    let general = demo_id(&core.view(), "general");
    core.send(Command::OpenChannel(general.clone()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some(&general) && !v.messages.is_empty()
    });
    assert!(
        v.messages.iter().any(|r| r.broadcast),
        "a broadcast reply in #general"
    );
    let parents: Vec<_> = v
        .messages
        .iter()
        .filter(|r| r.reply_count > 0)
        .map(|r| (r.ts.clone(), r.reply_count))
        .collect();
    assert!(!parents.is_empty());
    let mut own = false;
    let mut broadcast = false;
    for (ts, count) in parents {
        core.send(Command::OpenThread {
            channel: general.clone(),
            ts: ts.clone(),
        });
        let v = wait_for(&core, &rx, |v| {
            v.thread.as_ref().is_some_and(|t| t.root_ts == ts)
        });
        let t = v.thread.as_ref().unwrap();
        assert_eq!(t.rows.len(), count as usize + 1, "parent and its replies");
        assert_eq!(t.broadcast_target.as_deref(), Some("#general"));
        own |= t.rows.iter().skip(1).any(|r| r.is_own);
        broadcast |= t.rows.iter().any(|r| r.broadcast);
    }
    assert!(own, "some replies are yours");
    assert!(broadcast, "one reply was also sent to the channel");
}

#[test]
fn demo_shows_divider_and_reactions() {
    let (core, rx) = start_demo();
    let v = core.view();
    assert!(
        v.messages.iter().any(|r| r.new_divider),
        "#firehose is unread"
    );
    let tail = &v.messages[v.messages.len() - 40..];
    assert!(
        tail.iter().all(|r| r.reactions.is_empty()),
        "first screen as before"
    );
    let random = demo_id(&v, "random");
    core.send(Command::OpenChannel(random.clone()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some(&random));
    assert!(
        v.messages.iter().any(|r| r.new_divider),
        "#random is unread"
    );

    let general = demo_id(&v, "general");
    core.send(Command::OpenChannel(general.clone()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some(&general));
    let reactions: Vec<_> = v.messages.iter().flat_map(|r| &r.reactions).collect();
    assert!(
        reactions
            .iter()
            .any(|r| r.emoji.name == "+1" && r.mine && r.emoji.unicode.is_some())
    );
    assert!(reactions.iter().any(|r| !r.mine));
    assert!(
        reactions.iter().any(|r| r.emoji.unicode.is_none()),
        "a custom emoji, drawn as text"
    );
}

#[test]
fn demo_scheduled_seed_can_be_edited() {
    let (core, rx) = start_demo();
    core.send(Command::OpenView(ViewKind::Scheduled));
    let rows = |v: &ViewState| {
        v.view
            .as_ref()
            .and_then(|d| d.scheduled())
            .map(|s| s.rows.clone())
            .unwrap_or_default()
    };
    let v = wait_for(&core, &rx, |v| !rows(v).is_empty());
    let id = rows(&v)[0].id.clone();
    core.send(Command::Scheduled(ScheduledCommand::EditScheduled {
        id,
        doc: Doc::from_mrkdwn("new words"),
    }));
    let v = wait_for(&core, &rx, |v| v.toast.is_some());
    assert_eq!(v.toast.as_ref().unwrap().text, "Scheduled message updated");
}

#[test]
fn the_demo_has_vips_it_can_change() {
    let (core, published) = demo_core(DemoWorkspace::Main);
    let vips = |v: &ViewState| -> Vec<String> { v.vip.rows.iter().map(|r| r.id.clone()).collect() };
    let v = core.view();
    assert!(v.vip.writable);
    assert_eq!(vips(&v), ["UDEMO2", "UDEMO4"]);
    let mut rows = v.sections.iter().flat_map(|s| &s.rows);
    assert!(rows.any(|r| r.id == "DDEMO2" && r.vip));
    core.send(Command::Vip(VipCommand::Set {
        user: "UDEMO4".into(),
        vip: false,
    }));
    while vips(&core.view()) != ["UDEMO2"] {
        published
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the list changes");
    }
}

fn add(name: &str, what: NewEmoji) -> Command {
    Command::EmojiAdd(EmojiAddCommand::Add {
        name: name.into(),
        what,
    })
}

#[test]
fn demo_adds_a_picked_picture_that_the_picker_autocomplete_and_messages_show() {
    let (_tmp, dir) = scratch();
    let (core, rx) = demo_core(DemoWorkspace::Main);
    let choose = |path: std::path::PathBuf| {
        let file = PickedFile(path);
        core.send(Command::EmojiAdd(EmojiAddCommand::Choose(file)));
    };
    core.send(Command::EmojiAdd(EmojiAddCommand::Open));
    choose(dir.join("missing.png"));
    wait_for(&core, &rx, |v| {
        v.emoji_add.picture_problem == Some(PictureProblem::Unreadable)
    });

    let mut png = Vec::new();
    let mut enc = png::Encoder::new(&mut png, 1, 1);
    enc.set_color(png::ColorType::Rgba);
    let mut w = enc.write_header().unwrap();
    w.write_image_data(&[9; 4]).unwrap();
    w.finish().unwrap();
    std::fs::write(dir.join("blob.bin"), &png).unwrap();
    choose(dir.join("blob.bin"));
    let v = wait_for(&core, &rx, |v| v.emoji_add.picture.is_some());
    assert_eq!(v.emoji_add.picture_problem, None);
    let chosen = v.emoji_add.picture.clone().unwrap();
    let bytes_of = |key: &MediaKey| {
        core.send(Command::LoadMedia(key.clone()));
        wait_for(&core, &rx, |_| {
            matches!(core.media(key), Some(MediaState::Ready(_)))
        });
        match core.media(key) {
            Some(MediaState::Ready(bytes)) => bytes,
            _ => unreachable!(),
        }
    };
    assert_eq!(&*bytes_of(&chosen.preview), png.as_slice());

    core.send(add("blob", NewEmoji::Picture(chosen.picture)));
    let v = wait_for(&core, &rx, |v| {
        v.emoji_add.phase == AddPhase::Done("blob".into())
    });
    let added = v.custom_emoji.named("blob").unwrap();
    assert_eq!(&*bytes_of(added.custom.as_ref().unwrap()), png.as_slice());
    let picker = search_emoji("blo", 20, &v.custom_emoji);
    assert!(picker.iter().any(|e| e.name == "blob"));
    let mut ac = Autocomplete::new("C1");
    let field = FieldText {
        text: ":blo".into(),
        caret: 4,
        in_code: false,
    };
    ac.update(trigger(&field), &v.autocomplete);
    assert!(ac.rows().iter().any(|r| format!("{r:?}").contains("blob")));

    let channel = v.selected.clone().unwrap();
    core.send(Command::Send {
        channel,
        thread_ts: None,
        text: "new :blob:".into(),
        broadcast: false,
    });
    wait_for(&core, &rx, |v| {
        v.messages.last().is_some_and(|m| {
            let custom = |s: &Span| matches!(s, Span::Emoji(e) if e.custom == added.custom);
            m.spans.iter().any(custom)
        })
    });

    // Opening again forgets the last one; the demo refuses one name, to show that.
    core.send(Command::EmojiAdd(EmojiAddCommand::Open));
    core.send(add("demo-refused", NewEmoji::Alias("blob".into())));
    let v = wait_for(&core, &rx, |v| {
        matches!(v.emoji_add.phase, AddPhase::Refused(_))
    });
    assert!(v.custom_emoji.named("demo-refused").is_none());
}

/// The real client has no upload call: it refuses without sending.
#[tokio::test]
async fn the_real_client_refuses_to_add_without_sending() {
    let client = slack_api::Client::new(
        slack_api::Session::new("t", "d"),
        "http://127.0.0.1:1/api/".parse().unwrap(),
        "test",
    );
    let what = NewEmoji::Alias("thumbsup".into());
    let err = SlackSource::emoji_add(&client, "yes", &what).await;
    assert!(matches!(err, Err(slack_api::Error::Unsupported)), "{err:?}");
}
