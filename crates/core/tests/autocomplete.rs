//! Composer autocomplete (phase 8 T4): triggers, ranking, state and the people search. The pure
//! parts run on hand-built [`AcData`]; the loaders and the edge search run against the shared
//! fake source with paused tokio time. No network.

mod pins_support;

use pins_support::*;
use slack_api::{User, UserGroup};
use slack_core::autocomplete::*;
use slack_core::{CustomEmoji, Inline, MediaKey};
use std::sync::Arc;

const PILL: char = '\u{FFFC}';

fn field(text: &str) -> FieldText {
    FieldText {
        text: text.into(),
        caret: text.chars().count(),
        in_code: false,
    }
}

fn trig(text: &str) -> Option<Trigger> {
    trigger(&field(text))
}

fn person(id: &str, name: &str, real: &str, handle: &str, member: bool) -> AcPerson {
    AcPerson {
        id: id.into(),
        name: name.into(),
        pill_name: name.into(),
        real_name: real.into(),
        handle: handle.into(),
        member,
        ..AcPerson::default()
    }
}

fn data(people: Vec<AcPerson>) -> AcData {
    AcData {
        people: Arc::new(people.into_iter().map(Arc::new).collect()),
        members_known: true,
        ..AcData::default()
    }
}

fn channel(id: &str, name: &str, member: bool, archived: bool) -> AcChannel {
    AcChannel {
        id: id.into(),
        name: name.into(),
        private: false,
        member,
        archived,
    }
}

/// A list opened on `text` over `d`.
fn opened(text: &str, d: &AcData) -> Autocomplete {
    let mut ac = Autocomplete::new("C1");
    ac.update(trig(text), d);
    ac
}

fn keys(ac: &Autocomplete) -> Vec<String> {
    ac.rows().iter().map(|r| r.key.clone()).collect()
}

#[test]
fn trigger_at_sign_after_space() {
    let t = trig("hi @an").unwrap();
    assert_eq!(
        (t.kind, t.query.as_str(), t.start),
        (TriggerKind::People, "an", 3)
    );
    let t = trig("@").unwrap();
    assert_eq!(
        (t.kind, t.query.as_str(), t.start),
        (TriggerKind::People, "", 0)
    );
    let t = trig("a\n#ge").unwrap();
    assert_eq!(
        (t.kind, t.query.as_str(), t.start),
        (TriggerKind::Channel, "ge", 2)
    );
    // The caret decides: text after it is not part of the query.
    let f = FieldText {
        text: "hi @an there".into(),
        caret: 6,
        in_code: false,
    };
    assert_eq!(trigger(&f).unwrap().query, "an");
}

#[test]
fn no_trigger_inside_word_or_code() {
    assert_eq!(trig("mail me@x.com"), None);
    assert_eq!(trig("foo#bar"), None);
    assert_eq!(trig("10:30"), None);
    let f = FieldText {
        in_code: true,
        ..field("hi @an")
    };
    assert_eq!(trigger(&f), None);
    let f = FieldText {
        in_code: true,
        ..field(":smi")
    };
    assert_eq!(trigger(&f), None);
}

#[test]
fn emoji_trigger_needs_two_chars() {
    assert_eq!(trig(":s"), None);
    assert_eq!(trig(":"), None);
    let t = trig(":sm").unwrap();
    assert_eq!(
        (t.kind, t.query.as_str(), t.start),
        (TriggerKind::Emoji, "sm", 0)
    );
    assert_eq!(trig("hi :sm").unwrap().start, 3);
    assert_eq!(trig("hi :sm ").map(|t| t.kind), None);
    assert_eq!(trig(":+1").unwrap().query, "+1");
}

#[test]
fn slash_only_at_field_start() {
    let t = trig("/sh").unwrap();
    assert_eq!(
        (t.kind, t.query.as_str(), t.start),
        (TriggerKind::Command, "sh", 0)
    );
    assert_eq!(trig("/").unwrap().query, "");
    assert_eq!(trig("hi /sh"), None);
    // Past the command word it is arguments: no list.
    assert_eq!(trig("/shrug hi"), None);
    // A mention in the arguments still lists people.
    assert_eq!(trig("/invite @a").unwrap().kind, TriggerKind::People);
}

#[test]
fn trigger_offsets_count_pills_as_one_char() {
    let text = format!("{PILL} hi @ann");
    let t = trig(&text).unwrap();
    assert_eq!(t.start, 5);
    assert_eq!(t.query, "ann");
    // A pill ends a query: it is never part of one.
    assert_eq!(trig(&format!("@a{PILL}")), None);
}

#[test]
fn space_keeps_people_open_while_match_left() {
    let d = data(vec![person("U1", "Ann Lee", "Ann Lee", "ann", true)]);
    let mut ac = opened("hi @ann", &d);
    assert!(ac.is_open());
    // "ann " still starts a name: stays open.
    ac.update(trig("hi @ann "), &d);
    assert!(ac.is_open());
    assert_eq!(keys(&ac), ["user:U1"]);
    // "ann x" matches nothing: closed.
    ac.update(trig("hi @ann x"), &d);
    assert!(!ac.is_open());
    // `#` follows the same rule.
    let mut d = data(vec![]);
    d.channels = vec![channel("C1", "design-team", true, false)];
    let mut ac = opened("#design", &d);
    assert!(ac.is_open());
    ac.update(trig("#design "), &d);
    assert!(!ac.is_open());
}

#[test]
fn space_closes_emoji() {
    let d = AcData::default();
    let mut ac = opened(":smi", &d);
    assert!(ac.is_open());
    // `trigger` gives none once a space follows the name.
    ac.update(trig(":smile "), &d);
    assert!(!ac.is_open());
}

#[test]
fn people_match_display_and_real_name() {
    let d = data(vec![
        person("U1", "annie", "Ann Lee", "alee", true),
        person("U2", "bob", "Bob Stone", "bstone", true),
    ]);
    // Display name prefix, real name word start, handle prefix.
    assert_eq!(keys(&opened("@ann", &d)), ["user:U1"]);
    assert_eq!(keys(&opened("@lee", &d)), ["user:U1"]);
    assert_eq!(keys(&opened("@bst", &d)), ["user:U2"]);
    assert_eq!(keys(&opened("@zzz", &d)), Vec::<String>::new());
    let ac = opened("@ann", &d);
    let row = &ac.rows()[0];
    assert_eq!(row.primary, "annie");
    assert_eq!(row.secondary.as_deref(), Some("Ann Lee"));
    assert_eq!(row.kind, AcKind::Person);
}

#[test]
fn people_lists_members_first() {
    let d = data(vec![
        person("U1", "ann", "", "ann", false),
        person("U2", "bea", "", "bea", true),
        person("U3", "cat", "", "cat", false),
        person("U4", "dan", "", "dan", true),
    ]);
    let ac = opened("@", &d);
    let rows: Vec<_> = ac
        .rows()
        .iter()
        .filter(|r| r.kind == AcKind::Person)
        .collect();
    let names: Vec<_> = rows.iter().map(|r| r.primary.as_str()).collect();
    assert_eq!(names, ["bea", "dan", "ann", "cat"]);
    assert_eq!(rows[0].context, None);
    assert_eq!(rows[2].context.as_deref(), Some("Not in channel"));
    // Without member data nobody is marked.
    let mut d = d;
    d.members_known = false;
    assert!(opened("@", &d).rows().iter().all(|r| r.context.is_none()));
}

#[test]
fn broadcasts_listed_and_everyone_only_in_general() {
    let mut d = data(vec![]);
    let ac = opened("@", &d);
    assert_eq!(keys(&ac), ["broadcast:here", "broadcast:channel"]);
    assert_eq!(
        ac.rows()[0].secondary.as_deref(),
        Some("Notify everyone in this channel who is online")
    );
    assert_eq!(
        ac.rows()[1].secondary.as_deref(),
        Some("Notify everyone in this channel")
    );
    // `@channel` also answers "group".
    assert_eq!(keys(&opened("@gro", &d)), ["broadcast:channel"]);
    d.in_general = true;
    let ac = opened("@every", &d);
    assert_eq!(keys(&ac), ["broadcast:everyone"]);
    assert_eq!(
        ac.rows()[0].secondary.as_deref(),
        Some("Notify everyone in the workspace")
    );
    assert_eq!(keys(&opened("@", &d)).len(), 3);
}

#[test]
fn usergroup_matches_handle() {
    let mut d = data(vec![person("U1", "design lead", "", "dl", true)]);
    d.groups = vec![AcGroup {
        id: "S1".into(),
        handle: "design-team".into(),
        name: "Design".into(),
    }];
    let ac = opened("@design-t", &d);
    assert_eq!(keys(&ac), ["group:S1"]);
    assert_eq!(ac.rows()[0].kind, AcKind::Group);
    assert_eq!(ac.rows()[0].primary, "Design");
    assert_eq!(ac.rows()[0].secondary.as_deref(), Some("@design-team"));
    let accepted = ac.clone().accept().unwrap();
    assert_eq!(
        accepted.insertion,
        Insertion::Pill {
            id: "group:S1".into(),
            label: "@design-team".into(),
            trailing_space: true
        }
    );
    // The name matches too.
    assert!(keys(&opened("@des", &d)).contains(&"group:S1".to_string()));
}

fn found(users: Vec<AcPerson>, seq: u64, query: &str) -> AcSearchResult {
    AcSearchResult {
        composer: "C1".into(),
        seq,
        query: query.into(),
        people: users,
        failed: false,
    }
}

#[test]
fn remote_results_merge_without_duplicates_and_keep_selection() {
    let d = data(vec![
        person("U1", "bob", "", "bob", true),
        person("U2", "bobby", "", "bobby", true),
    ]);
    let mut ac = opened("@bo", &d);
    let req = ac.search_request().unwrap();
    assert_eq!((req.query.as_str(), req.composer.as_str()), ("bo", "C1"));
    // One in flight: nothing more until it answers.
    assert_eq!(ac.search_request(), None);
    ac.move_down();
    assert_eq!(ac.selected_row().unwrap().key, "user:U2");
    // The server sends one we hold and one we do not.
    ac.apply_search(
        &found(
            vec![
                person("U1", "bob", "", "bob", false),
                person("U9", "Bo Remote", "", "bremote", false),
            ],
            req.seq,
            "bo",
        ),
        &d,
    );
    assert_eq!(keys(&ac), ["user:U1", "user:U2", "user:U9"]);
    assert_eq!(ac.selected_row().unwrap().key, "user:U2");
    // A new remote row ahead of the selection keeps the selection by key.
    let mut ac = opened("@bo", &d);
    let req = ac.search_request().unwrap();
    ac.move_down();
    assert_eq!(ac.selected_row().unwrap().key, "user:U2");
    let mut with_head = d.clone();
    with_head.people = Arc::new(vec![
        person("U0", "bo head", "", "bhead", true).into(),
        person("U1", "bob", "", "bob", true).into(),
        person("U2", "bobby", "", "bobby", true).into(),
    ]);
    ac.refresh(&with_head);
    assert_eq!(ac.selected_row().unwrap().key, "user:U2");
    ac.apply_search(
        &found(vec![person("U9", "Bo R", "", "br", false)], req.seq, "bo"),
        &with_head,
    );
    assert_eq!(ac.selected_row().unwrap().key, "user:U2");
}

#[test]
fn stale_search_answer_dropped() {
    let d = data(vec![person("U1", "bob", "", "bob", true)]);
    let mut ac = opened("@b", &d);
    let first = ac.search_request().unwrap();
    ac.update(trig("@bo"), &d);
    // The old request is still out: no second one yet.
    assert_eq!(ac.search_request(), None);
    // An answer nobody asked for is ignored.
    ac.apply_search(
        &found(
            vec![person("U8", "Ghost", "", "bg", false)],
            first.seq + 50,
            "bo",
        ),
        &d,
    );
    assert_eq!(keys(&ac), ["user:U1"]);
    // The answer to "b" arrives after the field moved on: dropped, then "bo" is asked.
    ac.apply_search(
        &found(
            vec![person("U7", "Bo Late", "", "bl", false)],
            first.seq,
            "b",
        ),
        &d,
    );
    assert_eq!(keys(&ac), ["user:U1"]);
    let second = ac.search_request().unwrap();
    assert_eq!(second.query, "bo");
    assert!(second.seq > first.seq);
    // An answer for another composer is not ours.
    let mut other = found(
        vec![person("U6", "Bo Other", "", "bo", false)],
        second.seq,
        "bo",
    );
    other.composer = "C2".into();
    ac.apply_search(&other, &d);
    assert_eq!(keys(&ac), ["user:U1"]);
}

#[test]
fn edge_error_keeps_local_rows() {
    let d = data(vec![person("U1", "bob", "", "bob", true)]);
    let mut ac = opened("@bo", &d);
    let req = ac.search_request().unwrap();
    let mut failed = found(vec![], req.seq, "bo");
    failed.failed = true;
    ac.apply_search(&failed, &d);
    assert_eq!(keys(&ac), ["user:U1"]);
    // The same query is not asked again.
    assert_eq!(ac.search_request(), None);
}

#[test]
fn channel_rows_members_then_others_then_archived() {
    let mut d = data(vec![]);
    d.channels = vec![
        channel("C1", "dev-old", true, true),
        channel("C2", "dev-open", false, false),
        channel("C3", "dev", true, false),
        AcChannel {
            private: true,
            ..channel("C4", "dev-secret", true, false)
        },
    ];
    let ac = opened("#dev", &d);
    assert_eq!(
        keys(&ac),
        ["channel:C3", "channel:C4", "channel:C2", "channel:C1"]
    );
    let rows = ac.rows();
    assert_eq!(rows[0].context, None);
    assert_eq!(rows[1].icon, AcIcon::Channel { private: true });
    assert_eq!(rows[2].context.as_deref(), Some("Not a member"));
    assert_eq!(rows[3].context.as_deref(), Some("Archived"));
    let accepted = opened("#dev", &d).accept().unwrap();
    assert_eq!(
        accepted.insertion,
        Insertion::Pill {
            id: "channel:C3".into(),
            label: "#dev".into(),
            trailing_space: true
        }
    );
}

#[test]
fn emoji_applies_preferred_skin_tone() {
    let mut d = AcData::default();
    let plain = opened(":wave", &d);
    let row = &plain.rows()[0];
    assert_eq!(row.primary, ":wave:");
    assert_eq!(
        row.icon,
        AcIcon::Emoji {
            unicode: Some("\u{1f44b}".into()),
            image: None
        }
    );
    let accepted = plain.clone().accept().unwrap();
    assert_eq!(
        accepted.insertion,
        Insertion::Pill {
            id: "emoji:wave:".into(),
            label: "\u{1f44b}".into(),
            trailing_space: true
        }
    );
    // Tone 3 is the medium-light modifier U+1F3FC.
    d.skin_tone = Some(3);
    let toned = opened(":wave", &d);
    assert_eq!(
        toned.rows()[0].icon,
        AcIcon::Emoji {
            unicode: Some("\u{1f44b}\u{1f3fc}".into()),
            image: None
        }
    );
    assert_eq!(
        toned.clone().accept().unwrap().insertion,
        Insertion::Pill {
            id: "emoji:wave:3".into(),
            label: "\u{1f44b}\u{1f3fc}".into(),
            trailing_space: true
        }
    );
    // An emoji with no tones is left as it is.
    let rocket = opened(":rocket", &d);
    match &rocket.clone().accept().unwrap().insertion {
        Insertion::Pill { id, .. } => assert_eq!(id, "emoji:rocket:"),
        other => panic!("{other:?}"),
    }
    // Frequent emoji come first.
    d.frequent_emoji = vec!["wink".into()];
    d.skin_tone = None;
    let ac = opened(":wi", &d);
    assert_eq!(ac.rows()[0].primary, ":wink:");
}

#[test]
fn skin_tone_pref_forms_parse() {
    use serde_json::json;
    assert_eq!(parse_skin_tone(&json!(3)), Some(3));
    assert_eq!(parse_skin_tone(&json!("3")), Some(3));
    assert_eq!(parse_skin_tone(&json!("skin-tone-4")), Some(4));
    assert_eq!(parse_skin_tone(&json!("1F3FD")), Some(4));
    assert_eq!(parse_skin_tone(&json!("1f3ff")), Some(6));
    assert_eq!(parse_skin_tone(&json!(2)), Some(2));
    assert_eq!(parse_skin_tone(&json!(6)), Some(6));
    // 1 is the default yellow: no tone.
    assert_eq!(parse_skin_tone(&json!(1)), None);
    assert_eq!(parse_skin_tone(&json!(7)), None);
    assert_eq!(parse_skin_tone(&json!("")), None);
    assert_eq!(parse_skin_tone(&json!(null)), None);
    assert_eq!(parse_skin_tone(&json!("nonsense")), None);
}

#[test]
fn emoji_custom_row_has_image() {
    let d = AcData {
        custom_emoji: Arc::new(CustomEmoji::from_pairs([(
            "party_parrot".to_string(),
            "https://e.example/pp.png".to_string(),
        )])),
        ..AcData::default()
    };
    let ac = opened(":party_p", &d);
    assert_eq!(ac.rows()[0].primary, ":party_parrot:");
    assert_eq!(
        ac.rows()[0].icon,
        AcIcon::Emoji {
            unicode: None,
            image: Some(MediaKey("https://e.example/pp.png".into()))
        }
    );
    assert_eq!(
        ac.clone().accept().unwrap().insertion,
        Insertion::Pill {
            id: "emoji:party_parrot:".into(),
            label: ":party_parrot:".into(),
            trailing_space: true
        }
    );
}

#[test]
fn selection_wraps() {
    let d = data(vec![
        person("U1", "ann", "", "ann", true),
        person("U2", "bea", "", "bea", true),
        person("U3", "cat", "", "cat", true),
    ]);
    // Three people, then @here and @channel.
    let mut ac = opened("@", &d);
    assert_eq!(ac.selected(), 0);
    ac.move_up();
    assert_eq!(ac.selected(), ac.rows().len() - 1);
    ac.move_down();
    assert_eq!(ac.selected(), 0);
    ac.move_down();
    assert_eq!(ac.selected(), 1);
}

#[test]
fn accept_person_gives_pill_with_space() {
    let d = data(vec![person("U1", "ann", "Ann Lee", "ann", true)]);
    let mut ac = opened("hi @an", &d);
    let accepted = ac.accept().unwrap();
    // The whole `@an`, as chars: the pill replaces it.
    assert_eq!(accepted.range, 3..6);
    assert_eq!(
        accepted.insertion,
        Insertion::Pill {
            id: "user:U1".into(),
            label: "@ann".into(),
            trailing_space: true
        }
    );
    assert!(!ac.is_open());
    // A command is plain text.
    let mut d = data(vec![]);
    d.commands = builtin_commands();
    let mut ac = opened("/shr", &d);
    let accepted = ac.accept().unwrap();
    assert_eq!(accepted.range, 0..4);
    assert_eq!(accepted.insertion, Insertion::Text("/shrug ".into()));
    // Esc closes it for this trigger until the text moves on.
    let mut ac = opened("hi @an", &data(vec![person("U1", "ann", "", "ann", true)]));
    ac.close();
    assert!(!ac.is_open());
    ac.update(
        trig("hi @an"),
        &data(vec![person("U1", "ann", "", "ann", true)]),
    );
    assert!(!ac.is_open());
}

#[test]
fn max_25_rows() {
    let people = (0..40)
        .map(|i| {
            person(
                &format!("U{i}"),
                &format!("user{i:02}"),
                "",
                &format!("u{i}"),
                true,
            )
        })
        .collect();
    let d = data(people);
    assert_eq!(opened("@user", &d).rows().len(), MAX_ROWS);
    assert_eq!(MAX_ROWS, 25);
}

#[test]
fn commands_come_from_builtins_and_the_loaded_list() {
    struct Loaded;
    impl CommandSource for Loaded {
        fn loaded(&self) -> Vec<AcCommand> {
            vec![AcCommand {
                aliases: vec!["vote".into()],
                name: "poll".into(),
                description: "Create a poll".into(),
                usage: "[question]".into(),
                app: Some("Pollster".into()),
            }]
        }
    }
    assert!(NoCommands.loaded().is_empty());
    let d = AcData {
        commands: all_commands(&Loaded, true),
        ..AcData::default()
    };
    let ac = opened("/po", &d);
    assert_eq!(keys(&ac), ["command:poll"]);
    assert_eq!(ac.rows()[0].context.as_deref(), Some("Pollster"));
    assert_eq!(keys(&opened("/vot", &d)), ["command:poll"], "by an alias");
    // All of them, past the other lists' row limit.
    assert_eq!(keys(&opened("/", &d)).len(), d.commands.len());
    assert!(d.commands.len() > MAX_ROWS);
}

fn edge_user(id: &str, name: &str) -> User {
    User {
        id: id.into(),
        name: name.to_lowercase(),
        real_name: Some(name.into()),
        ..Default::default()
    }
}

#[tokio::test(start_paused = true)]
async fn groups_and_skin_tone_load_and_name_the_pill() {
    let s = Shared::plain();
    *s.groups.lock().unwrap() = vec![UserGroup {
        id: "S1".into(),
        handle: "design".into(),
        name: "Design team".into(),
        description: String::new(),
        user_count: 0,
        users: vec![],
    }];
    *s.prefs.lock().unwrap() = Some(
        serde_json::json!({ "preferred_skin_tone": "skin-tone-3" })
            .as_object()
            .unwrap()
            .clone(),
    );
    let r = start(s).await;
    let v = r
        .until(|v| !v.autocomplete.groups.is_empty() && v.autocomplete.skin_tone.is_some())
        .await;
    assert_eq!(v.autocomplete.groups[0].handle, "design");
    assert_eq!(v.autocomplete.skin_tone, Some(3));
    assert_eq!(
        v.pill_names
            .label(&Inline::Group("S1".into(), Default::default()))
            .as_deref(),
        Some("@design")
    );
    // A group that does not exist keeps showing its id.
    assert_eq!(
        v.pill_names
            .label(&Inline::Group("S9".into(), Default::default()))
            .as_deref(),
        Some("@S9")
    );
}

#[tokio::test(start_paused = true)]
async fn people_search_asks_the_edge_and_caches_the_people() {
    let s = Shared::plain();
    *s.edge_users.lock().unwrap() = Some(vec![edge_user("U9", "Dee Remote")]);
    let r = start(s).await;
    r.open("C1").await;
    r.send(slack_core::Command::AutocompleteSearch {
        composer: "C1".into(),
        seq: 7,
        query: "dee".into(),
        channel: Some("C1".into()),
    });
    let v = r
        .until(|v| v.autocomplete_search.as_ref().is_some_and(|a| a.seq == 7))
        .await;
    let answer = v.autocomplete_search.as_ref().unwrap();
    assert_eq!(
        (answer.composer.as_str(), answer.query.as_str()),
        ("C1", "dee")
    );
    assert!(!answer.failed);
    assert_eq!(answer.people.len(), 1);
    assert_eq!(answer.people[0].id, "U9");
    assert_eq!(answer.people[0].name, "Dee Remote");
    assert_eq!(
        r.s.edge_calls.lock().unwrap().clone(),
        vec![("T1".to_string(), "dee".to_string(), Some("C1".to_string()))]
    );
    // Known from now on: local rows have her.
    let v = r
        .until(|v| v.autocomplete.people.iter().any(|p| p.id == "U9"))
        .await;
    assert!(v.autocomplete.people.iter().any(|p| p.name == "Dee Remote"));
}

/// A people search reply without pictures must not blank a known one: for a person loaded in
/// memory (U9, from an earlier search) and for one only the cache knows (U8).
#[tokio::test(start_paused = true)]
async fn pictureless_search_reply_keeps_known_pictures() {
    let pic = |id: &str| format!("https://avatars.slack-edge.com/{id}_72.png");
    let with = |id: &str, name: &str| User {
        avatar_url: Some(pic(id)),
        ..edge_user(id, name)
    };
    let store = slack_store::Store::open_in_memory().unwrap();
    store
        .put_users(&[slack_store::UserRecord {
            id: "U8".into(),
            name: "eve".into(),
            real_name: "Eve Cached".into(),
            avatar_url: Some(pic("U8")),
            ..Default::default()
        }])
        .unwrap();
    let s = Shared::plain();
    *s.edge_users.lock().unwrap() = Some(vec![with("U9", "Dee Remote")]);
    let r = start_with(s, store).await;
    r.open("C1").await;
    let search = |seq: u64, query: &str| slack_core::Command::AutocompleteSearch {
        composer: "C1".into(),
        seq,
        query: query.into(),
        channel: Some("C1".into()),
    };
    r.send(search(1, "dee"));
    r.until(|v| v.autocomplete_search.as_ref().is_some_and(|a| a.seq == 1))
        .await;
    *r.s.edge_users.lock().unwrap() = Some(vec![
        edge_user("U9", "Dee Remote"),
        edge_user("U8", "Eve Cached"),
    ]);
    r.send(search(2, "e"));
    r.until(|v| v.autocomplete_search.as_ref().is_some_and(|a| a.seq == 2))
        .await;
    let v = r
        .until(|v| v.autocomplete.people.iter().any(|p| p.id == "U8"))
        .await;
    let avatar = |id: &str| {
        v.autocomplete
            .people
            .iter()
            .find(|p| p.id == id)
            .unwrap()
            .avatar
            .clone()
    };
    assert_eq!(avatar("U9"), Some(MediaKey(pic("U9"))));
    assert_eq!(avatar("U8"), Some(MediaKey(pic("U8"))));
}

#[tokio::test(start_paused = true)]
async fn people_search_error_answers_failed() {
    // The fake has no edge: the call is unsupported.
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.send(slack_core::Command::AutocompleteSearch {
        composer: "C1".into(),
        seq: 3,
        query: "ann".into(),
        channel: None,
    });
    let v = r
        .until(|v| v.autocomplete_search.as_ref().is_some_and(|a| a.seq == 3))
        .await;
    let answer = v.autocomplete_search.as_ref().unwrap();
    assert!(answer.failed);
    assert!(answer.people.is_empty());
    // The people the core knows are still offered.
    let mut ac = Autocomplete::new("C1");
    ac.update(trig("@ann"), &v.autocomplete);
    assert!(ac.rows().iter().any(|row| row.primary == "Ann"));
}

#[test]
fn an_open_list_says_its_count_once_it_settles() {
    let d = data(vec![
        person("U1", "Ana", "Ana A", "ana", true),
        person("U2", "Andy", "Andy B", "andy", true),
    ]);
    let mut ac = opened("#zz", &d);
    assert_eq!(ac.announcement(), None, "a list that never opened");
    let mut ac = opened("@an", &d);
    assert_eq!(ac.announcement().as_deref(), Some("2 suggestions"));
    ac.move_down();
    assert_eq!(ac.announcement(), None, "not on an arrow");
    ac.update(trig("@and"), &d);
    assert_eq!(ac.announcement().as_deref(), Some("1 suggestion"));
    // Emptied, with a search out: its answer may bring rows.
    ac.search_request().unwrap();
    ac.update(trig("@andx"), &d);
    assert_eq!(ac.announcement(), None);
    ac.close();
    ac.update(None, &d);
    ac.update(trig("@an"), &d);
    assert_eq!(ac.announcement().as_deref(), Some("2 suggestions"));
    ac.update(trig("@anq"), &d);
    assert_eq!(ac.announcement().as_deref(), Some("No matches"));
}
