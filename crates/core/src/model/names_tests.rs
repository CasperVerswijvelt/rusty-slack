//! Full or display names: what a change of the pick writes again.

use super::Model;
use crate::display::{Display, NameForm};
use crate::typing::Typing;
use slack_store::{
    ConversationKind, ConversationRecord, MessageRecord, ReactionRecord, SectionRecord, UserRecord,
};

fn user(id: &str, display: &str, real: &str) -> UserRecord {
    UserRecord {
        id: id.into(),
        name: id.to_lowercase(),
        display_name: display.into(),
        real_name: real.into(),
        ..Default::default()
    }
}

fn conv(id: &str, kind: ConversationKind, members: &[&str]) -> ConversationRecord {
    let im = kind == ConversationKind::Im;
    ConversationRecord {
        id: id.into(),
        name: String::new(),
        kind,
        is_private: false,
        unread: false,
        mentions: 0,
        latest_ts: None,
        dm_peer: im.then(|| members[0].into()),
        mpim_members: if im {
            Vec::new()
        } else {
            members.iter().map(|m| (*m).into()).collect()
        },
        last_read: None,
    }
}

#[test]
fn the_pick_relabels_rows_tooltips_typing_and_the_sidebar() {
    let mut m = Model {
        self_id: Some("U0".into()),
        convs: vec![
            conv("D1", ConversationKind::Im, &["U1"]),
            conv("D2", ConversationKind::Im, &["U2"]),
            conv("G1", ConversationKind::Mpim, &["U1", "U2"]),
        ],
        ..Model::default()
    };
    // A starred section sorts by name; Direct messages sorts by recent activity.
    m.layout.sections = Some(vec![SectionRecord {
        id: "S".into(),
        name: String::new(),
        emoji: String::new(),
        kind: "stars".into(),
        next_id: None,
        channel_ids: vec!["D1".into(), "D2".into()],
    }]);
    for u in [
        user("U1", "zoe", "Ann Archer"),
        user("U2", "amy", "Will West"),
    ] {
        m.users.insert(u.id.clone(), u);
    }
    let msg = MessageRecord {
        root: None,
        channel: "D1".into(),
        ts: "1700000000.000100".into(),
        user: Some("U1".into()),
        text: "hi <@U2>".into(),
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        bot_id: None,
        app_id: None,
        bot: None,
        thread_ts: None,
        latest_reply: None,
        reply_users: Vec::new(),
        files: Vec::new(),
        files_deleted: false,
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
        reactions: vec![ReactionRecord {
            name: "+1".into(),
            count: 1,
            users: vec!["U2".into()],
        }],
    };
    m.open("D1".into(), vec![msg], false);
    m.typing.push(Typing {
        channel: "D1".into(),
        thread_ts: None,
        user: "U1".into(),
        until: tokio::time::Instant::now(),
    });
    let tz = chrono_tz::UTC;
    let full = Display {
        names: NameForm::Full,
        ..Display::default()
    };
    for (display, one, two, starred) in [
        (
            Display::default(),
            "zoe",
            "amy",
            [("amy", "Will West"), ("zoe", "Ann Archer")],
        ),
        (
            full,
            "Ann Archer",
            "Will West",
            [("Ann Archer", "zoe"), ("Will West", "amy")],
        ),
        (
            Display::default(),
            "zoe",
            "amy",
            [("amy", "Will West"), ("zoe", "Ann Archer")],
        ),
    ] {
        m.set_display(display);
        let v = m.view(tz);
        let row = &v.messages[0];
        assert_eq!(row.author, one);
        assert!(
            row.reactions[0].who.contains(two),
            "{}",
            row.reactions[0].who
        );
        assert_eq!(
            v.typing_line("D1", None),
            Some(format!("{one} is typing\u{2026}"))
        );
        let rows: Vec<(&str, &str)> = v.sections[0]
            .rows
            .iter()
            .map(|r| (r.name.as_str(), r.second_name.as_str()))
            .collect();
        assert_eq!(rows, starred);
        let group = v
            .sections
            .iter()
            .flat_map(|s| &s.rows)
            .find(|r| r.id == "G1");
        assert_eq!(group.unwrap().name, format!("{one}, {two}"));
    }
}

#[test]
fn a_dm_is_found_by_every_name_in_both_modes() {
    let mut m = Model {
        self_id: Some("U0".into()),
        convs: vec![conv("D1", ConversationKind::Im, &["U1"])],
        ..Model::default()
    };
    let mut u = user("U1", "zoe", "Ann Archer");
    u.name = "qbit".into();
    m.users.insert(u.id.clone(), u);
    for names in [NameForm::Display, NameForm::Full] {
        m.set_display(Display {
            names,
            ..Display::default()
        });
        let v = m.view(chrono_tz::UTC);
        for q in ["zoe", "ann arch", "qbit"] {
            for text in [q.to_string(), format!("from:{q}")] {
                let menu = v.search_menu(
                    &text,
                    text.len(),
                    crate::MenuOpen::Shortcut,
                    Default::default(),
                );
                assert!(
                    menu.rows().any(
                        |r| matches!(&r.lead, crate::MenuLead::Conversation(c) if c.id == "D1")
                    ),
                    "{names:?} {text}"
                );
            }
        }
    }
}

/// Cmd+F and a picked suggestion write text that resolves to the person they were made for,
/// also when another person, with a lower id, goes by the same name.
#[test]
fn a_name_written_into_the_search_means_that_person() {
    let mut m = Model {
        self_id: Some("U0".into()),
        convs: vec![
            conv("D1", ConversationKind::Im, &["U1"]),
            conv("D2", ConversationKind::Im, &["U2"]),
            conv("D3", ConversationKind::Im, &["U3"]),
        ],
        ..Model::default()
    };
    // U1 and U2 share a real name; U3's handle is U1's display name.
    for (id, handle, display) in [
        ("U1", "jdoe", "john"),
        ("U2", "smithj", "jsmith"),
        ("U3", "john", "john"),
    ] {
        let mut u = user(id, display, "John Smith");
        u.name = handle.into();
        m.users.insert(u.id.clone(), u);
    }
    for names in [NameForm::Display, NameForm::Full] {
        m.set_display(Display {
            names,
            ..Display::default()
        });
        let mut v = m.view(chrono_tz::UTC);
        let meant = |text: &str| crate::search_state::api_query(&m, text);
        for (dm, id) in [("D1", "U1"), ("D2", "U2"), ("D3", "U3")] {
            v.selected = Some(dm.into());
            let prefill = v.search_prefill();
            assert_eq!(
                meant(&prefill),
                format!("in:<@{id}>"),
                "{names:?} {prefill}"
            );
        }
        let menu = v.search_menu("from:jo", 7, crate::MenuOpen::Click, Default::default());
        let mut picked: Vec<String> = menu
            .rows()
            .filter_map(|r| match &r.action {
                crate::MenuAction::Complete(h) => Some(meant(&h.insert)),
                _ => None,
            })
            .collect();
        picked.sort();
        assert_eq!(
            picked,
            ["from:<@U1>", "from:<@U2>", "from:<@U3>"],
            "{names:?}"
        );
        let keys: std::collections::HashSet<_> = menu.rows().map(|r| &r.key).collect();
        assert_eq!(keys.len(), menu.rows().count(), "{names:?}");
    }
}

/// A DM `D<n>` with person `U<n>` for each `n`, and the users given as (id, handle, name).
fn dms(ids: &[u32], users: &[(&str, &str, &str)]) -> Model {
    let mut m = Model {
        self_id: Some("U0".into()),
        convs: ids
            .iter()
            .map(|n| conv(&format!("D{n}"), ConversationKind::Im, &[&format!("U{n}")]))
            .collect(),
        ..Model::default()
    };
    for &(id, handle, name) in users {
        let mut u = user(id, name, name);
        u.name = handle.into();
        m.users.insert(u.id.clone(), u);
    }
    m
}

/// What Cmd+F in `dm` writes, and what Slack then gets.
fn prefill_sent(m: &mut Model, dm: &str) -> (String, String) {
    let mut v = m.view(chrono_tz::UTC);
    v.selected = Some(dm.into());
    let text = v.search_prefill();
    let sent = crate::search_state::api_query(m, &text);
    (text.trim().to_string(), sent)
}

fn pair(a: &str, b: &str) -> (String, String) {
    (a.into(), b.into())
}

/// Two accounts with the same handle and names (another organisation), or with no handle:
/// each is written as their id, also the one the name means.
#[test]
fn a_person_no_name_means_is_written_as_their_id() {
    let mut m = dms(
        &[4, 5, 6],
        &[
            ("U4", "ann", "Ann"),
            ("U5", "ann", "Ann"),
            ("U6", "", "Ann"),
        ],
    );
    assert_eq!(prefill_sent(&mut m, "D4"), pair("in:@U4", "in:<@U4>"));
    assert_eq!(prefill_sent(&mut m, "D5"), pair("in:@U5", "in:<@U5>"));
    assert_eq!(prefill_sent(&mut m, "D6"), pair("in:@U6", "in:<@U6>"));
    let send = |q| crate::search_state::api_query(&m, q);
    assert_eq!(send("-from:@U5 from:U6"), "-from:<@U5> from:<@U6>");
}

#[test]
fn an_unloaded_dm_person_is_sent_as_their_id() {
    let mut m = dms(&[9], &[]);
    assert_eq!(prefill_sent(&mut m, "D9"), pair("in:@U9", "in:<@U9>"));
    let send = |q| crate::search_state::api_query(&m, q);
    assert_eq!(send("from:@U9"), "from:<@U9>");
    // An id nobody is known by stays the word typed, as does a lower case one.
    assert_eq!(send("from:@U8 from:u9"), "from:@U8 from:@u9");
}

/// A name that has an id's form means who goes by it.
#[test]
fn a_name_goes_before_an_id() {
    let m = dms(&[5], &[("U5", "eve", "Eve"), ("U7", "U5", "Sam")]);
    let send = |q| crate::search_state::api_query(&m, q);
    assert_eq!(send("from:@U5"), "from:<@U7>");
    assert_eq!(send("from:@UFO"), "from:@UFO");
}
