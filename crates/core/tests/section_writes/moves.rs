use super::*;

#[tokio::test(start_paused = true)]
async fn move_to_section_sends_insert_and_remove() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(section_of(&r.core.view(), "C2").as_deref(), Some("LPR"));
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "LST".into(),
    });
    let v = r
        .until(|v| section_of(v, "C2").as_deref() == Some("LST"))
        .await;
    assert!(v.sections[0].rows.iter().any(|r| r.id == "C2" && r.starred));
    r.settle().await;
    assert_eq!(
        r.calls(),
        [Call::Move {
            insert: pairs(&[("LST", &["C2"])]),
            remove: pairs(&[("LPR", &["C2"])]),
        }]
    );
    assert_eq!(r.core.view().toast, None);
    // Moving into the section it is already in sends nothing.
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "LST".into(),
    });
    r.settle().await;
    assert_eq!(r.calls().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn star_moves_into_stars_section() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    // C3 is in no section's list: it shows under Channels.
    assert_eq!(section_of(&r.core.view(), "C3").as_deref(), Some("LCH"));
    r.send(Command::SetStarred {
        channel: "C3".into(),
        starred: true,
    });
    r.until(|v| section_of(v, "C3").as_deref() == Some("LST"))
        .await;
    r.settle().await;
    assert_eq!(
        r.calls(),
        [Call::Move {
            insert: pairs(&[("LST", &["C3"])]),
            remove: pairs(&[("LCH", &["C3"])]),
        }]
    );
}

#[tokio::test(start_paused = true)]
async fn unstar_returns_dm_to_direct_messages() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(section_of(&r.core.view(), "D1").as_deref(), Some("LST"));
    r.send(Command::SetStarred {
        channel: "D1".into(),
        starred: false,
    });
    r.until(|v| section_of(v, "D1").as_deref() == Some("LDM"))
        .await;
    r.settle().await;
    assert_eq!(
        r.calls(),
        [Call::Move {
            insert: pairs(&[("LDM", &["D1"])]),
            remove: pairs(&[("LST", &["D1"])]),
        }]
    );
    // Unstarring what is not starred sends nothing.
    r.send(Command::SetStarred {
        channel: "C3".into(),
        starred: false,
    });
    r.settle().await;
    assert_eq!(r.calls().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn failed_move_rolls_back_and_toasts() {
    let (mut f, gw) = fake();
    f.fail.store(true, Ordering::SeqCst);
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    let r = start(f, gw).await;
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "LST".into(),
    });
    // Optimistic first.
    r.until(|v| section_of(v, "C2").as_deref() == Some("LST"))
        .await;
    gate.add_permits(1);
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(section_of(&v, "C2").as_deref(), Some("LPR"));
    let toast = v.toast.clone().unwrap();
    assert_eq!(toast.text, "Couldn't move #random. Try again.");
    assert_eq!(toast.undo, None);
    assert_eq!(
        v.status,
        Status::Ready,
        "a write failure is no status error"
    );
}

#[tokio::test(start_paused = true)]
async fn create_section_with_channel_moves_it() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.send(Command::CreateSection {
        name: "Later".into(),
        with_channel: Some("C3".into()),
    });
    let v = r
        .until(|v| section_of(v, "C3").as_deref() == Some("LNEW"))
        .await;
    let s = v.sections.iter().find(|s| s.id == "LNEW").unwrap();
    assert_eq!(s.title, "Later");
    assert_eq!(s.kind, SectionKind::Custom);
    assert!(s.can_rename && s.can_delete);
    // After the custom sections; Channels and Direct messages are empty now (hidden).
    assert_eq!(titles(&v), ["Starred", "Projects", "Later"]);
    r.settle().await;
    assert_eq!(
        r.calls(),
        [
            Call::Create("Later".into()),
            Call::Move {
                insert: pairs(&[("LNEW", &["C3"])]),
                remove: pairs(&[("LCH", &["C3"])]),
            }
        ]
    );
    // Slack's echo of the new section changes nothing.
    r.event(Event::SectionUpserted {
        id: "LNEW".into(),
        name: Some("Later".into()),
        emoji: Some(String::new()),
        kind: Some(ApiSectionKind::Standard),
        next_id: Some("LCH".into()),
        last_update: None,
    });
    r.event(Event::SectionChannelsUpserted {
        section: "LNEW".into(),
        channels: vec!["C3".into()],
    });
    r.settle().await;
    let after = r.core.view();
    assert_eq!(after.sections, v.sections);
}
