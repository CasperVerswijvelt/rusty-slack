//! A start after a cache version change: the user's choices are there, and what Slack knows
//! is Slack's again.

use crate::realtime_support::*;

#[tokio::test(start_paused = true)]
async fn choices_survive_a_version_change_and_slacks_values_are_read_again() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let store = || Store::open(&path).unwrap();
    let vips = |f: &Fake| {
        let mut boot = f.boot.lock().unwrap();
        boot.notify_prefs.insert("vip_users".into(), "U9".into());
    };
    let activity = Command::OpenView(ViewKind::Activity(ActivityFilter::All));
    {
        let (f, gw) = fake();
        vips(&f);
        {
            let mut boot = f.boot.lock().unwrap();
            boot.sidebar_behavior = Some("hide_read_channels".into());
            boot.channel_sort = Some("recent".into());
        }
        let r = start_on(store(), f, gw).await;
        assert_eq!(r.core.view().show, Show::Unreads, "Slack's");
        r.open("C2", 0).await;
        r.open("C1", 2).await;
        for cmd in [
            Command::SetSectionShow {
                section: "channels".into(),
                show: Some(Show::Mentions),
            },
            Command::SetHideMuted { hide: true },
            Command::SetCollapsed {
                section: "direct_messages".into(),
                collapsed: true,
            },
            Command::SetSideChoice(SideChoice::DmsUnreads(true)),
            Command::SetSideChoice(SideChoice::ActivityUnreads(true)),
            Command::SetSideChoice(SideChoice::ActivityKind {
                kind: ActivityKind::Reaction,
                on: false,
            }),
            Command::Vip(VipCommand::SetAlwaysNotify(false)),
            Command::CloseConversation {
                channel: "D1".into(),
            },
        ] {
            r.send(cmd);
        }
        r.settle().await;
    }
    let c = rusqlite::Connection::open(&path).unwrap();
    c.pragma_update(None, "user_version", 9999).unwrap();
    drop(c);

    let (f, gw) = fake();
    vips(&f);
    f.boot.lock().unwrap().channel_sort = Some("default".into());
    list_open(&f.boot, "D1", false);
    // D1 has the unread message it was closed with.
    *f.counts.lock().unwrap() = counts(&[
        ("C1", false, 0, B, B),
        ("C2", false, 0, B, B),
        ("D1", true, 1, B, A),
        ("G1", false, 0, B, B),
    ]);
    let r = start_on(store(), f, gw).await;
    r.settle().await;
    let v = r.core.view();
    let section = |id: &str| v.sections.iter().find(|s| s.id == id).unwrap();
    assert_eq!(section("channels").show, Some(Show::Mentions));
    assert!(v.hide_muted);
    assert!(section("direct_messages").collapsed);
    assert_eq!(v.recents[..2], ["C1", "C2"]);
    assert!(!v.vip.always_notify);
    let rows = &section("direct_messages").rows;
    let dms: Vec<_> = rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(dms, ["G1"], "D1 stays closed");
    // Slack's values are not the ones from before, and its people are known again.
    assert_eq!((v.show, v.sort), (Show::All, Sort::Alphabetical));
    assert_eq!(v.vip.rows.len(), 1);
    assert_ne!(v.vip.rows[0].name, "U9", "the VIP has a name");

    r.send(Command::OpenView(ViewKind::Dms));
    r.settle().await;
    let v = r.core.view();
    assert!(v.side.as_ref().unwrap().dm_list().unwrap().unreads);
    r.send(activity);
    r.settle().await;
    let v = r.core.view();
    let a = v.side.as_ref().unwrap().activity().unwrap();
    assert!(a.unreads && !a.kinds.has(ActivityKind::Reaction));
}
