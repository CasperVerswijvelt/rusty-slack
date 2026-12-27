use super::*;

#[tokio::test(start_paused = true)]
async fn fallback_ignores_section_writes() {
    let (mut f, gw) = fake();
    f.no_sections = true;
    let r = start(f, gw).await;
    let before = r.core.view();
    assert!(!before.sections_editable);
    r.send(Command::MoveToSection {
        channels: vec!["C2".into()],
        section: "channels".into(),
    });
    r.send(Command::SetStarred {
        channels: vec!["C2".into()],
        starred: true,
    });
    r.send(Command::CreateSection {
        name: "X".into(),
        emoji: String::new(),
        channels: Vec::new(),
    });
    r.send(Command::RenameSection {
        id: "channels".into(),
        name: "X".into(),
        emoji: String::new(),
    });
    r.send(Command::DeleteSection {
        id: "channels".into(),
    });
    r.settle().await;
    assert!(r.calls().is_empty());
    assert_eq!(r.core.view().sections, before.sections);
}

#[tokio::test(start_paused = true)]
async fn toast_clears_after_timeout() {
    let (f, gw) = fake();
    let fail = f.fail.clone();
    fail.store(true, Ordering::SeqCst);
    let r = start(f, gw).await;
    r.send(Command::RenameSection {
        id: "LPR".into(),
        name: "Ops".into(),
        emoji: "rocket".into(),
    });
    let first = r.until(|v| v.toast.is_some()).await.toast.clone().unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    // A newer toast replaces the older one, and keeps its own 5 s.
    r.send(Command::SetStarred {
        channels: vec!["C3".into()],
        starred: true,
    });
    let v = r
        .until(|v| v.toast.as_ref().is_some_and(|t| t.seq != first.seq))
        .await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't star #design. Slack had a problem. Please try again."
    );
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(r.core.view().toast.is_some(), "the older timer leaves it");
    tokio::time::sleep(Duration::from_millis(2600)).await;
    assert_eq!(r.core.view().toast, None);
}

#[tokio::test(start_paused = true)]
async fn section_event_upsert_renames() {
    // Direct messages is empty throughout (D1 is starred): hidden.
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(Event::SectionUpserted {
        id: "LPR".into(),
        name: Some("Ops".into()),
        emoji: None,
        kind: None,
        next_id: None,
        last_update: None,
    });
    let v = r.until(|v| titles(v).contains(&"Ops")).await;
    assert_eq!(titles(&v), ["Starred", "Ops", "Channels"]);
    // A new section lands before the one it points to.
    r.event(Event::SectionUpserted {
        id: "LX".into(),
        name: Some("Team".into()),
        emoji: Some(String::new()),
        kind: Some(ApiSectionKind::Standard),
        next_id: Some("LPR".into()),
        last_update: None,
    });
    let v = r.until(|v| titles(v).contains(&"Team")).await;
    assert_eq!(titles(&v), ["Starred", "Team", "Ops", "Channels"]);
}

#[tokio::test(start_paused = true)]
async fn section_event_deleted_returns_channels() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(Event::SectionDeleted { id: "LPR".into() });
    let v = r.until(|v| !v.sections.iter().any(|s| s.id == "LPR")).await;
    assert_eq!(section_of(&v, "C2").as_deref(), Some("LCH"));
    assert_eq!(titles(&v), ["Starred", "Channels"]);
}

#[tokio::test(start_paused = true)]
async fn section_channels_event_moves_channel() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(Event::SectionChannelsUpserted {
        section: "LPR".into(),
        channels: vec!["C1".into()],
    });
    r.until(|v| section_of(v, "C1").as_deref() == Some("LPR"))
        .await;
    r.event(Event::SectionChannelsRemoved {
        section: "LST".into(),
        channels: vec!["D1".into()],
    });
    let v = r
        .until(|v| section_of(v, "D1").as_deref() == Some("LDM"))
        .await;
    // Starred is empty now: a built-in without rows is hidden.
    assert_eq!(titles(&v), ["Projects", "Channels", "Direct messages"]);
}
