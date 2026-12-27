use super::*;

#[tokio::test(start_paused = true)]
async fn move_to_section_sends_insert_and_remove() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(section_of(&r.core.view(), "C2").as_deref(), Some("LPR"));
    r.send(Command::MoveToSection {
        channels: vec!["C2".into()],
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
        channels: vec!["C2".into()],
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
        channels: vec!["C3".into()],
        starred: true,
    });
    r.until(|v| section_of(v, "C3").as_deref() == Some("LST"))
        .await;
    r.settle().await;
    assert_eq!(r.calls(), [Call::Star("C3".into(), true)]);
}

#[tokio::test(start_paused = true)]
async fn unstar_returns_dm_to_direct_messages() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(section_of(&r.core.view(), "D1").as_deref(), Some("LST"));
    r.send(Command::SetStarred {
        channels: vec!["D1".into()],
        starred: false,
    });
    r.until(|v| section_of(v, "D1").as_deref() == Some("LDM"))
        .await;
    r.settle().await;
    assert_eq!(r.calls(), [Call::Star("D1".into(), false)]);
    // Unstarring what is not starred sends nothing.
    r.send(Command::SetStarred {
        channels: vec!["C3".into()],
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
        channels: vec!["C2".into()],
        section: "LST".into(),
    });
    // Optimistic first.
    r.until(|v| section_of(v, "C2").as_deref() == Some("LST"))
        .await;
    gate.add_permits(1);
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(section_of(&v, "C2").as_deref(), Some("LPR"));
    let toast = v.toast.clone().unwrap();
    assert_eq!(
        toast.text,
        "Couldn't move #random. Slack had a problem. Please try again."
    );
    assert_eq!(toast.undo, None);
    assert_eq!(
        v.status,
        Status::Ready,
        "a write failure is no status error"
    );
}

#[tokio::test(start_paused = true)]
async fn stars_list_replaces_the_stars_section() {
    let (mut f, gw) = fake();
    // Two pages. C1 and D1 are cached stars that were unstarred elsewhere; GONE is unknown.
    f.star_list = Some(vec!["C3".into(), "C2".into(), "GONE".into()]);
    let r = start(f, gw).await;
    let v = r
        .until(|v| section_of(v, "C3").as_deref() == Some("LST"))
        .await;
    assert_eq!(section_of(&v, "C2").as_deref(), Some("LST"));
    assert_eq!(section_of(&v, "C1").as_deref(), Some("LCH"));
    assert_eq!(section_of(&v, "D1").as_deref(), Some("LDM"));
    assert!(r.calls().is_empty());
}

#[tokio::test(start_paused = true)]
async fn failed_stars_list_keeps_the_stars_and_asks_no_one_else() {
    for page in [1, 2] {
        let (mut f, gw) = fake();
        f.star_list = Some(vec!["C3".into(), "C2".into()]);
        f.star_list_fails_at = Some(page);
        let info = f.info_calls.clone();
        let r = start(f, gw).await;
        r.settle().await;
        let v = r.core.view();
        assert_eq!(section_of(&v, "C1").as_deref(), Some("LST"));
        assert_eq!(section_of(&v, "D1").as_deref(), Some("LST"));
        assert_eq!(section_of(&v, "C3").as_deref(), Some("LCH"));
        assert_eq!(info.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn endless_stars_list_stops_at_the_cap_and_keeps_the_stars() {
    let (mut f, gw) = fake();
    f.star_list = Some(vec![]);
    f.star_list_endless = true;
    let reads = f.list_reads.clone();
    let r = start(f, gw).await;
    r.settle().await;
    assert_eq!(reads.load(Ordering::SeqCst), 50);
    let v = r.core.view();
    assert_eq!(section_of(&v, "C1").as_deref(), Some("LST"));
    assert_eq!(section_of(&v, "D1").as_deref(), Some("LST"));
    assert_eq!(section_of(&v, "C3").as_deref(), Some("LCH"));
}

#[tokio::test(start_paused = true)]
async fn stars_list_read_during_a_star_write_is_dropped() {
    let (mut f, gw) = fake();
    // The server still has D1 starred: the unstar below has not reached it.
    f.star_list = Some(vec!["C1".into(), "D1".into()]);
    let list_gate = Arc::new(Semaphore::new(0));
    let write_gate = Arc::new(Semaphore::new(0));
    f.list_gate = Some(list_gate.clone());
    f.gate = Some(write_gate.clone());
    let r = start(f, gw).await;
    r.send(Command::SetStarred {
        channels: vec!["D1".into()],
        starred: false,
    });
    r.until(|v| section_of(v, "D1").as_deref() == Some("LDM"))
        .await;
    // The list arrives while the unstar is on its way: it must not undo it.
    list_gate.add_permits(4);
    r.settle().await;
    assert_eq!(section_of(&r.core.view(), "D1").as_deref(), Some("LDM"));
    write_gate.add_permits(2);
    r.settle().await;
    assert_eq!(section_of(&r.core.view(), "D1").as_deref(), Some("LDM"));
}

#[tokio::test(start_paused = true)]
async fn unstarring_a_bot_dm_returns_it_to_apps() {
    let (mut f, gw) = fake();
    f.bot_dm = true;
    f.sections = vec![
        api_sec("LST", "", ApiSectionKind::Stars, Some("LCH"), &["D9"]),
        api_sec("LCH", "", ApiSectionKind::Channels, Some("LDM"), &[]),
        api_sec("LDM", "", ApiSectionKind::DirectMessages, Some("LAP"), &[]),
        api_sec(
            "LAP",
            "",
            ApiSectionKind::Other("recent_apps".into()),
            None,
            &[],
        ),
    ];
    let r = start(f, gw).await;
    assert_eq!(section_of(&r.core.view(), "D9").as_deref(), Some("LST"));
    r.send(Command::SetStarred {
        channels: vec!["D9".into()],
        starred: false,
    });
    r.until(|v| section_of(v, "D9").as_deref() == Some("LAP"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn failed_star_reverts_and_toasts() {
    let (mut f, gw) = fake();
    f.fail.store(true, Ordering::SeqCst);
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    let r = start(f, gw).await;
    r.send(Command::SetStarred {
        channels: vec!["C3".into()],
        starred: true,
    });
    r.until(|v| section_of(v, "C3").as_deref() == Some("LST"))
        .await;
    gate.add_permits(1);
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(section_of(&v, "C3").as_deref(), Some("LCH"));
}

#[tokio::test(start_paused = true)]
async fn create_section_with_channel_moves_it() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.send(Command::CreateSection {
        name: "Later".into(),
        emoji: String::new(),
        channels: vec!["C3".into()],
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
            Call::Create("Later".into(), String::new()),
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

/// Slack made the section without naming it: only one that was not there before is it.
#[tokio::test(start_paused = true)]
async fn a_section_without_an_id_is_looked_up_among_the_new_ones() {
    for listed in [true, false] {
        let (mut f, gw) = fake();
        f.unnamed = true;
        let later = f.later_sections.clone();
        let mut now = f.sections.clone();
        let r = start(f, gw).await;
        // "Projects" (LPR) was there already.
        if listed {
            let new = api_sec("LTWO", "Projects", ApiSectionKind::Standard, None, &[]);
            now.insert(2, new);
        }
        *later.lock().unwrap() = Some(now);
        r.send(Command::CreateSection {
            name: "Projects".into(),
            emoji: String::new(),
            channels: vec!["C3".into()],
        });
        r.settle().await;
        let v = r.core.view();
        assert!(v.toast.is_none(), "it is made: {:?}", v.toast);
        let home = if listed { "LTWO" } else { "LCH" };
        assert_eq!(section_of(&v, "C3").as_deref(), Some(home));
        assert_eq!(section_of(&v, "C2").as_deref(), Some("LPR"));
        let made = titles(&v).iter().filter(|t| **t == "Projects").count();
        assert_eq!(made, 1 + usize::from(listed));
        let moves = pairs(&[("LTWO", &["C3"])]);
        let moved = |c: &Call| matches!(c, Call::Move { insert, .. } if *insert == moves);
        assert_eq!(r.calls().len(), 1 + usize::from(listed));
        assert_eq!(r.calls().iter().any(moved), listed);
    }
}

/// Not in the list yet: the list is read again and brings it.
#[tokio::test(start_paused = true)]
async fn a_section_not_found_shows_with_the_next_list() {
    let (mut f, gw) = fake();
    f.unnamed = true;
    let (later, gate) = (f.later_sections.clone(), f.sections_gate.clone());
    let mut now = f.sections.clone();
    let r = start(f, gw).await;
    let permits = Arc::new(Semaphore::new(0));
    *gate.lock().unwrap() = Some(permits.clone());
    r.send(Command::CreateSection {
        name: "Later".into(),
        emoji: String::new(),
        channels: vec![],
    });
    r.settle().await;
    // The look-up holds the list from before.
    now.insert(
        2,
        api_sec("LTWO", "Later", ApiSectionKind::Standard, None, &[]),
    );
    *later.lock().unwrap() = Some(now);
    permits.add_permits(2);
    let v = r.until(|v| v.sections.iter().any(|s| s.id == "LTWO")).await;
    assert_eq!(titles(&v).iter().filter(|t| **t == "Later").count(), 1);
}
