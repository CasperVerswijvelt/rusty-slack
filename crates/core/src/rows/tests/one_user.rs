//! One user changes: every place that shows them is as a build from scratch makes it, and what
//! does not show them is kept.

use super::views::{activity_model, later_model};
use super::*;

use crate::pins::PinItem;
use crate::sync::ViewState;
use crate::typing::Typing;
use crate::views::{
    ActivityFilter, DraftsTab, Group, LaterTab, ViewKind, ViewStatus, thread_entry,
};
use slack_store::{AttachmentRecord, ReactionRecord, SectionRecord};
use std::sync::Arc;

const TZ: chrono_tz::Tz = chrono_tz::UTC;
/// The user who changes.
const WHO: &str = "U5";

fn dm(id: &str, peer: &str) -> ConversationRecord {
    ConversationRecord {
        kind: ConversationKind::Im,
        dm_peer: Some(peer.into()),
        latest_ts: Some("1700000000.000100".into()),
        unread: true,
        ..conv(id, "")
    }
}

/// Messages by, to, about, forwarded from and reacted to by [`WHO`], then two of someone else.
fn messages() -> Vec<MessageRecord> {
    // Not the times of the Later and Activity messages.
    let at = |i: i64| 1_700_000_500 + i * 1000;
    let mut reacted = rec(at(2), "U1", "reacted");
    reacted.reactions = vec![ReactionRecord {
        name: "+1".into(),
        count: 1,
        users: vec![WHO.into()],
    }];
    let mut forwarded = rec(at(3), "U1", "");
    forwarded.attachments = vec![AttachmentRecord {
        author_id: Some(WHO.into()),
        text: Some("forwarded".into()),
        is_share: true,
        ..Default::default()
    }];
    let mut pinned = rec(at(4), "U1", "pinned");
    pinned.pinned_to = vec![CH.into()];
    vec![
        rec(at(0), WHO, "by them"),
        rec(at(1), "U1", "for <@U5>"),
        reacted,
        forwarded,
        pinned,
        rec(at(5), "U1", "in <#D5>"),
        rec(at(6), "U1", "not them"),
        rec(at(7), "U2", "nor <@U1>"),
    ]
}

/// An app's menu with conversation `id` chosen.
fn chosen(id: &str) -> MessageRecord {
    let menu = serde_json::json!({
        "type": "conversations_select", "action_id": "a", "initial_conversation": id,
    });
    let message = serde_json::json!({"ts": "1700000500.000100", "bot_id": "B1",
        "blocks": [{"type": "actions", "block_id": "b", "elements": [menu]}]});
    crate::sync::records(CH, vec![serde_json::from_value(message).unwrap()]).remove(0)
}

/// A model where [`WHO`] is everywhere, `shown` over the messages and `side` beside them.
fn everywhere(shown: Option<ViewKind>, side: Option<ViewKind>) -> Model {
    let mut m = later_model(&["later <@U5>", "not them"]);
    let feed = activity_model(&["activity <@U5>", "not them"])
        .views
        .activity;
    m.views.activity = feed;
    let mut group = conv("G5", "");
    group.kind = ConversationKind::Mpim;
    group.mpim_members = vec!["U1".into(), WHO.into()];
    m.convs
        .extend([dm("D1", "U1"), dm("D5", WHO), dm("D2", "U2"), group]);
    // Sorts by name.
    m.layout.sections = Some(vec![SectionRecord {
        id: "S".into(),
        name: String::new(),
        emoji: String::new(),
        kind: "stars".into(),
        next_id: None,
        channel_ids: ["D1", "D5", "D2"].map(String::from).to_vec(),
    }]);
    m.open(CH.into(), messages(), false);
    m.open.thread = Some(Thread {
        channel: CH.into(),
        root_ts: messages()[6].ts.clone(),
        messages: messages().split_off(6).into(),
        complete: true,
        counted: Default::default(),
    });
    insert_sorted(
        &mut m.open.thread.as_mut().unwrap().messages,
        rec(1_700_100_000, WHO, "a reply"),
    );
    let pins = messages()
        .into_iter()
        .map(|r| PinItem {
            ts: r.ts.clone(),
            created_by: Some(WHO.into()),
            created: 1,
            rec: Some(r),
        })
        .collect();
    let changes = m.pins.changes(CH);
    m.pins.finish(CH, changes, pins);
    m.pins.show(CH);
    m.typing.push(Typing {
        channel: CH.into(),
        thread_ts: None,
        user: WHO.into(),
        until: tokio::time::Instant::now(),
    });
    m.profile = Some(WHO.into());
    m.load_drafts(vec![("D5".into(), "for <@U5>".into(), 1)]);
    let rows = messages();
    m.views.previews.insert("D5".into(), rows[1].clone());
    m.views.threads.items = vec![thread_entry(
        "D5".into(),
        rows[0].clone(),
        rows[6..].to_vec(),
        None,
        None,
    )];
    m.views.unreads = vec![Group {
        channel: "D5".into(),
        kind: crate::view::ChannelKind::Im,
        mentions: 0,
        state: ViewStatus::Ready,
        msgs: messages().into(),
        more: false,
        fetched: None,
    }];
    m.views.shown = shown;
    m.views.side = side;
    m
}

type Change = (&'static str, fn(&mut UserRecord));
const CHANGES: [Change; 6] = [
    ("name", |u| u.display_name = "Zelda".into()),
    ("handle", |u| u.name = "zelda".into()),
    ("status", |u| {
        u.status_emoji = Some(":palm_tree:".into());
        u.status_text = Some("Away".into());
    }),
    ("photo", |u| {
        u.avatar_url = Some("https://example.invalid/new.png".into());
    }),
    ("deactivated", |u| u.deleted = true),
    ("bot", |u| u.is_bot = true),
];

/// Half past a minute.
const NOW: i64 = 1_800_000_030;

/// The view at [`NOW`]: it tells the time, so two builds to compare need the same minute.
fn view_now(m: &mut Model) -> ViewState {
    crate::saved::CLOCK_SKEW.with(|c| c.set(NOW - chrono::Utc::now().timestamp()));
    m.view(TZ)
}

/// The view with every cache told that all it holds is old.
fn from_scratch(m: &mut Model) -> ViewState {
    m.display_gen += 1;
    view_now(m)
}

#[test]
fn every_place_shows_the_change_as_a_full_build_does() {
    let kinds = [
        (None, None),
        (Some(ViewKind::Unreads), Some(ViewKind::Dms)),
        (
            Some(ViewKind::Threads),
            Some(ViewKind::Activity(ActivityFilter::All)),
        ),
        (
            Some(ViewKind::People),
            Some(ViewKind::Later(LaterTab::InProgress)),
        ),
        (Some(ViewKind::Drafts(DraftsTab::Drafts)), None),
    ];
    for (shown, side) in kinds {
        for known in [true, false] {
            for (what, change) in CHANGES {
                let mut m = everywhere(shown, side);
                let mut u = user(WHO, "Bart");
                if known {
                    m.users.insert(WHO.into(), u.clone());
                }
                let before = view_now(&mut m);
                change(&mut u);
                m.users.insert(WHO.into(), u.clone());
                let got = view_now(&mut m);
                let case = format!("{what}, known {known}, {shown:?} {side:?}");
                assert!(got == from_scratch(&mut m), "{case}");
                assert!(got != before, "{case}: nothing changed");
                if what == "name" {
                    let text = format!("{got:?}");
                    assert!(!text.contains("Bart"), "{case}: the old name shows");
                    let names: Vec<_> = got.sections[0].rows.iter().map(|r| &r.name).collect();
                    assert_eq!(names, ["U1 name", "U2 name", "Zelda"], "{case}");
                    let people: Vec<_> = (got.autocomplete.people.iter())
                        .map(|p| p.name.as_str())
                        .collect();
                    assert_eq!(people, ["U0 name", "U1 name", "U2 name", "Zelda"], "{case}");
                }
            }
        }
    }
}

/// Changes one after another, of several users between two views, and of more than the model
/// remembers.
#[test]
fn many_changes_show_as_a_full_build_does() {
    let mut rng = Rng(0x5EED);
    let mut m = everywhere(None, Some(ViewKind::Later(LaterTab::InProgress)));
    m.view(TZ);
    for step in 0..120 {
        let n = if step % 40 == 39 { 200 } else { rng.below(4) };
        for _ in 0..n {
            let id = rng.pick(&[ME, "U1", "U2", WHO, "U7", "U8"]);
            let mut u = user(
                id,
                &format!("{} {}", rng.pick(&["a", "m", "z"]), rng.below(3)),
            );
            CHANGES[rng.below(CHANGES.len())].1(&mut u);
            if rng.below(3) == 0 {
                u.tz = Some("Asia/Tokyo".into());
                u.status_emoji = Some(":palm_tree:".into());
                u.status_expiration = Some(crate::saved::now_secs() + 86_400);
            }
            m.users.insert(id.into(), u);
        }
        let got = view_now(&mut m);
        // Another model, so this one keeps what it built.
        let mut fresh = everywhere(None, Some(ViewKind::Later(LaterTab::InProgress)));
        for u in m.users.values() {
            fresh.users.insert(u.id.clone(), u.clone());
        }
        assert!(got == view_now(&mut fresh), "step {step}");
    }
}

#[test]
fn what_does_not_show_the_user_is_kept() {
    for (what, change) in CHANGES {
        let mut m = everywhere(None, Some(ViewKind::Later(LaterTab::InProgress)));
        let mut u = user(WHO, "Bart");
        m.users.insert(WHO.into(), u.clone());
        let before = m.view(TZ);
        change(&mut u);
        m.users.insert(WHO.into(), u);
        let after = m.view(TZ);
        let kept: Vec<bool> = (before.messages.iter().zip(&after.messages))
            .map(|(a, b)| Arc::ptr_eq(a, b))
            .collect();
        let theirs = [false, false, false, false, false];
        assert_eq!(kept[..5], theirs, "{what}: the rows with them");
        assert_eq!(kept[6..], [true, true], "{what}: the rows without them");
        let later = |v: &ViewState| v.side.as_ref().unwrap().later().unwrap().to_vec();
        let kept: Vec<bool> = (later(&before).iter().zip(&later(&after)))
            .map(|(a, b)| Arc::ptr_eq(a.message.as_ref().unwrap(), b.message.as_ref().unwrap()))
            .collect();
        assert_eq!(kept.iter().filter(|k| **k).count(), 1, "{what}: Later");
        let (a, b) = (&before.autocomplete, &after.autocomplete);
        let shown = !matches!(what, "status" | "bot");
        assert_eq!(!Arc::ptr_eq(&a.people, &b.people), shown, "{what}: people");
        let status = what == "status";
        assert_eq!(!Arc::ptr_eq(&a.statuses, &b.statuses), status, "{what}");

        // You: in no message here, only the zone the end of a status is told in.
        let mut you = m.users.get(ME).unwrap().clone();
        change(&mut you);
        m.users.insert(ME.into(), you);
        let yours = m.view(TZ);
        let kept = (after.messages.iter().zip(&yours.messages)).all(|(a, b)| Arc::ptr_eq(a, b));
        assert!(kept, "{what}: your own change");
    }
}

/// Its conversation arriving rebuilds every row, so no user's change has to.
#[test]
fn a_row_naming_an_unknown_conversation_is_kept_when_a_user_changes() {
    let mut m = everywhere(None, None);
    m.open(CH.into(), vec![chosen("D9")], false);
    let before = m.view(TZ);
    m.users.insert("U9".into(), user("U9", "Zelda"));
    let after = m.view(TZ);
    assert!(Arc::ptr_eq(&before.messages[0], &after.messages[0]));
}

/// A row naming a DM that is not known yet, or not whose it is, tells it once that arrives.
#[test]
fn a_conversation_known_later_gets_its_name() {
    let group = |members: &[&str]| ConversationRecord {
        kind: ConversationKind::Mpim,
        mpim_members: members.iter().map(|m| m.to_string()).collect(),
        ..conv("D9", "")
    };
    let mut nobody = dm("D9", "U9");
    nobody.dm_peer = None;
    let cases = [
        (None, dm("D9", "U9")),
        (Some(nobody), dm("D9", "U9")),
        (Some(group(&[])), group(&["U1", "U9"])),
    ];
    for (i, (before, after)) in cases.into_iter().enumerate() {
        // Its person comes with it, or was known before.
        for known in [false, true] {
            let case = format!("{i}, known {known}");
            let mut m = everywhere(None, None);
            let zelda = || user("U9", "Zelda");
            if known {
                m.users.insert("U9".into(), zelda());
            }
            m.convs.extend(before.clone());
            m.open(CH.into(), vec![chosen("D9")], false);
            let text = format!("{:?}", m.view(TZ).messages);
            assert!(text.contains("Unknown conversation"), "{case}: {text}");
            m.convs.retain(|c| c.id != "D9");
            m.convs.push(after.clone());
            if !known {
                m.users.insert("U9".into(), zelda());
            }
            let got = view_now(&mut m);
            let text = format!("{:?}", got.messages);
            assert!(text.contains("Zelda"), "{case}: {text}");
            assert!(got == from_scratch(&mut m), "{case}");
        }
    }
}

/// A job title shows in no list: nothing is built again for it.
#[test]
fn a_change_the_lists_do_not_show_keeps_them() {
    let mut m = everywhere(None, None);
    let before = m.view(TZ);
    let mut u = m.users.get("U1").unwrap().clone();
    u.title = Some("New role".into());
    m.users.insert("U1".into(), u);
    let after = m.view(TZ);
    assert!(Arc::ptr_eq(&before.autocomplete, &after.autocomplete));
    assert!(Arc::ptr_eq(&before.pill_names, &after.pill_names));
}
