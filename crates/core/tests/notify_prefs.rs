//! Notification prefs (phase 8 T10a): parsing, levels, keywords, group mentions, sound,
//! temporary mutes, writes, `pref_change` and the prefs read. A fake source and a channel-fed
//! gateway; paused tokio time, no network.

mod notify_support;

use notify_support::*;
use serde_json::{Value, json};
use slack_core::*;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn global(level: &str) -> (&'static str, Value) {
    all(json!({ "global": { "global_desktop": level } }))
}

#[test]
fn parses_all_notifications_prefs_string_and_object() {
    let value = json!({
        "global": {
            "global_desktop": "everything",
            "global_mpdm_desktop": "mentions_dms",
            "global_keywords": "release, Ship it",
        },
        "channels": {
            "C1": { "desktop": "nothing", "mobile": "everything", "muted": "true" },
            "C2": { "desktop": "default", "temp_mute_expiration_ts": "1800000000" },
            "C3": { "temp_mute_expiration_ts": 1_800_000_100 },
            "C4": { "temp_mute_expiration_ts": 0 },
        },
    });
    for form in [Value::String(value.to_string()), value.clone()] {
        let mut p = NotifyPrefs::default();
        assert!(p.apply("all_notifications_prefs", &form));
        assert_eq!((p.global, p.mpdm), (Level::Everything, Level::Mentions));
        assert_eq!(p.keywords, ["release", "Ship it"]);
        assert_eq!(p.channels["C1"].desktop, Some(Level::Nothing));
        assert_eq!(p.channels["C1"].mobile, Some(Level::Everything));
        assert_eq!(p.channels["C2"].desktop, None);
        assert_eq!(p.channels["C2"].temp_mute_until, Some(1_800_000_000));
        assert_eq!(p.channels["C3"].temp_mute_until, Some(1_800_000_100));
        assert_eq!(p.channels["C4"].temp_mute_until, None);
    }
    // Unreadable values change nothing; a missing global gives the defaults.
    let mut p = NotifyPrefs::default();
    assert!(!p.apply("all_notifications_prefs", &json!("{broken")));
    assert!(!p.apply("all_notifications_prefs", &json!(42)));
    assert!(!p.apply("dnd_enabled", &json!(true)));
    assert_eq!(p, NotifyPrefs::default());
    assert!(p.apply("all_notifications_prefs", &json!("{}")));
    assert_eq!((p.global, p.mpdm), (Level::Mentions, Level::Everything));
    // mute_sounds as a bool or a string.
    for (v, want) in [
        (json!(true), true),
        (json!("false"), false),
        (json!("true"), true),
        (json!(0), false),
    ] {
        assert!(p.apply("mute_sounds", &v));
        assert_eq!(p.mute_sounds, want, "{v}");
    }
    assert!(!p.apply("mute_sounds", &json!("maybe")));
}

#[test]
fn level_values_parse() {
    assert_eq!(Level::parse("everything"), Some(Level::Everything));
    assert_eq!(Level::parse("mentions_dms"), Some(Level::Mentions));
    assert_eq!(Level::parse("nothing"), Some(Level::Nothing));
    assert_eq!(Level::parse(" Everything "), Some(Level::Everything));
    assert_eq!(Level::parse("default"), None);
    assert_eq!(Level::parse(""), None);
    for l in [Level::Everything, Level::Mentions, Level::Nothing] {
        assert_eq!(Level::parse(l.as_str()), Some(l));
    }
    assert_eq!(Level::Mentions.pane_label(), "Mentions and direct messages");
    assert_eq!(Level::Everything.bell_label(), "All new posts");
    assert_eq!(Level::Mentions.bell_label(), "Just mentions");
}

#[test]
fn keywords_from_global_or_highlight_words() {
    let mut p = NotifyPrefs::default();
    assert!(p.apply("highlight_words", &json!("deploy, outage ,,Deploy")));
    assert_eq!(p.keywords, ["deploy", "outage"]);
    // global_keywords wins once present, in either order of arrival.
    let with = json!({ "global": { "global_keywords": "release" } }).to_string();
    p.apply("all_notifications_prefs", &json!(with));
    assert_eq!(p.keywords, ["release"]);
    p.apply("highlight_words", &json!("other"));
    assert_eq!(p.keywords, ["release"]);
    // Without it, highlight_words is used.
    p.apply("all_notifications_prefs", &json!("{\"global\":{}}"));
    assert_eq!(p.keywords, ["other"]);
    assert_eq!(parse_keywords(" a , ,b,A "), ["a", "b"]);
}

#[test]
fn keyword_ranges_whole_words_case_insensitive() {
    let k = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let text = "Release day! The release-notes, prerelease and releases. RELEASE";
    let got: Vec<&str> = keyword_ranges(text, &k(&["release"]))
        .into_iter()
        .map(|r| &text[r])
        .collect();
    assert_eq!(got, ["Release", "release", "RELEASE"]);
    // Phrases, punctuation edges, non-ASCII case and merged overlaps.
    let text = "we ship it Today; ÉTÉ is here, c++ rocks";
    let got: Vec<&str> = keyword_ranges(text, &k(&["Ship it", "ship", "été", "c++", ""]))
        .into_iter()
        .map(|r| &text[r])
        .collect();
    assert_eq!(got, ["ship it", "ÉTÉ", "c++"]);
    assert!(keyword_ranges("anything", &[]).is_empty());
}

#[tokio::test(start_paused = true)]
async fn keyword_spans_in_rows() {
    let s = Shared::with_boot(&[all(json!({ "global": { "global_keywords": "release" } }))]);
    let r = start(s).await;
    r.open("C2").await;
    r.say("C2", "U1", "the *release* and the Release <@U0> release!");
    let v = r.until(|v| !v.messages.is_empty()).await;
    let row = &v.messages[0];
    let hits: Vec<String> = row
        .keyword_hits
        .iter()
        .map(|(i, range)| match &row.spans[*i] {
            Span::Text { text, .. } => text[range.clone()].to_string(),
            other => panic!("hit on {other:?}"),
        })
        .collect();
    assert_eq!(hits, ["release", "Release", "release"]);
    // New keywords rebuild the rows.
    r.pref(
        "all_notifications_prefs",
        json!(json!({ "global": { "global_keywords": "the" } }).to_string()),
    );
    let v = r.until(|v| v.messages[0].keyword_hits.len() == 2).await;
    assert_eq!(v.notify_pane.keywords_text, "the");
}

#[tokio::test(start_paused = true)]
async fn notify_everything_level_notifies_all() {
    let s = Shared::with_boot(&[all(json!({
        "channels": { "C2": { "desktop": "everything" } },
    }))]);
    let r = start(s).await;
    r.say("C2", "U1", "news");
    r.say("C1", "U1", "quiet");
    // A thread reply notifies only as a mention would.
    r.say_in("C2", "U1", "a reply", Some("1700000100.000100"));
    r.say_in("C2", "U1", "reply to <@U0>", Some("1700000100.000100"));
    assert_eq!(r.notified().await, ["Ann: news", "Ann: reply to @Me"]);
    // Everything globally: every channel.
    r.pref("all_notifications_prefs", global("everything").1);
    r.settle().await;
    r.say("C1", "U1", "now loud");
    assert_eq!(r.notified().await, ["Ann: now loud"]);
    let v = r.open("C1").await;
    assert_eq!(v.bell.as_ref().unwrap().level, Level::Everything);
    assert_eq!(v.notify_pane.global, Level::Everything);
}

#[tokio::test(start_paused = true)]
async fn notify_mentions_level_and_keywords() {
    let s = Shared::with_boot(&[all(json!({
        "global": { "global_desktop": "mentions_dms", "global_keywords": "release, ship it" },
    }))]);
    let r = start(s).await;
    r.say("C1", "U1", "plain");
    r.say("C1", "U1", "the Release is out");
    r.say("C1", "U1", "prerelease builds");
    r.say("C1", "U1", "releases page");
    r.say("C1", "U1", "we SHIP IT today");
    r.say("C1", "U1", "<!here> look");
    r.say("D1", "U1", "dm");
    r.say("C1", ME, "my release");
    assert_eq!(
        r.notified().await,
        [
            "Ann: the Release is out",
            "Ann: we SHIP IT today",
            "Ann: @here look",
            "Ann: dm"
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn notify_own_group_mention() {
    let s = Shared::default();
    *s.groups.lock().unwrap() = vec![group("S1", &[ME, "U1"]), group("S2", &["U1"])];
    let r = start(s).await;
    r.say("C1", "U1", "<!subteam^S1|@eng> standup");
    r.say("C1", "U1", "<!subteam^S2|@ops> standup");
    r.say("C1", "U1", "<!subteam^S9> unknown");
    let got = r.notified().await;
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].ends_with("standup"));
    // Membership comes from usergroups.list with its members (D15).
    assert!(r.s.group_calls.lock().unwrap().iter().all(|u| *u));
}

#[tokio::test(start_paused = true)]
async fn notify_nothing_level_silent_including_dms() {
    let s = Shared::with_boot(&[all(json!({
        "global": { "global_desktop": "nothing" },
        "channels": { "C2": { "desktop": "everything" } },
    }))]);
    let r = start(s).await;
    r.say("D1", "U1", "dm");
    r.say("C1", "U1", "<@U0> mention");
    r.say("C1", "U1", "<!channel> all");
    // A channel's own level still applies.
    r.say("C2", "U1", "project news");
    assert_eq!(r.notified().await, ["Ann: project news"]);
    let v = r.until(|v| v.notify_pane.global == Level::Nothing).await;
    assert_eq!(v.notify_pane.global.pane_label(), "Nothing");
}

#[tokio::test(start_paused = true)]
async fn mpdm_uses_mpdm_level() {
    let s = Shared::with_boot(&[all(json!({
        "global": { "global_desktop": "everything", "global_mpdm_desktop": "mentions_dms" },
    }))]);
    let r = start(s).await;
    r.say("G1", "U1", "group chatter");
    r.say("G1", "U1", "<@U0> look");
    r.say("D1", "U1", "dm");
    assert_eq!(r.notified().await, ["Ann: @Me look", "Ann: dm"]);
    r.pref(
        "all_notifications_prefs",
        json!(
            json!({ "global": { "global_desktop": "nothing", "global_mpdm_desktop": "everything" } })
                .to_string()
        ),
    );
    r.settle().await;
    r.say("G1", "U1", "group again");
    r.say("D1", "U1", "dm again");
    assert_eq!(r.notified().await, ["Ann: group again"]);
}

#[tokio::test(start_paused = true)]
async fn notify_sound_follows_mute_sounds() {
    let s = Shared::with_boot(&[("mute_sounds", json!(false))]);
    let r = start(s).await;
    r.say("D1", "U1", "one");
    r.settle().await;
    assert!(r.core.take_notifications()[0].sound);
    r.pref("mute_sounds", json!("true"));
    r.until(|v| v.notify_pane.mute_sounds).await;
    r.say("D1", "U1", "two");
    r.settle().await;
    assert!(!r.core.take_notifications()[0].sound);
    // The toggle writes the user pref.
    r.send(Command::SetMuteSounds(false));
    r.until(|v| !v.notify_pane.mute_sounds).await;
    r.settle().await;
    assert_eq!(r.s.writes(), ["pref mute_sounds false"]);
}

#[tokio::test(start_paused = true)]
async fn temp_mute_expires() {
    let mut p = NotifyPrefs::default();
    p.channels.insert(
        "C1".into(),
        ChannelPrefs {
            temp_mute_until: Some(1_000),
            ..Default::default()
        },
    );
    assert!(p.temp_muted("C1", 999));
    assert!(!p.temp_muted("C1", 1_000));
    assert!(!p.temp_muted("C2", 0));

    let until = now() + 3_600;
    let s = Shared::with_boot(&[all(json!({
        "channels": { "C1": { "temp_mute_expiration_ts": until.to_string() } },
    }))]);
    let r = start(s).await;
    r.say("C1", "U1", "<@U0> muted for now");
    assert!(r.notified().await.is_empty());
    let v = r.open("C1").await;
    let bell = v.bell.clone().unwrap();
    assert!(!bell.muted);
    assert!(
        bell.temp_muted_until_label
            .as_deref()
            .is_some_and(|l| l.starts_with("Muted until")),
        "{bell:?}"
    );
    // Once the end passed, it notifies again and the bell drops the label.
    r.pref(
        "all_notifications_prefs",
        json!(
            json!({ "channels": { "C1": { "temp_mute_expiration_ts": now() - 1 } } }).to_string()
        ),
    );
    let v = r
        .until(|v| {
            v.bell
                .as_ref()
                .is_some_and(|b| b.temp_muted_until_label.is_none())
        })
        .await;
    assert!(v.bell.as_ref().unwrap().temp_muted_until_label.is_none());
    r.send(Command::WindowFocus(false));
    r.say("C1", "U1", "<@U0> back");
    assert_eq!(r.notified().await, ["Ann: @Me back"]);
    // Temporarily muting writes the end.
    r.send(Command::TempMute {
        channel: "C2".into(),
        mute: TempMuteFor::At(until),
    });
    r.settle().await;
    assert_eq!(
        r.s.writes(),
        [format!(
            "notify temp_mute_expiration_ts C2 {until} sync=false"
        )]
    );
    r.say("C2", "U1", "<@U0> shh");
    assert!(r.notified().await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn set_channel_level_writes_desktop_with_sync() {
    let s = Shared::with_boot(&[all(json!({
        "channels": { "C1": { "mobile": "nothing" } },
    }))]);
    let r = start(s).await;
    let v = r.open("C2").await;
    assert_eq!(v.bell.as_ref().unwrap().level, Level::Mentions);
    let calls = r.s.prefs_calls.lock().unwrap().len();
    r.send(Command::SetChannelLevel {
        channel: "C2".into(),
        level: Level::Everything,
    });
    r.until(|v| v.bell.as_ref().unwrap().level == Level::Everything)
        .await;
    r.settle().await;
    // A mobile level of its own stays: the write is not synced (`cannot_sync`).
    r.send(Command::SetChannelLevel {
        channel: "C1".into(),
        level: Level::Everything,
    });
    r.settle().await;
    assert_eq!(
        r.s.writes(),
        [
            "notify desktop C2 everything sync=true",
            "notify desktop C1 everything sync=false"
        ]
    );
    // Each success reads the prefs again (D9).
    assert_eq!(r.s.prefs_calls.lock().unwrap().len(), calls + 2);
    // C2 is open: it notifies once the window lost focus.
    r.send(Command::WindowFocus(false));
    r.say("C2", "U1", "now loud");
    assert_eq!(r.notified().await, ["Ann: now loud"]);
    // The details show the same bell.
    r.send(Command::OpenDetails {
        conversation: "C2".into(),
        tab: DetailsTab::Settings,
    });
    let v = r.until(|v| v.details.is_some()).await;
    assert_eq!(v.details.as_ref().unwrap().notify.level, Level::Everything);
}

#[tokio::test(start_paused = true)]
async fn unmute_with_legacy_muted_channels() {
    let s = Shared::with_boot(&[
        ("muted_channels", json!("C1,C2")),
        all(json!({ "channels": { "C1": { "muted": true } } })),
    ]);
    let r = start(s).await;
    let v = r.open("C1").await;
    assert!(v.bell.as_ref().unwrap().muted);
    r.send(Command::SetMuted {
        channel: "C1".into(),
        muted: false,
    });
    let v = r.until(|v| !v.bell.as_ref().unwrap().muted).await;
    assert!(!v.bell.as_ref().unwrap().muted);
    r.settle().await;
    assert_eq!(
        r.s.writes(),
        ["notify muted C1 false sync=false", "pref muted_channels C2"]
    );
    r.send(Command::WindowFocus(false));
    r.say("C1", "U1", "<@U0> hi");
    assert_eq!(r.notified().await, ["Ann: @Me hi"]);
    // An unmute of a channel only the newer pref lists writes just that.
    r.send(Command::SetMuted {
        channel: "C1".into(),
        muted: true,
    });
    r.settle().await;
    r.send(Command::SetMuted {
        channel: "C1".into(),
        muted: false,
    });
    r.settle().await;
    assert_eq!(r.s.writes().len(), 4);
    assert_eq!(r.s.writes()[3], "notify muted C1 false sync=false");
}

#[tokio::test(start_paused = true)]
async fn refused_level_reverts_optimistic_state() {
    let r = start(Shared::default()).await;
    *r.s.write_error.lock().unwrap() = Some("invalid_prefs");
    r.s.hold.store(true, std::sync::atomic::Ordering::SeqCst);
    r.send(Command::SetGlobalLevel(Level::Everything));
    r.until(|v| v.notify_pane.global == Level::Everything).await;
    r.s.release.notify_one();
    let v = r.until(|v| v.notify_pane.global == Level::Mentions).await;
    assert_eq!(
        v.toast.as_ref().map(|t| t.text.as_str()),
        Some("Couldn't change your notification preferences. Try again.")
    );
    assert_eq!(
        r.s.writes(),
        ["notify global_desktop global everything sync=false"]
    );
    // Keywords revert the same way.
    r.s.hold.store(false, std::sync::atomic::Ordering::SeqCst);
    r.send(Command::SetKeywords {
        text: "release, deploy".into(),
    });
    r.settle().await;
    assert_eq!(r.core.view().notify_pane.keywords_text, "");
    assert_eq!(
        r.s.writes()[1],
        "notify global_keywords global release,deploy sync=false"
    );
}

#[tokio::test(start_paused = true)]
async fn pref_change_reloads_prefs() {
    let r = start(Shared::default()).await;
    r.pref(
        "all_notifications_prefs",
        json!(
            json!({
                "global": { "global_desktop": "everything", "global_keywords": "deploy,outage" },
                "channels": { "C2": { "muted": true } },
            })
            .to_string()
        ),
    );
    let v = r.until(|v| v.notify_pane.global == Level::Everything).await;
    assert_eq!(v.notify_pane.keywords_text, "deploy, outage");
    let row = v
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| r.id == "C2")
        .unwrap();
    assert!(row.muted);
    r.pref("highlight_words", json!("ignored"));
    r.pref("mute_sounds", json!(true));
    let v = r.until(|v| v.notify_pane.mute_sounds).await;
    assert_eq!(v.notify_pane.keywords_text, "deploy, outage");
}

#[tokio::test(start_paused = true)]
async fn prefs_get_replaces_boot_values() {
    let s = Shared::with_boot(&[
        all(json!({ "global": { "global_desktop": "everything", "global_keywords": "boot" } })),
        ("mute_sounds", json!(true)),
    ]);
    *s.prefs.lock().unwrap() = Some(prefs(&[
        all(json!({ "global": { "global_desktop": "nothing", "global_keywords": "fresh" } })),
        ("mute_sounds", json!("false")),
    ]));
    let r = start(s).await;
    let v = r.until(|v| v.notify_pane.keywords_text == "fresh").await;
    assert_eq!(v.notify_pane.global, Level::Nothing);
    assert!(!v.notify_pane.mute_sounds);
    // One read per sync, together with the quick reaction prefs.
    let calls = r.s.prefs_calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].contains("frecency") && calls[0].contains("all_notifications_prefs"));
    // Without an answer, boot's values stand.
    *r.s.prefs.lock().unwrap() = None;
    r.send(Command::Refresh);
    let v = r.until(|v| v.notify_pane.keywords_text == "boot").await;
    assert_eq!(v.notify_pane.global, Level::Everything);
}

#[test]
fn bell_choice_from_level_and_mute() {
    let bell = |level, muted, temp: Option<&str>| ChannelBell {
        level,
        muted,
        temp_muted_until_label: temp.map(String::from),
        ..Default::default()
    };
    let c = |b: ChannelBell| b.choice();
    assert_eq!(
        c(bell(Level::Everything, false, None)),
        BellChoice::AllNewPosts
    );
    assert_eq!(
        c(bell(Level::Mentions, false, None)),
        BellChoice::JustMentions
    );
    assert_eq!(
        c(bell(Level::Nothing, false, None)),
        BellChoice::JustMentions
    );
    assert_eq!(
        c(bell(Level::Everything, true, None)),
        BellChoice::MuteAndHide
    );
    assert_eq!(
        c(bell(Level::Mentions, false, Some("14:30"))),
        BellChoice::MuteAndHide
    );
    assert_eq!(BellChoice::MuteAndHide.label(), "Mute and hide");
    assert_eq!(BellChoice::JustMentions.label(), "Just mentions");
}

#[test]
fn bell_choice_commands_unmute_when_picking_a_level() {
    let muted = ChannelBell {
        muted: true,
        ..Default::default()
    };
    let cmds = BellChoice::AllNewPosts.commands(&muted, "C1");
    assert_eq!(cmds.len(), 2);
    assert!(matches!(&cmds[0], Command::SetMuted { muted: false, .. }));
    assert!(matches!(
        &cmds[1],
        Command::SetChannelLevel {
            level: Level::Everything,
            ..
        }
    ));
    let cmds = BellChoice::JustMentions.commands(&ChannelBell::default(), "C1");
    assert_eq!(cmds.len(), 1);
    let cmds = BellChoice::MuteAndHide.commands(&ChannelBell::default(), "C1");
    assert!(matches!(&cmds[..], [Command::SetMuted { muted: true, .. }]));
}

#[tokio::test(start_paused = true)]
async fn temp_mute_toasts_with_undo_and_bell_offers_rows() {
    let s = Shared::with_boot(&[global("mentions_dms")]);
    let r = start(s).await;
    let v = r.open("C2").await;
    let labels: Vec<_> = v
        .bell
        .clone()
        .unwrap()
        .temp_options
        .into_iter()
        .map(|o| o.label)
        .collect();
    assert_eq!(labels, ["1 hour", "Until tomorrow"]);
    let until = now() + 3600;
    r.send(Command::TempMute {
        channel: "C2".into(),
        mute: TempMuteFor::At(until),
    });
    let v = r.until(|v| v.toast.is_some()).await;
    let toast = v.toast.clone().unwrap();
    assert!(toast.text.ends_with(" muted for 1 hour."), "{}", toast.text);
    assert_eq!(
        toast.undo,
        Some(Command::TempMute {
            channel: "C2".into(),
            mute: TempMuteFor::At(0)
        })
    );
}

#[tokio::test(start_paused = true)]
async fn temp_mute_resolves_end_at_command_time() {
    let s = Shared::with_boot(&[global("mentions_dms")]);
    let r = start(s).await;
    let v = r.open("C2").await;
    let hour = v.bell.clone().unwrap().temp_options[0].kind;
    assert_eq!(hour, TempMuteFor::OneHour);
    // The view stays as published while the clock moves on.
    slack_core::status::advance_test_clock(40 * 60);
    let sent = now() + 40 * 60;
    r.send(Command::TempMute {
        channel: "C2".into(),
        mute: hour,
    });
    r.settle().await;
    let w = r.s.writes();
    let until: i64 = w[0]
        .split_whitespace()
        .nth(3)
        .and_then(|t| t.parse().ok())
        .unwrap_or_else(|| panic!("{w:?}"));
    assert!((until - sent - 3600).abs() < 30, "{until} vs {sent}");
}
