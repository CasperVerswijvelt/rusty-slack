use super::*;
use crate::custom_emoji::CustomEmoji;
use crate::display::{Display, NameForm};
use crate::model::Users;
use slack_store::UserRecord;

fn user(id: &str, name: &str) -> UserRecord {
    UserRecord {
        id: id.into(),
        name: name.into(),
        real_name: name.into(),
        display_name: name.into(),
        avatar_url: None,
        is_bot: false,
        deleted: false,
        ..Default::default()
    }
}

fn conv(id: &str, name: &str, kind: ConversationKind) -> ConversationRecord {
    ConversationRecord {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: false,
        unread: false,
        mentions: 0,
        latest_ts: None,
        dm_peer: (kind == ConversationKind::Im).then(|| "U1".into()),
        mpim_members: Vec::new(),
        last_read: None,
    }
}

fn msg(channel: &str, user: &str, text: &str) -> MessageRecord {
    MessageRecord {
        root: None,
        channel: channel.into(),
        ts: "10.000100".into(),
        user: Some(user.into()),
        text: text.into(),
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
        reactions: Vec::new(),
        files: Vec::new(),
        files_deleted: false,
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
    }
}

/// Runs `should_notify` for `msg` in `conv`, you being U0.
fn run(
    conv: &ConversationRecord,
    msg: &MessageRecord,
    focused: bool,
    open: Option<&str>,
) -> Option<Notification> {
    run_with(conv, msg, focused, open, &NotifyPrefs::default())
}

fn run_with(
    conv: &ConversationRecord,
    msg: &MessageRecord,
    focused: bool,
    open: Option<&str>,
    prefs: &NotifyPrefs,
) -> Option<Notification> {
    run_held(conv, msg, focused, open, prefs, (false, false))
}

/// As [`run_with`] with Do Not Disturb and whether the author is a VIP to break it.
fn run_held(
    conv: &ConversationRecord,
    msg: &MessageRecord,
    focused: bool,
    open: Option<&str>,
    prefs: &NotifyPrefs,
    (dnd, vip): (bool, bool),
) -> Option<Notification> {
    let mut users = Users::default();
    users.insert("U1".into(), user("U1", "Ann"));
    users.insert("U2".into(), user("U2", "Bob"));
    let emoji = CustomEmoji::default();
    let convs = [conv.clone()];
    let names = Names::new(&users, &convs, &[], &emoji, None, Default::default());
    should_notify(
        msg,
        &NotifyCtx {
            me: "U0",
            team_id: "T1",
            focused,
            open,
            open_thread: None,
            local: &NotifyChoices::default(),
            conv,
            muted: false,
            names: &names,
            prefs,
            groups: &[],
            now: 0,
            dnd,
            vip,
            from_vip: false,
            followed: None,
        },
    )
}

#[test]
fn a_me_message_notifies_as_what_its_sender_does() {
    let dm = conv("D1", "", ConversationKind::Im);
    let mut m = msg("D1", "U1", "waves");
    m.subtype = Some("me_message".into());
    let n = run(&dm, &m, false, None).unwrap();
    assert_eq!(n.body, "Ann waves");
}

#[test]
fn notify_dm_yes_own_no() {
    let dm = conv("D1", "", ConversationKind::Im);
    let n = run(&dm, &msg("D1", "U1", "hi"), true, None).unwrap();
    assert_eq!((n.title.as_str(), n.body.as_str()), ("Ann", "Ann: hi"));
    assert_eq!(n.sound, Sound::System, "the system's sound by default");
    assert_eq!((n.channel.as_str(), n.thread_ts), ("D1", None));
    assert!(run(&dm, &msg("D1", "U0", "mine"), true, None).is_none());
    let mut group = conv("G1", "mpdm-ann--bob-1", ConversationKind::Mpim);
    group.mpim_members = vec!["U1".into(), "U2".into()];
    let n = run(&group, &msg("G1", "U2", "yo"), true, None).unwrap();
    assert_eq!(n.title, "Ann, Bob");
    // A thread reply carries its root.
    let mut r = msg("D1", "U1", "re");
    r.thread_ts = Some("5.000100".into());
    assert_eq!(
        run(&dm, &r, true, None).unwrap().thread_ts.as_deref(),
        Some("5.000100")
    );
}

#[test]
fn a_notification_calls_people_by_the_picked_name() {
    let mut users = Users::default();
    let mut ann = user("U1", "ann");
    ann.real_name = "Ann Archer".into();
    users.insert("U1".into(), ann);
    let emoji = CustomEmoji::default();
    let convs = [conv("D1", "", ConversationKind::Im)];
    let full = Display {
        names: NameForm::Full,
        ..Display::default()
    };
    for (display, title) in [(Display::default(), "ann"), (full, "Ann Archer")] {
        let names = Names::new(&users, &convs, &[], &emoji, None, display);
        let n = should_notify(
            &msg("D1", "U1", "hi"),
            &NotifyCtx {
                me: "U0",
                team_id: "T1",
                focused: false,
                open: None,
                open_thread: None,
                local: &NotifyChoices::default(),
                conv: &convs[0],
                muted: false,
                names: &names,
                prefs: &NotifyPrefs::default(),
                groups: &[],
                now: 0,
                dnd: false,
                vip: false,
                from_vip: false,
                followed: None,
            },
        )
        .unwrap();
        assert_eq!((n.title.as_str(), n.body), (title, format!("{title}: hi")));
    }
}

#[test]
fn notify_channel_mention_only() {
    let c = conv("C1", "general", ConversationKind::Channel);
    assert!(run(&c, &msg("C1", "U1", "plain"), true, None).is_none());
    assert!(run(&c, &msg("C1", "U1", "hey <@U2>"), true, None).is_none());
    for t in [
        "hey <@U0>",
        "<!channel> all",
        "<!here>",
        "<!everyone|everyone> x",
    ] {
        let n = run(&c, &msg("C1", "U1", t), true, None).unwrap();
        assert_eq!(n.title, "#general", "{t}");
    }
}

#[test]
fn channel_nothing_level_notifies_mentions() {
    let c = conv("C1", "general", ConversationKind::Channel);
    let mut prefs = NotifyPrefs::default();
    prefs.channels.insert(
        "C1".into(),
        crate::notify_prefs::ChannelPrefs {
            desktop: Some(Level::Nothing),
            ..Default::default()
        },
    );
    assert!(run_with(&c, &msg("C1", "U1", "plain"), true, None, &prefs).is_none());
    assert!(run_with(&c, &msg("C1", "U1", "hey <@U0>"), true, None, &prefs).is_some());
    // The global Nothing stays silent.
    let mut global = NotifyPrefs::default();
    global.global = Level::Nothing;
    assert!(run_with(&c, &msg("C1", "U1", "hey <@U0>"), true, None, &global).is_none());
}

#[test]
fn notification_subtitle_names_workspace_when_several() {
    let dm = conv("D1", "", ConversationKind::Im);
    let n = run(&dm, &msg("D1", "U1", "hi"), true, None).unwrap();
    assert_eq!(n.subtitle, None);
    assert_eq!(n.clone().named_for("Acme", 1).subtitle, None);
    assert_eq!(
        n.clone().named_for("Acme", 2).subtitle.as_deref(),
        Some("Acme")
    );
    assert_eq!(n.clone().named_for("", 2).subtitle, None);
    assert_eq!(n.shown_body(), n.body);
    assert_eq!(
        n.clone().named_for("Acme", 2).shown_body(),
        format!("Acme: {}", n.body)
    );
}

#[test]
fn notify_open_focused_conversation_no() {
    let dm = conv("D1", "", ConversationKind::Im);
    let m = msg("D1", "U1", "hi");
    assert!(run(&dm, &m, true, Some("D1")).is_none());
    assert!(run(&dm, &m, false, Some("D1")).is_some());
    assert!(run(&dm, &m, true, Some("C1")).is_some());
}

#[test]
fn a_join_or_leave_line_never_notifies() {
    let c = conv("C1", "general", ConversationKind::Channel);
    let mut all = NotifyPrefs::default();
    all.global = Level::Everything;
    for subtype in ["channel_join", "group_join", "channel_leave", "group_leave"] {
        let mut m = msg("C1", "U1", "<@U1> came or went");
        m.subtype = Some(subtype.into());
        assert!(run_with(&c, &m, false, None, &all).is_none(), "{subtype}");
    }
    assert!(run_with(&c, &msg("C1", "U1", "hi"), false, None, &all).is_some());
}

#[test]
fn a_vip_lifts_only_the_pause() {
    let dm = conv("D1", "", ConversationKind::Im);
    let mut group = conv("G1", "mpdm-ann--bob-1", ConversationKind::Mpim);
    group.mpim_members = vec!["U1".into(), "U2".into()];
    let c = conv("C1", "general", ConversationKind::Channel);
    let mut prefs = NotifyPrefs::default();
    prefs.set_keywords(vec!["release".into()]);
    let held = |conv: &ConversationRecord, text: &str, vip, prefs: &NotifyPrefs| {
        let m = msg(&conv.id, "U1", text);
        run_held(conv, &m, false, None, prefs, (true, vip)).is_some()
    };
    for (conv, text) in [(&dm, "hi"), (&group, "hi"), (&c, "<@U0>"), (&c, "<!here>")] {
        assert!(held(conv, text, true, &prefs), "{text}");
        assert!(!held(conv, text, false, &prefs), "{text}");
    }
    // A keyword or the Everything level alone does not break through.
    assert!(!held(&c, "the release", true, &prefs));
    let mut all = NotifyPrefs::default();
    all.global = Level::Everything;
    assert!(!held(&c, "plain", true, &all));
    assert!(held(&c, "<@U0>", true, &all));
    let mut silent = NotifyPrefs::default();
    silent.global = Level::Nothing;
    assert!(!held(&dm, "hi", true, &silent));
    assert!(!held(&group, "hi", true, &silent));
}

/// What [`should_ask`] changes from a plain unfocused window.
#[derive(Default)]
struct Ask<'a> {
    local: NotifyChoices,
    prefs: NotifyPrefs,
    followed: Option<bool>,
    open_thread: Option<(&'a str, &'a str)>,
    focused: bool,
    open: Option<&'a str>,
    muted: bool,
    dnd: bool,
    from_vip: bool,
}

fn should_ask(conv: &ConversationRecord, msg: &MessageRecord, a: &Ask) -> Option<Notification> {
    let mut users = Users::default();
    users.insert("U1".into(), user("U1", "Ann"));
    let emoji = CustomEmoji::default();
    let convs = [conv.clone()];
    let names = Names::new(&users, &convs, &[], &emoji, None, Default::default());
    let ctx = NotifyCtx {
        me: "U0",
        team_id: "T1",
        focused: a.focused,
        open: a.open,
        open_thread: a.open_thread,
        local: &a.local,
        conv,
        muted: a.muted,
        names: &names,
        prefs: &a.prefs,
        groups: &[],
        now: 0,
        dnd: a.dnd,
        vip: false,
        from_vip: a.from_vip,
        followed: a.followed,
    };
    should_notify(msg, &ctx)
}

fn reply(channel: &str, text: &str) -> MessageRecord {
    let mut r = msg(channel, "U1", text);
    r.thread_ts = Some("5.000100".into());
    r
}

#[test]
fn a_follow_notifies_only_with_both_thread_switches_on() {
    let c = conv("C1", "general", ConversationKind::Channel);
    let dm = conv("D1", "", ConversationKind::Im);
    for (local, slack) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut a = Ask {
            followed: Some(true),
            ..Ask::default()
        };
        a.local.thread_replies = local;
        a.prefs.followed_threads = slack;
        let plain = should_ask(&c, &reply("C1", "plain"), &a);
        assert_eq!(plain.is_some(), local && slack, "{local} {slack}");
        let named = should_ask(&c, &reply("C1", "<@U0>"), &a);
        assert!(named.is_some(), "named: {local} {slack}");
        assert!(should_ask(&dm, &reply("D1", "plain"), &a).is_some());
    }
}

#[test]
fn hidden_text_says_only_who_wrote_and_where() {
    let c = conv("C1", "general", ConversationKind::Channel);
    let dm = conv("D1", "", ConversationKind::Im);
    let mut group = conv("G1", "mpdm-ann--bob-1", ConversationKind::Mpim);
    group.mpim_members = vec!["U1".into()];
    let mut a = Ask {
        followed: Some(true),
        ..Ask::default()
    };
    a.local.show_text = false;
    let cases = [
        (&c, msg("C1", "U1", "<@U0> secret"), "New message from Ann"),
        (&c, reply("C1", "secret"), "New reply from Ann"),
        (&dm, msg("D1", "U1", "secret"), "New message"),
        (&dm, reply("D1", "secret"), "New reply"),
        (&group, msg("G1", "U1", "secret"), "New message from Ann"),
        (&group, reply("G1", "secret"), "New reply from Ann"),
    ];
    for (conv, m, body) in cases {
        let n = should_ask(conv, &m, &a).unwrap().named_for("Acme", 2);
        assert_eq!(n.body, body);
        assert_eq!(n.shown_body(), format!("Acme: {body}"));
        assert!(!format!("{n:?}").contains("secret"), "{n:?}");
    }
}

#[test]
fn each_kind_takes_its_own_sound_and_mute_takes_all() {
    let c = conv("C1", "general", ConversationKind::Channel);
    let dm = conv("D1", "", ConversationKind::Im);
    let mut group = conv("G1", "mpdm-ann--bob-1", ConversationKind::Mpim);
    group.mpim_members = vec!["U1".into()];
    let mut a = Ask {
        followed: Some(true),
        ..Ask::default()
    };
    a.local.sounds = crate::notify_sound::SoundChoices {
        direct: Sound::Ping,
        mention: Sound::Chime,
        other: Sound::Knock,
        vip: None,
    };
    a.prefs.set_keywords(vec!["release".into()]);
    let direct = (NotifyKind::Direct, Sound::Ping);
    let mention = (NotifyKind::Mention, Sound::Chime);
    let other = (NotifyKind::Other, Sound::Knock);
    let cases = [
        (&dm, msg("D1", "U1", "hi"), direct),
        (&dm, msg("D1", "U1", "<@U0>"), direct),
        (&group, msg("G1", "U1", "<!here>"), direct),
        (&c, msg("C1", "U1", "<@U0>"), mention),
        (&c, msg("C1", "U1", "<!channel>"), mention),
        (&c, msg("C1", "U1", "the release"), mention),
        (&c, reply("C1", "plain"), other),
    ];
    let mut all = Vec::new();
    for (conv, m, want) in &cases {
        let n = should_ask(conv, m, &a).unwrap();
        assert_eq!((n.kind, n.sound), *want, "{}", m.text);
        all.push(n);
    }
    // Posted together: one sound, that of the direct message.
    all.reverse();
    assert_eq!(batch_sounds(&mut all.clone()), Some(Sound::Ping));
    assert_eq!(batch_sounds(&mut all[..1].to_vec()), Some(Sound::Knock));
    a.prefs.mute_sounds = true;
    for (conv, m, _) in &cases {
        let n = should_ask(conv, m, &a).unwrap();
        assert_eq!(n.sound, Sound::None);
        assert_eq!(batch_sounds(&mut [n]), None);
    }
}

#[test]
fn a_vips_sound_takes_over_every_kind_but_no_silence() {
    let c = conv("C1", "general", ConversationKind::Channel);
    let dm = conv("D1", "", ConversationKind::Im);
    let mut a = Ask {
        followed: Some(true),
        from_vip: true,
        ..Ask::default()
    };
    a.local.sounds.direct = Sound::Ping;
    a.local.sounds.other = Sound::Knock;
    let cases = [
        (&dm, msg("D1", "U1", "hi"), Sound::Ping),
        (&c, msg("C1", "U1", "<@U0>"), Sound::System),
        (&c, reply("C1", "plain"), Sound::Knock),
    ];
    let sound = |a: &Ask, conv, m| should_ask(conv, m, a).map(|n| n.sound);
    // "Same as other messages": the kind's own.
    for (conv, m, own) in &cases {
        assert_eq!(sound(&a, conv, m), Some(*own), "{}", m.text);
    }
    for vip in [Sound::Chime, Sound::None] {
        a.local.sounds.vip = Some(vip);
        for (conv, m, own) in &cases {
            assert_eq!(sound(&a, conv, m), Some(vip), "{}", m.text);
            a.from_vip = false;
            assert_eq!(sound(&a, conv, m), Some(*own), "not a VIP");
            a.from_vip = true;
        }
    }
    a.local.sounds.vip = Some(Sound::Chime);
    // The batch still picks by kind: the direct message's, here not a VIP's.
    a.from_vip = false;
    let direct = should_ask(&dm, &msg("D1", "U1", "hi"), &a).unwrap();
    a.from_vip = true;
    let other = should_ask(&c, &reply("C1", "plain"), &a).unwrap();
    assert_eq!(batch_sounds(&mut [other, direct]), Some(Sound::Ping));
    // The conversation on screen: nothing without its switch, the VIP sound with it.
    a.focused = true;
    a.open = Some("D1");
    let hi = msg("D1", "U1", "hi");
    assert_eq!(sound(&a, &dm, &hi), None);
    a.local.focused_sound = true;
    assert_eq!(sound(&a, &dm, &hi), Some(Sound::Chime));
    a.prefs.mute_sounds = true;
    assert_eq!(sound(&a, &dm, &hi), None);
    a.focused = false;
    assert_eq!(sound(&a, &dm, &hi), Some(Sound::None));
}

#[test]
fn a_reply_in_the_thread_on_screen_is_quiet() {
    let dm = conv("D1", "", ConversationKind::Im);
    let mut a = Ask {
        focused: true,
        open_thread: Some(("D1", "5.000100")),
        ..Ask::default()
    };
    assert!(should_ask(&dm, &reply("D1", "re"), &a).is_none());
    // Its conversation's other messages and other threads still notify.
    assert!(should_ask(&dm, &msg("D1", "U1", "hi"), &a).is_some());
    for other in [("D1", "6.000100"), ("D2", "5.000100")] {
        a.open_thread = Some(other);
        assert!(
            should_ask(&dm, &reply("D1", "re"), &a).is_some(),
            "{other:?}"
        );
    }
    a.open_thread = Some(("D1", "5.000100"));
    a.focused = false;
    assert!(should_ask(&dm, &reply("D1", "re"), &a).is_some());
}

/// Looking at `channel`, with its sound wanted.
fn on_screen(channel: &str) -> Ask<'_> {
    let mut a = Ask {
        focused: true,
        open: Some(channel),
        ..Ask::default()
    };
    a.local.focused_sound = true;
    a
}

#[test]
fn the_conversation_on_screen_sounds_only_when_wanted() {
    let dm = conv("D1", "", ConversationKind::Im);
    let hi = msg("D1", "U1", "hi");
    let mut a = on_screen("D1");
    a.local.sounds.direct = Sound::Chime;
    let n = should_ask(&dm, &hi, &a).unwrap();
    assert_eq!((n.quiet, n.sound), (true, Sound::Chime));
    a.local.focused_sound = false;
    assert_eq!(should_ask(&dm, &hi, &a), None);
    // Away from the window it is an ordinary notification.
    a.local.focused_sound = true;
    a.focused = false;
    let n = should_ask(&dm, &hi, &a).unwrap();
    assert_eq!((n.quiet, n.sound), (false, Sound::Chime));
}

#[test]
fn with_no_banner_the_system_sound_is_our_ping_and_no_sound_is_nothing() {
    let dm = conv("D1", "", ConversationKind::Im);
    let hi = msg("D1", "U1", "hi");
    let mut a = on_screen("D1");
    assert_eq!(should_ask(&dm, &hi, &a).unwrap().sound, Sound::Ping);
    a.local.sounds.direct = Sound::None;
    assert_eq!(should_ask(&dm, &hi, &a), None);
}

#[test]
fn what_would_not_notify_makes_no_sound_on_screen() {
    let dm = conv("D1", "", ConversationKind::Im);
    let c = conv("C1", "general", ConversationKind::Channel);
    let hi = msg("D1", "U1", "hi");
    let silent = |change: &dyn Fn(&mut Ask)| {
        let mut a = on_screen("D1");
        change(&mut a);
        should_ask(&dm, &hi, &a)
    };
    assert_eq!(silent(&|a| a.muted = true), None, "muted");
    assert_eq!(silent(&|a| a.dnd = true), None, "paused or off schedule");
    assert_eq!(silent(&|a| a.prefs.mute_sounds = true), None, "all muted");
    assert_eq!(
        should_ask(&dm, &msg("D1", "U0", "me"), &on_screen("D1")),
        None
    );
    // A channel at mentions: only a message naming you.
    let mut a = on_screen("C1");
    a.prefs.global = Level::Mentions;
    assert_eq!(should_ask(&c, &msg("C1", "U1", "plain"), &a), None);
    let n = should_ask(&c, &msg("C1", "U1", "<@U0>"), &a).unwrap();
    assert!(n.quiet);
}

#[test]
fn a_reply_in_the_thread_on_screen_sounds_when_wanted() {
    let dm = conv("D1", "", ConversationKind::Im);
    let mut a = on_screen("D2");
    a.open_thread = Some(("D1", "5.000100"));
    assert!(should_ask(&dm, &reply("D1", "re"), &a).unwrap().quiet);
    a.local.focused_sound = false;
    assert_eq!(should_ask(&dm, &reply("D1", "re"), &a), None);
}

#[test]
fn the_taskbar_flashes_for_a_posted_note_while_away_and_wanted() {
    for choice in [false, true] {
        for posted in [false, true] {
            for focused in [false, true] {
                let want = choice && posted && !focused;
                let got = flash(choice, posted, focused);
                assert_eq!(got, want, "{choice} {posted} {focused}");
            }
        }
    }
}

#[test]
fn the_flash_switch_is_listed_on_windows_only() {
    assert_eq!(flash_switch(false), None);
    assert!(flash_switch(true).is_some());
}

#[test]
fn notify_body_plain_text_truncated() {
    let dm = conv("D1", "", ConversationKind::Im);
    let m = msg(
        "D1",
        "U1",
        "*bold* _it_ `code` <@U2> in <https://x.io|the site> :wave:\nnext",
    );
    let n = run(&dm, &m, true, None).unwrap();
    assert_eq!(n.body, "Ann: bold it code @Bob in the site 👋 next");
    let long = msg("D1", "U1", &"word ".repeat(60));
    let n = run(&dm, &long, true, None).unwrap();
    assert_eq!(n.body.chars().count(), 150);
    assert!(n.body.ends_with('…'));
}
