use super::*;

#[tokio::test(start_paused = true)]
async fn demo_has_starred_and_projects_sections() {
    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, || {});
    tokio::time::sleep(Duration::from_millis(50)).await;
    let v = core.view();
    assert!(v.sections_editable);
    assert_eq!(titles(&v)[..2], ["Starred", "Projects"]);
    let starred = &v.sections[0];
    let kinds: Vec<_> = starred.rows.iter().map(|r| r.kind).collect();
    assert_eq!(
        kinds
            .iter()
            .filter(|k| matches!(k, ChannelKind::Channel | ChannelKind::PrivateChannel))
            .count(),
        2
    );
    assert_eq!(kinds.iter().filter(|k| **k == ChannelKind::Im).count(), 1);
    assert_eq!(v.sections[1].rows.len(), 3);
    assert_eq!(v.sections[1].kind, SectionKind::Custom);
    // Demo writes work in memory.
    core.send(Command::RenameSection {
        id: v.sections[1].id.clone(),
        name: "Work".into(),
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(core.view().sections[1].title, "Work");
    assert_eq!(core.view().toast, None);

    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Second, chrono_tz::UTC, || {});
    tokio::time::sleep(Duration::from_millis(50)).await;
    let v = core.view();
    assert_eq!(titles(&v), ["Starred", "Channels", "Direct messages"]);
    assert_eq!(v.sections[0].rows.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn move_removes_channel_from_every_listing_section() {
    let (mut f, gw) = fake();
    two_listings(&mut f);
    f.fail.store(true, Ordering::SeqCst);
    let fail = f.fail.clone();
    let r = start(f, gw).await;
    assert_eq!(section_of(&r.core.view(), "C2").as_deref(), Some("LPR"));
    // A refused move puts both listings back.
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "LLA".into(),
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(section_of(&v, "C2").as_deref(), Some("LPR"));
    fail.store(false, Ordering::SeqCst);
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "LLA".into(),
    });
    r.until(|v| section_of(v, "C2").as_deref() == Some("LLA"))
        .await;
    r.settle().await;
    let both = Call::Move {
        insert: pairs(&[("LLA", &["C2"])]),
        remove: pairs(&[("LPR", &["C2"]), ("LTM", &["C2"])]),
    };
    assert_eq!(r.calls(), [both.clone(), both]);
}

#[tokio::test(start_paused = true)]
async fn star_removes_channel_from_every_listing_section() {
    let (mut f, gw) = fake();
    two_listings(&mut f);
    let r = start(f, gw).await;
    r.send(Command::SetStarred {
        channel: "C2".into(),
        starred: true,
    });
    r.until(|v| section_of(v, "C2").as_deref() == Some("LST"))
        .await;
    r.settle().await;
    assert_eq!(
        r.calls(),
        [Call::Move {
            insert: pairs(&[("LST", &["C2"])]),
            remove: pairs(&[("LPR", &["C2"]), ("LTM", &["C2"])]),
        }]
    );
}

#[tokio::test(start_paused = true)]
async fn move_to_shown_section_removes_other_listing() {
    let (mut f, gw) = fake();
    two_listings(&mut f);
    let r = start(f, gw).await;
    // C2 shows in Projects, Team lists it too.
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "LPR".into(),
    });
    r.settle().await;
    assert_eq!(
        r.calls(),
        [Call::Move {
            insert: pairs(&[("LPR", &["C2"])]),
            remove: pairs(&[("LTM", &["C2"])]),
        }]
    );
    assert_eq!(section_of(&r.core.view(), "C2").as_deref(), Some("LPR"));
    // Listed only there now: a second move sends nothing.
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "LPR".into(),
    });
    r.settle().await;
    assert_eq!(r.calls().len(), 1);
}
