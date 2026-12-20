use super::*;

#[test]
fn tz_from_env_then_localtime_then_utc() {
    use std::path::Path;
    let link = Path::new("/var/db/timezone/zoneinfo/Europe/Brussels");
    assert_eq!(
        tz_from(Some(":America/New_York"), Some(link)),
        chrono_tz::America::New_York
    );
    assert_eq!(tz_from(Some("Asia/Tokyo"), None), chrono_tz::Asia::Tokyo);
    assert_eq!(
        tz_from(Some("Not/AZone"), Some(link)),
        chrono_tz::Europe::Brussels
    );
    assert_eq!(tz_from(None, Some(link)), chrono_tz::Europe::Brussels);
    assert_eq!(
        tz_from(None, Some(Path::new("/etc/somewhere/else"))),
        chrono_tz::Tz::UTC
    );
    assert_eq!(tz_from(None, None), chrono_tz::Tz::UTC);
}

#[test]
fn encode_outgoing_escapes_and_trims() {
    let e = |s: &str| encode_outgoing(s);
    assert_eq!(e("  hi\n"), Some("hi".into()));
    assert_eq!(
        e("a < b && c > d"),
        Some("a &lt; b &amp;&amp; c &gt; d".into())
    );
    assert_eq!(
        e("&amp;"),
        Some("&amp;amp;".into()),
        "typed text is literal"
    );
    assert_eq!(
        e("<@U12AB> <#C1|general> <!here> <https://x.example/?a=1&b=2|docs>"),
        Some("<@U12AB> <#C1|general> <!here> <https://x.example/?a=1&b=2|docs>".into())
    );
    assert_eq!(e("<b>bold</b>"), Some("&lt;b&gt;bold&lt;/b&gt;".into()));
    assert_eq!(
        e("<@ada> <# x> <!>"),
        Some("&lt;@ada&gt; &lt;# x&gt; &lt;!&gt;".into())
    );
    assert_eq!(e("<@U1\n>"), Some("&lt;@U1\n&gt;".into()));
    assert_eq!(e("ünïcode <3"), Some("ünïcode &lt;3".into()));
    assert_eq!(e(" \n\t "), None);
    assert_eq!(e(""), None);
}

#[test]
fn edit_roundtrip_keeps_mentions_links_and_entities() {
    let raw = "<@U1> said x &lt; y &amp;&amp; <https://a.example/?q=1&amp;r=2|the link> &gt; ok &amp;amp; <!channel>";
    let edit = edit_text(raw);
    assert_eq!(
        edit,
        "<@U1> said x < y && <https://a.example/?q=1&amp;r=2|the link> > ok &amp; <!channel>"
    );
    assert_eq!(encode_outgoing(&edit).as_deref(), Some(raw));
    // A typed mention token is sent as a mention.
    assert_eq!(encode_outgoing("hi <@U2>").as_deref(), Some("hi <@U2>"));
}

#[test]
fn search_emoji_matches_shortcode_substring() {
    let names = |q: &str, n: usize| -> Vec<String> {
        search_emoji(q, n, &CustomEmoji::default())
            .into_iter()
            .map(|e| e.name)
            .collect()
    };
    let tada = search_emoji("tada", 5, &CustomEmoji::default());
    assert_eq!(tada[0].name, "tada");
    assert_eq!(tada[0].unicode.as_deref(), Some("🎉"));

    let smile = names("smile", 50);
    assert!(smile.iter().any(|n| n == "smile"));
    // Prefix matches first, each group alphabetical.
    let prefix = smile.iter().take_while(|n| n.starts_with("smile")).count();
    assert!(prefix >= 1 && prefix < smile.len(), "{smile:?}");
    assert!(
        smile[prefix..]
            .iter()
            .all(|n| n.contains("smile") && !n.starts_with("smile"))
    );
    let mut sorted = smile[..prefix].to_vec();
    sorted.sort();
    assert_eq!(smile[..prefix], sorted[..]);
    let mut sorted = smile[prefix..].to_vec();
    sorted.sort();
    assert_eq!(smile[prefix..], sorted[..]);

    assert_eq!(names(":TADA:", 1), ["tada"], "case and colons ignored");
    assert_eq!(names("smile", 3).len(), 3);
    assert!(names("zzzz_no_such", 10).is_empty());
    let first = names("", 10);
    assert_eq!(first.len(), 10);
    assert_eq!(first, names("  ", 10), "stable order");
    let mut unique = first.clone();
    unique.dedup();
    assert_eq!(unique.len(), 10);
}

#[test]
fn rows_carry_their_thread_root() {
    let parent = MessageRecord {
        thread_ts: Some("1000.000100".into()),
        reply_count: 1,
        ..msg(1000, Some("U1"), "parent")
    };
    let broadcast = MessageRecord {
        thread_ts: Some("1000.000100".into()),
        subtype: Some("thread_broadcast".into()),
        ..msg(1010, Some("U2"), "also here")
    };
    let plain = msg(1020, Some("U2"), "plain");
    let rows = rows_for(&[parent, broadcast, plain], None);
    let roots: Vec<_> = rows.iter().map(|r| r.thread_ts.as_deref()).collect();
    assert_eq!(roots, [Some("1000.000100"), Some("1000.000100"), None]);
}

#[test]
fn edit_changed_compares_what_would_be_sent() {
    let raw = "a &lt; b &amp; <@U1>";
    assert!(!edit_changed(raw, &edit_text(raw)));
    assert!(!edit_changed(raw, "  a < b & <@U1>\n"));
    assert!(edit_changed(raw, "a < b & <@U2>"));
    assert!(edit_changed(raw, "a &lt; b & <@U1>"));
    assert!(edit_changed(raw, "  "));
}

#[test]
fn row_has_avatar_key() {
    let rows = rows_for(
        &[
            msg(1000, Some("U2"), "known"),
            msg(1010, Some("U1"), "no avatar"),
            msg(1020, None, "bot"),
        ],
        None,
    );
    let keys: Vec<_> = rows.iter().map(|r| r.avatar.clone()).collect();
    assert_eq!(
        keys,
        [
            Some(MediaKey("https://avatars.slack-edge.com/bob_72.png".into())),
            None,
            None
        ]
    );
}
