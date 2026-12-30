use slack_store::*;

use crate::support::*;

#[test]
fn a_dropped_file_leaves_its_messages_and_does_not_come_back() {
    let s = Store::open_in_memory().unwrap();
    let file = |id: &str| FileRecord {
        id: id.into(),
        ..FileRecord::default()
    };
    let mut both = msg("100.000001", "two");
    both.files = vec![file("F1"), file("F2")];
    let mut other = msg("100.000002", "one");
    other.files = vec![file("F11")];
    s.put_messages("C1", &[both.clone(), other]).unwrap();
    let deleted = |s: &Store| -> Vec<bool> {
        let rows = s.latest_messages("C1", 10).unwrap();
        rows.into_iter().map(|m| m.files_deleted).collect()
    };
    let ids = |s: &Store| -> Vec<Vec<String>> {
        let rows = s.latest_messages("C1", 10).unwrap();
        let of = |m: MessageRecord| m.files.into_iter().map(|f| f.id).collect();
        rows.into_iter().map(of).collect()
    };
    assert_eq!(deleted(&s), [false, false]);
    s.drop_file("F1").unwrap();
    assert_eq!(ids(&s), [["F2"], ["F11"]]);
    assert_eq!(deleted(&s), [true, false]);
    // A page Slack answered before the delete.
    s.put_messages("C1", &[both]).unwrap();
    assert_eq!(ids(&s), [["F2"], ["F11"]]);
    assert_eq!(deleted(&s), [true, false]);
    let mut marked = msg("100.000002", "");
    marked.files_deleted = true;
    s.put_messages("C1", &[marked]).unwrap();
    assert_eq!(deleted(&s), [true, true]);
}

#[test]
fn files_survive_store_roundtrip() {
    let s = Store::open_in_memory().unwrap();
    let mut m = parent("100.000001", "see attached");
    m.files = vec![
        FileRecord {
            access: Some("visible".into()),
            user: Some("U1".into()),
            id: "F1".into(),
            alt: Some("A shot of the app".into()),
            name: Some("shot.png".into()),
            title: Some("Shot".into()),
            mimetype: Some("image/png".into()),
            filetype: Some("png".into()),
            size: Some(1_234_567),
            url_private: Some("https://files.slack.com/files-pri/T1-F1/shot.png".into()),
            url_private_download: Some(
                "https://files.slack.com/files-pri/T1-F1/download/shot.png".into(),
            ),
            thumbs: vec![
                ThumbRecord {
                    size: 360,
                    url: "https://files.slack.com/t360.png".into(),
                    w: Some(360),
                    h: Some(270),
                },
                ThumbRecord {
                    size: 720,
                    url: "https://files.slack.com/t720.png".into(),
                    w: None,
                    h: None,
                },
            ],
            original_w: Some(1440),
            original_h: Some(1080),
            permalink: None,
            edit_link: None,
            clip: ClipRecord {
                mp4: Some("https://files.slack.com/shot.mp4".into()),
                duration_ms: Some(12_000),
                wave: vec![1, 100],
                ..ClipRecord::default()
            },
            mode: Some("snippet".into()),
            preview: Some("a\nb".into()),
            lines: Some(9),
            preview_is_truncated: true,
            is_external: true,
        },
        FileRecord {
            id: "F2".into(),
            ..FileRecord::default()
        },
    ];
    let mut r = reply("100.000002", "100.000001", "and this");
    r.files = vec![FileRecord {
        id: "F3".into(),
        filetype: Some("pdf".into()),
        ..FileRecord::default()
    }];
    s.put_messages("C1", &[m.clone(), r.clone()]).unwrap();
    assert_eq!(s.latest_messages("C1", 1).unwrap(), vec![m.clone()]);
    assert_eq!(
        s.thread_messages("C1", "100.000001").unwrap(),
        vec![m.clone(), r.clone()]
    );
    assert_eq!(s.message("C1", "100.000002").unwrap(), Some(r));
    assert_eq!(s.message("C1", "9.000001").unwrap(), None);
}

#[test]
fn custom_emoji_replace_and_read() {
    let s = Store::open_in_memory().unwrap();
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    s.replace_custom_emoji(&[pair("a", "https://x/a.png"), pair("b", "alias:a")])
        .unwrap();
    s.replace_custom_emoji(&[pair("c", "alias:a")]).unwrap();
    assert_eq!(s.custom_emoji().unwrap(), vec![pair("c", "alias:a")]);
}

#[test]
fn muted_replace_and_read() {
    let s = Store::open_in_memory().unwrap();
    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(s.muted().unwrap().is_empty());
    s.replace_muted(&ids(&["C2", "C1", "C2"])).unwrap();
    assert_eq!(s.muted().unwrap(), ids(&["C1", "C2"]));
    s.replace_muted(&ids(&["D1"])).unwrap();
    assert_eq!(s.muted().unwrap(), ids(&["D1"]));
    s.replace_muted(&[]).unwrap();
    assert!(s.muted().unwrap().is_empty());
}

fn recent(text: &str) -> StatusRecentRecord {
    StatusRecentRecord {
        emoji: ":bus:".into(),
        text: text.into(),
        clear: "1h".into(),
    }
}

/// A cache from before these tables opens with its rows.
#[test]
fn kept_tables_are_added_without_losing_the_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let s = Store::open(&path).unwrap();
    s.put_messages("C1", &[msg("1.000001", "hi")]).unwrap();
    drop(s);
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "DROP TABLE status_recents; DROP TABLE status_pause; DROP TABLE sidebar_local;",
        )
        .unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(s.latest_messages("C1", 10).unwrap().len(), 1);
    assert_eq!(s.status_pause().unwrap(), None);
    assert_eq!(s.sidebar_local("order").unwrap(), None);
    drop(s);
}

/// A message cached before files had descriptions still loads, its file without one.
#[test]
fn a_file_cached_without_a_description_loads() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let s = Store::open(&path).unwrap();
    s.put_messages("C1", &[msg("1.000001", "hi")]).unwrap();
    drop(s);
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        let old = r#"[{"id":"F1","name":"a.png","title":"a.png","mimetype":"image/png"}]"#;
        c.execute("UPDATE messages SET files = ?1", [old]).unwrap();
    }
    let s = Store::open(&path).unwrap();
    let files = s.latest_messages("C1", 10).unwrap().remove(0).files;
    assert_eq!((files[0].id.as_str(), &files[0].alt), ("F1", &None));
    drop(s);
}

fn unsent(text: &str) -> OutboxRecord {
    OutboxRecord {
        channel: "C1".into(),
        thread_ts: Some("1.000001".into()),
        user: Some("U0".into()),
        ts: "2.000001".into(),
        text: text.into(),
        broadcast: true,
        files: false,
        rich: Some("{}".into()),
    }
}

fn with_files() -> OutboxRecord {
    OutboxRecord {
        files: true,
        ..unsent("with files")
    }
}

/// What the user wrote or chose here survives a schema version change; Slack's data is dropped.
#[test]
fn what_only_this_computer_knows_survives_a_schema_bump() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    {
        let s = Store::open(&path).unwrap();
        s.put_messages("C1", &[msg("1.000001", "hi")]).unwrap();
        s.save_draft("C1", "half a thought", 10).unwrap();
        s.replace_status_recents(&[recent("Lunch"), recent("Out")])
            .unwrap();
        s.put_status_pause(Some(1_700_000_000)).unwrap();
        s.save_draft("C1:1.000001", "a reply", 11).unwrap();
        let gone = s.put_outbox(&unsent("sent since")).unwrap();
        s.put_outbox(&unsent("not sent")).unwrap();
        s.put_outbox(&with_files()).unwrap();
        s.delete_outbox(gone).unwrap();
        s.set_edit("C1", "1.000001", Some("an edit")).unwrap();
        s.save_draft("C2", "gone", 12).unwrap();
        s.delete_draft("C2").unwrap();
        s.touch_recent("C1", 10).unwrap();
        s.touch_search("budget", 10).unwrap();
        s.replace_sections(&[section("L1", "standard", None, &["C1"])])
            .unwrap();
        s.set_collapsed("L1", true).unwrap();
        s.set_pref("sidebar_show", "unreads").unwrap();
        s.set_sidebar_local("order", "old").unwrap();
        s.set_sidebar_local("order", "[]").unwrap();
    }
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.pragma_update(None, "user_version", 9999).unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert!(s.latest_messages("C1", 10).unwrap().is_empty());
    assert!(s.sections().unwrap().is_empty(), "sections are cache");
    assert_eq!(edits(&s), ["C1 1.000001 an edit"]);
    assert_eq!(s.recents().unwrap(), ["C1"]);
    assert_eq!(s.searches().unwrap(), ["budget"]);
    assert_eq!(s.collapsed().unwrap(), ["L1"]);
    assert_eq!(s.sidebar_local("order").unwrap().as_deref(), Some("[]"));
    assert_eq!(s.pref("sidebar_show").unwrap().as_deref(), Some("unreads"));
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    let texts = |s: &Store| {
        let drafts = s.drafts_timed().unwrap().into_iter();
        drafts.map(|d| (d.0, d.1)).collect::<Vec<_>>()
    };
    assert_eq!(
        texts(&s),
        vec![pair("C1", "half a thought"), pair("C1:1.000001", "a reply")]
    );
    assert_eq!(
        s.status_recents().unwrap(),
        [recent("Lunch"), recent("Out")],
        "in order"
    );
    let outbox: Vec<_> = s.outbox().unwrap().into_iter().map(|o| o.1).collect();
    assert_eq!(outbox, [unsent("not sent"), with_files()]);
    assert_eq!(s.status_pause().unwrap(), Some(1_700_000_000));
    s.put_status_pause(None).unwrap();
    assert_eq!(s.status_pause().unwrap(), None);
    s.save_draft("C1", "edited", 13).unwrap();
    assert_eq!(texts(&s)[0], pair("C1", "edited"));
    drop(s);
}

#[test]
fn recents_keep_the_newest_fifty() {
    let s = Store::open_in_memory().unwrap();
    for i in 0..=slack_store::MAX_RECENTS as i64 {
        s.touch_recent(&format!("C{i}"), i).unwrap();
    }
    let r = s.recents().unwrap();
    assert_eq!(r.len(), slack_store::MAX_RECENTS);
    assert_eq!(r[0], format!("C{}", slack_store::MAX_RECENTS));
    assert!(!r.contains(&"C0".to_string()), "the oldest goes");
}

#[test]
fn sections_replace_and_read_in_list_order() {
    let s = Store::open_in_memory().unwrap();
    let a = section("L2", "standard", Some("L1"), &["C2", "C1"]);
    let b = section("L1", "channels", None, &[]);
    s.replace_sections(&[a.clone(), b.clone()]).unwrap();
    assert_eq!(s.sections().unwrap(), vec![a.clone(), b]);
    s.replace_sections(std::slice::from_ref(&a)).unwrap();
    assert_eq!(s.sections().unwrap(), vec![a], "replace drops the rest");
}

#[test]
fn prefs_set_and_overwrite() {
    let s = Store::open_in_memory().unwrap();
    assert_eq!(s.pref("channel_sort").unwrap(), None);
    s.set_pref("channel_sort", "default").unwrap();
    s.set_pref("channel_sort", "recent").unwrap();
    assert_eq!(s.pref("channel_sort").unwrap().as_deref(), Some("recent"));
}

#[test]
fn collapse_survives_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    {
        let s = Store::open(&path).unwrap();
        s.set_collapsed("L1", true).unwrap();
        s.set_collapsed("L2", true).unwrap();
        s.set_collapsed("L2", false).unwrap();
        s.set_collapsed("L3", true).unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(s.collapsed().unwrap(), ["L1", "L3"]);
    drop(s);
}

#[test]
fn attachments_survive_cache_round_trip() {
    let attachment = AttachmentRecord {
        id: Some(1),
        title: Some("Example".into()),
        title_link: Some("https://example.com/a".into()),
        from_url: Some("https://example.com/a".into()),
        color: Some("36a64f".into()),
        image_url: Some("https://example.com/i.png".into()),
        image_width: Some(640),
        image_height: Some(480),
        fields: vec![AttachmentFieldRecord {
            title: Some("Status".into()),
            value: Some("open".into()),
            short: true,
        }],
        message_blocks: vec![BlockRecord::Header { text: "h".into() }],
        ..AttachmentRecord::default()
    };
    let blocks = vec![
        BlockRecord::Section {
            text: Some(BlockTextRecord {
                text: "*hi*".into(),
                mrkdwn: true,
                emoji: true,
            }),
            fields: vec![],
            accessory_image: Some(BlockImageRecord {
                url: "https://example.com/a.png".into(),
                alt: None,
            }),
            accessory: None,
        },
        BlockRecord::Context {
            elements: vec![ContextElementRecord::Image {
                url: "https://example.com/c.png".into(),
                alt: Some("c".into()),
            }],
        },
        BlockRecord::Divider,
        BlockRecord::Other,
    ];
    let mut m = msg("1.000001", "link");
    m.attachments = vec![attachment];
    m.blocks = blocks;
    m.pinned_to = vec!["C1".into()];
    let s = Store::open_in_memory().unwrap();
    s.put_messages("C1", std::slice::from_ref(&m)).unwrap();
    assert_eq!(s.message("C1", "1.000001").unwrap().unwrap(), m);
    assert_eq!(s.latest_messages("C1", 10).unwrap(), vec![m]);
}

#[test]
fn actions_block_round_trips_through_the_store() {
    let raw = r#"{"type":"x","value":"s3cret","extra":[1,null]}"#;
    let value = || ElementValue("s3cret".into());
    let option = |text: &str| ElementOptionRecord {
        text: text.into(),
        description: Some("more".into()),
        value: Some(value()),
        url: Some("https://example.com/o".into()),
        raw: ElementValue(raw.into()),
    };
    let info = ControlRecord {
        action_id: Some("ack".into()),
        block_id: Some("act".into()),
        confirm: Some(Box::new(ConfirmRecord {
            title: Some("Sure?".into()),
            text: Some("Pages stop".into()),
            confirm: Some("Yes".into()),
            deny: Some("No".into()),
            style: Some("danger".into()),
        })),
        legacy: Some(Box::new(LegacyIdsRecord {
            callback_id: Some("ticket".into()),
            attachment_id: 1,
            id: Some("2".into()),
            name: Some("who".into()),
        })),
        raw: Some(ElementValue(raw.into())),
    };
    let select = |source, initial| {
        ElementRecord::Select(Box::new(SelectRecord {
            info: info.clone(),
            multi: true,
            max_selected: Some(2),
            source,
            placeholder: Some("Severity".into()),
            groups: vec![OptionGroupRecord {
                label: Some("Loud".into()),
                options: vec![option("High"), option("Low")],
            }],
            initial,
        }))
    };
    let filter = Some(ConversationFilterRecord {
        include: vec!["im".into()],
        exclude_external: true,
        exclude_bots: false,
    });
    let mut m = msg("1.000001", "alert");
    m.bot_id = Some("B1".into());
    m.app_id = Some("A1".into());
    m.bot = Some(BotRecord {
        team_id: Some("T1".into()),
        function_execution_id: Some("Fx1".into()),
        ..BotRecord::default()
    });
    let elements = vec![
        ElementRecord::Button(ButtonRecord {
            info: info.clone(),
            text: "Acknowledge".into(),
            value: Some(value()),
            url: None,
            style: Some("primary".into()),
        }),
        select(
            SelectSourceRecord::External {
                min_query_length: 3,
            },
            PicksRecord::Options(vec![option("High")]),
        ),
        select(
            SelectSourceRecord::Conversations { filter },
            PicksRecord::Ids(vec!["C1".into()]),
        ),
        ElementRecord::Overflow(OverflowRecord {
            info: info.clone(),
            options: vec![option("Dashboard")],
        }),
        ElementRecord::Picker(PickerRecord {
            info: info.clone(),
            kind: PickerKindRecord::Time,
            placeholder: None,
            initial: Some("09:30".into()),
        }),
        ElementRecord::Choices(ChoicesRecord {
            info,
            radio: true,
            options: vec![option("Yes")],
            initial: vec![option("Yes")],
        }),
        ElementRecord::Unsupported {
            label: "Start".into(),
        },
    ];
    m.attachments = vec![AttachmentRecord {
        bot_id: Some("B2".into()),
        app_id: Some("A2".into()),
        callback_id: Some("ticket".into()),
        ..AttachmentRecord::default()
    }];
    m.blocks = vec![
        BlockRecord::Section {
            text: None,
            fields: vec![],
            accessory_image: None,
            accessory: Some(elements[0].clone()),
        },
        BlockRecord::Actions { elements },
    ];
    let s = Store::open_in_memory().unwrap();
    s.put_messages("C1", std::slice::from_ref(&m)).unwrap();
    let got = s.message("C1", "1.000001").unwrap().unwrap();
    assert_eq!(got, m);
    // The value is stored, and never printed.
    assert!(!format!("{got:?}").contains("s3cret"));
}

#[test]
fn scheduled_threads_persist_and_prune() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    {
        let s = Store::open(&path).unwrap();
        s.put_scheduled_thread("Q1", "C1", "1.000001").unwrap();
        s.put_scheduled_thread("Q2", "C1", "2.000001").unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(
        s.scheduled_thread("Q1").unwrap().as_deref(),
        Some("1.000001")
    );
    s.retain_scheduled_threads(&["Q2".to_string()]).unwrap();
    assert_eq!(s.scheduled_thread("Q1").unwrap(), None);
    s.delete_scheduled_thread("Q2").unwrap();
    assert_eq!(s.scheduled_thread("Q2").unwrap(), None);
    drop(s);
}

#[test]
fn searches_newest_first_repeat_moves_up_blank_skipped_cap_ten() {
    let s = Store::open_in_memory().unwrap();
    s.touch_search("a", 1).unwrap();
    s.touch_search("b", 2).unwrap();
    s.touch_search("  ", 3).unwrap();
    s.touch_search("a", 4).unwrap();
    assert_eq!(s.searches().unwrap(), ["a", "b"]);
    // The same instant: the later touch is first.
    s.touch_search("c", 4).unwrap();
    assert_eq!(s.searches().unwrap(), ["c", "a", "b"]);
    for i in 0..slack_store::MAX_SEARCHES as i64 + 3 {
        s.touch_search(&format!("q{i}"), 10 + i).unwrap();
    }
    let all = s.searches().unwrap();
    assert_eq!(all.len(), slack_store::MAX_SEARCHES);
    assert_eq!(all[0], format!("q{}", slack_store::MAX_SEARCHES + 2));
    assert!(!all.contains(&"a".to_string()), "the oldest go");
}

#[test]
fn searches_are_per_cache_file_and_survive_reopening() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    let (a, b) = (dir.join("cache-T1.sqlite"), dir.join("cache-T2.sqlite"));
    let s = Store::open(&a).unwrap();
    s.touch_search("launch", 1).unwrap();
    drop(s);
    Store::open(&b).unwrap().touch_search("other", 2).unwrap();
    assert_eq!(Store::open(&a).unwrap().searches().unwrap(), ["launch"]);
    assert_eq!(Store::open(&b).unwrap().searches().unwrap(), ["other"]);
}

#[test]
fn drafts_come_with_the_time_of_their_last_save() {
    let s = Store::open_in_memory().unwrap();
    s.save_draft("C2", "b", 7).unwrap();
    s.save_draft("C1", "a", 5).unwrap();
    s.save_draft("C2", "b again", 9).unwrap();
    assert_eq!(
        s.drafts_timed().unwrap(),
        [
            ("C1".into(), "a".into(), 5),
            ("C2".into(), "b again".into(), 9)
        ]
    );
}

fn edits(s: &Store) -> Vec<String> {
    let rows = s.edits().unwrap().into_iter();
    rows.map(|(channel, ts, value)| format!("{channel} {ts} {value}"))
        .collect()
}

#[test]
fn unsaved_edits_are_kept_one_per_message_until_the_message_goes() {
    let s = Store::open_in_memory().unwrap();
    let (a, b, c) = (
        msg("1.000001", "a"),
        msg("2.000001", "b"),
        msg("3.000001", "c"),
    );
    s.put_messages("C1", &[a.clone(), b.clone(), c.clone()])
        .unwrap();
    for (ts, value) in [
        ("1.000001", "a1"),
        ("2.000001", "b1"),
        ("3.000001", "c1"),
        ("1.000001", "a2"),
        // Of a message not cached.
        ("0.000001", "old"),
    ] {
        s.set_edit("C1", ts, Some(value)).unwrap();
    }
    s.set_edit("C2", "1.000001", Some("other")).unwrap();
    let old = "C1 0.000001 old";
    assert_eq!(
        edits(&s),
        [
            "C2 1.000001 other",
            old,
            "C1 1.000001 a2",
            "C1 3.000001 c1",
            "C1 2.000001 b1"
        ],
        "the last one written first"
    );
    s.set_edit("C2", "1.000001", None).unwrap();
    s.delete_message("C1", "1.000001").unwrap();
    assert_eq!(edits(&s), [old, "C1 3.000001 c1", "C1 2.000001 b1"]);

    // Deleted while the app was closed: a fetch without it tells.
    s.replace_messages("C1", &[a.clone(), c.clone()], None)
        .unwrap();
    assert_eq!(edits(&s), [old, "C1 3.000001 c1"]);
    s.replace_range("C1", &[a], "0", "9.000000").unwrap();
    assert_eq!(edits(&s), [old]);
}

#[test]
fn file_views_are_newest_first_bounded_and_end_with_the_file() {
    let s = Store::open_in_memory().unwrap();
    for i in 0..=slack_store::MAX_FILE_VIEWS {
        s.touch_file_view(&format!("F{i}"), i as i64).unwrap();
    }
    s.touch_file_view("F1", 1000).unwrap();
    let views = s.file_views().unwrap();
    assert_eq!(views.len(), slack_store::MAX_FILE_VIEWS);
    assert_eq!(views[..2], ["F1".to_string(), "F50".to_string()]);
    assert!(!views.contains(&"F0".to_string()));
    s.drop_file("F1").unwrap();
    assert_eq!(s.file_views().unwrap()[0], "F50");
    s.delete_file_view("F50").unwrap();
    assert_eq!(s.file_views().unwrap()[0], "F49");
}
