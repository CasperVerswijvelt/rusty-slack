use super::*;

const DM: &str = "D0SELFDM01";

const SELFS: [Mode; 2] = [Mode::SelfDm, Mode::SelfDm];

fn ctx(earlier: &'static [Mode]) -> Ctx<'static> {
    Ctx {
        self_dm: DM,
        me: "U0ME123456",
        replies: None,
        earlier,
    }
}

fn prep(method: &str, params: Value) -> Result<Vec<(String, String)>, Refusal> {
    let step = Step {
        mode: Mode::SelfDm,
        method: method.into(),
        params,
    };
    prepare(&step, &ctx(&[]))
}

fn get<'a>(p: &'a [(String, String)], k: &str) -> &'a str {
    &p.iter().find(|(key, _)| key == k).unwrap().1
}

#[test]
fn read_allowlist_refuses_writes_and_users_list() {
    assert!(check_method(Mode::Read, "conversations.history").is_ok());
    for m in [
        "chat.postMessage",
        "users.list",
        "auth.signout",
        "chat.command",
        "conversations.open",
    ] {
        assert!(check_method(Mode::Read, m).is_err(), "{m}");
    }
    for m in [
        "users.list",
        "chat.command",
        "chat.shareMessage",
        "users.profile.set",
        "files.getUploadURLExternal",
    ] {
        assert!(check_method(Mode::SelfDm, m).is_err(), "{m}");
    }
    assert!(check_method(Mode::SelfDm, "chat.postMessage").is_ok());
}

#[test]
fn self_params_are_allowlisted_per_method() {
    for (m, p) in [
        (
            "reactions.add",
            json!({"channel": "self", "name": "eyes", "file": "F0ABC1234"}),
        ),
        (
            "reactions.remove",
            json!({"channel": "self", "name": "eyes", "file": "F0ABC1234"}),
        ),
        (
            "reactions.remove",
            json!({"channel": "self", "name": "eyes", "file_comment": "Fc0ABC1234"}),
        ),
        (
            "chat.postMessage",
            json!({"channel": "self", "text": "x", "attachments": []}),
        ),
        (
            "chat.postMessage",
            json!({"channel": "self", "text": "x", "link_names": true}),
        ),
        (
            "chat.postMessage",
            json!({"channel": "self", "text": "x", "parse": "full"}),
        ),
        ("pins.add", json!({"channel": "self", "file": "F0ABC1234"})),
    ] {
        let err = prep(m, p.clone()).unwrap_err();
        assert!(err.0.contains("not allowed"), "{m} {p}: {}", err.0);
    }
    assert!(
        prep(
            "reactions.add",
            json!({"channel": "self", "name": "eyes", "timestamp": "1.2"})
        )
        .is_ok()
    );
}

#[test]
fn self_guard_requires_the_self_dm() {
    let refused = |m: &str, p: Value| assert!(prep(m, p.clone()).is_err(), "{m} {p}");
    refused(
        "chat.postMessage",
        json!({"channel": "C0OTHER123", "text": "hi"}),
    );
    refused("chat.postMessage", json!({"text": "hi"}));
    refused("saved.add", json!({"item_id": "G0OTHER123", "ts": "1.2"}));
    refused(
        "saved.add",
        json!({"item_id": "self", "item_type": "file", "ts": "1.2"}),
    );
    refused(
        "chat.postMessage",
        json!({"channel": "self", "text": "see <#C0OTHER123|x>"}),
    );
    refused(
        "chat.postMessage",
        json!({"channel": "self", "text": "file F0ABC12345 here"}),
    );
    refused(
        "chat.postMessage",
        json!({"channel": "self", "text": "user W0ABC12345"}),
    );
    refused(
        "chat.postMessage",
        json!({"channel": "self", "blocks": [{"type": "rich_text",
                "elements": [{"type": "channel", "channel_id": "C0OTHER123"}]}]}),
    );
    assert!(
        prep(
            "chat.postMessage",
            json!({"channel": "self", "text": "fine", "thread_ts": "1700000000.000100"})
        )
        .is_ok()
    );
}

#[test]
fn self_guard_prefixes_posted_text_titles_and_file_names() {
    let p = prep(
        "chat.postMessage",
        json!({"channel": "self", "text": "hello"}),
    )
    .unwrap();
    assert_eq!(get(&p, "text"), "[rusty-slack test] hello");
    assert_eq!(get(&p, "channel"), DM);
    let p = prep(
        "chat.postMessage",
        json!({"channel": "self", "text": "[rusty-slack test] again"}),
    )
    .unwrap();
    assert_eq!(get(&p, "text"), "[rusty-slack test] again");
    let p = prep("files.upload", json!({"filename": "a.txt", "title": "A"})).unwrap();
    assert_eq!(get(&p, "filename"), "rusty-slack-test-a.txt");
    assert_eq!(get(&p, "title"), "[rusty-slack test] A");
    assert_eq!(get(&p, "initial_comment"), PREFIX);
    assert_eq!(get(&p, "channel"), DM);
}

#[test]
fn self_guard_always_puts_a_prefix_block_first() {
    let section = |t: &str| {
        json!([{"type": "rich_text", "elements": [{"type": "rich_text_section",
                "elements": [{"type": "text", "text": t}]}]}])
    };
    for t in ["bold claim", "[rusty-slack test] already"] {
        let p = prep(
            "chat.postMessage",
            json!({"channel": "self", "blocks": section(t)}),
        )
        .unwrap();
        let blocks: Value = serde_json::from_str(get(&p, "blocks")).unwrap();
        assert_eq!(blocks.as_array().unwrap().len(), 2);
        assert_eq!(blocks[0]["elements"][0]["elements"][0]["text"], PREFIX);
    }
    assert!(
        prep(
            "chat.postMessage",
            json!({"channel": "self", "blocks": "not json"})
        )
        .is_err()
    );
}

#[test]
fn a_json_escape_cannot_hide_a_foreign_id_in_blocks() {
    let blocks = |text: &str| {
        let raw = format!(r#"[{{"type": "section", "text": "{text}"}}]"#);
        prep(
            "chat.postMessage",
            json!({"channel": "self", "blocks": raw}),
        )
    };
    assert!(blocks("fine").is_ok());
    for text in [
        "C0OTHER123",
        r"\u0043OTHER1234",
        r"<#\u0043\u0030OTHER123>",
        r"\nC0OTHER123",
    ] {
        assert!(blocks(text).unwrap_err().0.contains("mentions"), "{text}");
    }
    let nested = json!([{"type": "x", "text": "line\nC0OTHER123"}]);
    let key = r#"[{"\u0043OTHER1234": 1}]"#;
    for b in [nested, json!(key)] {
        let p = json!({"channel": "self", "blocks": b});
        assert!(prep("chat.postMessage", p).is_err());
    }
}

#[test]
fn reference_values_must_be_short_ascii_tokens() {
    assert!(ref_value_ok("1700000000.000100"));
    assert!(ref_value_ok("Q0ABC_12-x="));
    assert!(ref_value_ok(&"a".repeat(64)));
    assert!(!ref_value_ok(&"a".repeat(65)));
    assert!(!ref_value_ok(""));
    assert!(!ref_value_ok("two words"));
    assert!(!ref_value_ok("caf\u{e9}"));
    assert!(!ref_value_ok("<@U123>"));

    let step = Step {
        mode: Mode::SelfDm,
        method: "chat.delete".into(),
        params: json!({"channel": "self", "ts": "$0/x"}),
    };
    let long = [json!({"x": "1".repeat(65)})];
    let spaced = [json!({"x": "not a ts"})];
    let fine = [json!({"x": "1700000000.000100"})];
    for (replies, ok) in [(&long[..], false), (&spaced[..], false), (&fine[..], true)] {
        let c = Ctx {
            replies: Some(replies),
            ..ctx(&SELFS[..1])
        };
        assert_eq!(prepare(&step, &c).is_ok(), ok, "{replies:?}");
    }
    // A reference to this or a later step is refused, even before any reply exists.
    assert!(prepare(&step, &ctx(&[])).is_err());
    assert!(prepare(&step, &Ctx::placeholder(&SELFS[..1])).is_ok());
    // A self step never takes a value from a read reply.
    assert!(prepare(&step, &Ctx::placeholder(&[Mode::Read])).is_err());
    let read = Step {
        mode: Mode::Read,
        method: "conversations.replies".into(),
        params: json!({"channel": "self", "ts": "$0/x"}),
    };
    assert!(prepare(&read, &Ctx::placeholder(&[Mode::SelfDm])).is_ok());
}

fn step(mode: Mode, method: &str, params: Value) -> Step {
    Step {
        mode,
        method: method.into(),
        params,
    }
}

#[test]
fn stars_list_is_a_read_with_its_own_parameters() {
    let check = |p: Value| prepare(&step(Mode::Read, "stars.list", p), &ctx(&[]));
    assert!(check(json!({"page": 1, "count": 100})).is_ok());
    assert!(check(json!({"user": "U0OTHER123"})).is_err());
    for m in ["stars.add", "stars.remove"] {
        assert!(check_method(Mode::Read, m).is_err());
        assert!(check_method(Mode::SelfDm, m).is_err());
    }
}

#[test]
fn a_press_is_never_a_step() {
    for mode in [Mode::Read, Mode::SelfDm] {
        assert!(check_method(mode, crate::press::METHOD).is_err());
    }
    for v in [
        json!({"press": "blocks.actions", "params": {}}),
        json!({"call": "auth.test", "press": {}}),
    ] {
        assert!(Step::parse(&v).is_err(), "{v}");
    }
}

fn draft(destinations: Value) -> Value {
    json!({"destinations": destinations, "text": "later", "date_scheduled": 1900000000})
}

#[test]
fn a_draft_goes_to_exactly_the_self_dm() {
    let other = "C0OTHER123";
    for d in [
        json!("self"),
        json!([]),
        json!({"channel_id": "self"}),
        json!([{"channel_id": other}]),
        json!([{"channel_id": "self"}, {"channel_id": other}]),
        json!([{"channel_id": "self"}, {"channel_id": "self"}]),
        json!([{"channel_id": "self", "thread_ts": "1700000000.000100"}]),
        json!([{"channel_id": "self", "user_ids": ["U0OTHER123"]}]),
        json!([{"user_ids": ["U0OTHER123"]}]),
        json!([{"channel_id": ["self", other]}]),
        json!([{"channel_id": "$0/channel"}]),
        json!("$0/draft/destinations"),
        // As JSON text, a repeated key among them.
        json!(r#"[{"channel_id": "C0OTHER123"}]"#),
        json!(r#"[{"channel_id": "C0OTHER123", "channel_id": "self"}]"#),
        json!(r#"[{"channel_id": "self"}] x"#),
    ] {
        for m in ["drafts.create", "drafts.update"] {
            let mut p = draft(d.clone());
            if m == "drafts.update" {
                p["draft_id"] = json!("Dr0ABC12345");
            }
            let s = step(Mode::SelfDm, m, p);
            assert!(prepare(&s, &ctx(&SELFS[..1])).is_err(), "{m} {d}");
        }
    }
    for d in [
        json!([{"channel_id": "self"}]),
        json!([{"channel_id": DM}]),
        json!(r#"[{"channel_id": "self"}]"#),
    ] {
        let p = prep("drafts.create", draft(d)).unwrap();
        assert_eq!(get(&p, "destinations"), r#"[{"channel_id":"D0SELFDM01"}]"#);
        assert!(get(&p, "blocks").contains("[rusty-slack test] later"));
        assert_eq!(get(&p, "date_scheduled"), "1900000000");
        assert_eq!(p.len(), 5);
    }
}

#[test]
fn a_draft_takes_only_what_a_scheduled_message_needs() {
    let base = || draft(json!([{"channel_id": "self"}]));
    for (k, v) in [
        ("blocks", json!([])),
        ("file_ids", json!(["F0ABC12345"])),
        ("channel", json!("self")),
        ("attachments", json!([])),
        ("is_from_composer", json!(false)),
        ("client_last_updated_ts", json!("now")),
        ("text", json!("see <#C0OTHER123>")),
        ("text", json!({"text": "x"})),
        ("text", json!("$0/draft/id")),
        ("date_scheduled", json!(0)),
        ("date_scheduled", json!("tomorrow")),
    ] {
        let mut p = base();
        p[k] = v.clone();
        let s = step(Mode::SelfDm, "drafts.create", p);
        assert!(prepare(&s, &ctx(&SELFS[..1])).is_err(), "{k} {v}");
    }
    for k in ["destinations", "text", "date_scheduled"] {
        let mut p = base();
        p.as_object_mut().unwrap().remove(k);
        assert!(prep("drafts.create", p).unwrap_err().0.contains(k));
    }
    assert!(prep("drafts.list", json!({"limit": 1})).is_err());
    assert!(prep("drafts.delete", json!({})).is_err());
    let delete = |ts: Value| {
        prep(
            "drafts.delete",
            json!({"draft_id": "Dr0ABC12345", "client_last_updated_ts": ts}),
        )
    };
    assert!(delete(json!("now")).is_ok());
    assert!(delete(json!("1700000000.0000000")).is_err());
    assert!(prep("drafts.send", json!({})).is_err());
    for m in ["drafts.create", "drafts.list", "drafts.delete"] {
        assert!(check_method(Mode::Read, m).is_err());
    }
}

#[test]
fn only_a_live_prefixed_draft_to_the_self_dm_is_own() {
    let own = json!({"destinations": [{"channel_id": DM, "user_ids": ["U0ME123456"]}],
            "is_sent": false, "is_deleted": false, "blocks": [{"type": "rich_text", "elements": [
                {"type": "rich_text_section", "elements": [
                    {"type": "text", "text": "[rusty-slack test] x"}]}]}]});
    assert!(is_own_draft(&own, DM));
    for (at, v) in [
        ("/destinations/0/channel_id", json!("C0OTHER123")),
        ("/destinations", json!([])),
        (
            "/destinations",
            json!([{"channel_id": DM}, {"channel_id": "C0OTHER123"}]),
        ),
        (
            "/destinations/0",
            json!({"channel_id": DM, "thread_ts": "1700000000.000100"}),
        ),
        ("/is_sent", json!(true)),
        ("/is_deleted", json!(true)),
        ("/blocks/0/elements/0/elements/0/text", json!("my own note")),
        ("/blocks", json!([])),
    ] {
        let mut d = own.clone();
        *d.pointer_mut(at).unwrap() = v.clone();
        assert!(!is_own_draft(&d, DM), "{at} {v}");
    }
}

#[test]
fn a_recording_runs_only_self_steps_without_drafts() {
    let post = step(Mode::SelfDm, "chat.postMessage", json!({}));
    assert!(check_recording_steps(std::slice::from_ref(&post)).is_ok());
    for s in [
        step(Mode::Read, "conversations.history", json!({})),
        step(Mode::SelfDm, "drafts.create", json!({})),
    ] {
        assert!(check_recording_steps(&[post.clone(), s]).is_err());
    }
}
