use super::*;

#[tokio::test(start_paused = true)]
async fn rename_section_failure_restores_name() {
    let (mut f, gw) = fake();
    f.fail.store(true, Ordering::SeqCst);
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    let r = start(f, gw).await;
    r.send(Command::RenameSection {
        id: "LPR".into(),
        name: "Ops".into(),
        emoji: "rocket".into(),
    });
    r.until(|v| titles(v).contains(&"Ops")).await;
    gate.add_permits(1);
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(titles(&v), ["Starred", "Projects", "Channels"]);
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't rename the section. Slack had a problem. Please try again."
    );
    assert_eq!(
        r.calls(),
        [Call::Rename("LPR".into(), "Ops".into(), "rocket".into())]
    );
}

#[tokio::test(start_paused = true)]
async fn rename_keeps_section_emoji() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.send(Command::RenameSection {
        id: "LPR".into(),
        name: "Ops".into(),
        emoji: "rocket".into(),
    });
    r.until(|v| titles(v).contains(&"Ops")).await;
    // An emoji set elsewhere arrives by event.
    r.event(Event::SectionUpserted {
        id: "LPR".into(),
        name: None,
        emoji: Some("fire".into()),
        kind: None,
        next_id: None,
        last_update: None,
    });
    r.settle().await;
    r.send(Command::RenameSection {
        id: "LPR".into(),
        name: "Work".into(),
        emoji: "fire".into(),
    });
    r.until(|v| titles(v).contains(&"Work")).await;
    r.settle().await;
    assert_eq!(
        r.calls(),
        [
            Call::Rename("LPR".into(), "Ops".into(), "rocket".into()),
            Call::Rename("LPR".into(), "Work".into(), "fire".into()),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn section_write_with_invalid_auth_signs_out() {
    let (mut f, gw) = fake();
    f.auth_dead = true;
    f.fail.store(true, Ordering::SeqCst);
    let r = start(f, gw).await;
    r.send(Command::DeleteSection { id: "LPR".into() });
    let v = r
        .until(|v| v.status == Status::SignedOut { by_user: false })
        .await;
    assert_eq!(v.toast, None);
}

#[tokio::test(start_paused = true)]
async fn sync_keeps_pending_section() {
    let (mut f, gw) = fake();
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    let (mut list, later) = (f.sections.clone(), f.later_sections.clone());
    let r = start(f, gw).await;
    r.send(Command::CreateSection {
        name: "Later".into(),
        emoji: String::new(),
        channels: vec!["C3".into()],
    });
    r.until(|v| titles(v).contains(&"Later")).await;
    // A sync while Slack has not answered the create yet.
    r.send(Command::Refresh);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let v = r.core.view();
    assert_eq!(titles(&v), ["Starred", "Projects", "Later"]);
    // The list read again once the create is through has it.
    let made = api_sec(
        "LNEW",
        "Later",
        ApiSectionKind::Standard,
        Some("LCH"),
        &["C3"],
    );
    list[1].next_id = Some("LNEW".into());
    list.insert(2, made);
    *later.lock().unwrap() = Some(list);
    gate.add_permits(2);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(section_of(&v, "C3").as_deref(), Some("LNEW"));
    assert_eq!(titles(&v), ["Starred", "Projects", "Later"]);
}

#[tokio::test(start_paused = true)]
async fn boot_sort_does_not_override_newer_set_sort() {
    let (mut f, gw) = fake();
    f.channel_sort = Some("default".into());
    let boot_gate = f.boot_gate.clone();
    let r = start(f, gw).await;
    let gate = Arc::new(Semaphore::new(0));
    *boot_gate.lock().unwrap() = Some(gate.clone());
    // A sync starts and waits in its boot; the user picks a sort meanwhile.
    r.send(Command::Refresh);
    r.settle().await;
    r.send(Command::SetSort(Sort::Recent));
    r.until(|v| v.sort == Sort::Recent).await;
    gate.add_permits(1);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(r.core.view().sort, Sort::Recent);
}

#[tokio::test(start_paused = true)]
async fn delete_section_returns_channels() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.send(Command::DeleteSection { id: "LPR".into() });
    let v = r.until(|v| !v.sections.iter().any(|s| s.id == "LPR")).await;
    assert_eq!(section_of(&v, "C2").as_deref(), Some("LCH"));
    r.settle().await;
    assert_eq!(r.calls(), [Call::Delete("LPR".into())]);
    // Built-in sections are not deleted.
    r.send(Command::DeleteSection { id: "LCH".into() });
    r.send(Command::RenameSection {
        id: "LST".into(),
        name: "Fav".into(),
        emoji: String::new(),
    });
    r.settle().await;
    assert_eq!(r.calls().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn set_sort_writes_pref() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(r.core.view().sort, Sort::Alphabetical);
    r.send(Command::SetSort(Sort::Recent));
    r.until(|v| v.sort == Sort::Recent).await;
    r.settle().await;
    assert_eq!(
        r.calls(),
        [Call::Pref("channel_sort".into(), "recent".into())]
    );
    // Slack's pref_change echo agrees.
    r.event(Event::PrefChange {
        name: "channel_sort".into(),
        value: serde_json::json!("recent"),
    });
    r.settle().await;
    assert_eq!(r.core.view().sort, Sort::Recent);
}

#[tokio::test(start_paused = true)]
async fn collapse_all_and_expand_all() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.send(Command::SetCollapsed {
        section: "LPR".into(),
        collapsed: true,
    });
    let v = r
        .until(|v| v.sections.iter().any(|s| s.id == "LPR" && s.collapsed))
        .await;
    assert_eq!(v.sections.iter().filter(|s| s.collapsed).count(), 1);
    r.send(Command::SetAllCollapsed(true));
    r.until(|v| v.sections.iter().all(|s| s.collapsed)).await;
    r.send(Command::SetAllCollapsed(false));
    r.until(|v| v.sections.iter().all(|s| !s.collapsed)).await;
    r.settle().await;
    assert!(r.calls().is_empty(), "collapse is local only");
}

#[tokio::test(start_paused = true)]
async fn a_refused_section_name_comes_back() {
    let (f, gw) = fake();
    let fail = f.fail.clone();
    let r = start(f, gw).await;
    fail.store(true, Ordering::SeqCst);
    let create = Command::CreateSection {
        name: "Clients".into(),
        emoji: "fire".into(),
        channels: Vec::new(),
    };
    r.send(create.clone());
    let rename = Command::RenameSection {
        id: "LPR".into(),
        name: "Ops".into(),
        emoji: "rocket".into(),
    };
    r.send(rename.clone());
    let key = FormKey::Section("LPR".into());
    let v = r.until(|v| v.refused_form(&key).is_some()).await;
    let kept = |name: &str, emoji: &str| FormText::Section {
        name: name.into(),
        emoji: emoji.into(),
    };
    assert_eq!(v.refused_form(&key), Some(&kept("Ops", "rocket")));
    assert_eq!(
        v.refused_form(&FormKey::NewSection),
        Some(&kept("Clients", "fire"))
    );
    fail.store(false, Ordering::SeqCst);
    r.send(create);
    r.send(rename);
    r.until(|v| v.refused_forms.is_empty()).await;
}
