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
        files: Vec::new(),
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
            .map(|r| (r.name.as_str(), r.real_name.as_str()))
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
                let menu = v.search_menu(&text, text.len(), crate::MenuOpen::Shortcut);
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
