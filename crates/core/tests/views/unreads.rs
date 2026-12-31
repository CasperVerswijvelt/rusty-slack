use super::*;

#[tokio::test(start_paused = true)]
async fn unreads_groups_mentions_first() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    let v = r.until(loaded).await;
    let ids: Vec<&str> = groups(&v).iter().map(|g| g.channel.as_str()).collect();
    // Mentions first (#random, then the DM), then the rest in sidebar order.
    assert_eq!(ids, ["C2", "D1", "C1"]);
    let g = &groups(&v)[0];
    assert_eq!(g.title, "#random");
    assert_eq!(g.mentions, 2);
    // Messages after the read cursor; their unknown author is fetched.
    assert_eq!(g.rows.len(), 2);
    assert!(!g.more);
    assert_eq!(g.rows[0].author, "u9");
    let ranges = r.s.ranges.lock().unwrap().clone();
    assert!(ranges.contains(&("C2".into(), Some(T1.into()), 20)));
}

#[tokio::test(start_paused = true)]
async fn unreads_caps_groups_and_messages() {
    let s = Shared {
        extra: 30,
        range_count: 30,
        ..Shared::default()
    };
    let r = start_with(s, store_at(None)).await;
    r.show(ViewKind::Unreads).await;
    let v = r.until(loaded).await;
    assert_eq!(groups(&v).len(), 25);
    assert!(groups(&v).iter().all(|g| g.rows.len() == 20));
    // More than 20 unread: the view says so (#71).
    assert!(groups(&v).iter().all(|g| g.more));
    assert_eq!(r.s.ranges.lock().unwrap().len(), 25);
    let max = r.s.max_in_flight.load(Ordering::SeqCst);
    assert!(max > 1 && max <= 4, "{max} fetches at once");
}

#[tokio::test(start_paused = true)]
async fn unreads_group_mark_read_removes_group() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::MarkGroupRead {
        channel: "C1".into(),
    });
    let v = r.until(|v| groups(v).len() == 2).await;
    assert!(!row(&v, "C1").unread);
    assert!(groups(&v).iter().all(|g| g.channel != "C1"));
    r.settle().await;
    // Up to the newest of Slack's latest and the group's messages.
    assert_eq!(*r.s.marks.lock().unwrap(), [("C1".into(), T3.into())]);
}

#[tokio::test(start_paused = true)]
async fn unreads_drops_group_on_remote_mark() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.gw.send(GatewayEvent::Event(Event::Marked {
        channel: "C1".into(),
        ts: T3.into(),
        unread_count: Some(0),
        mention_count: Some(0),
    }))
    .unwrap();
    r.until(|v| group_ids(v) == ["C2", "D1"]).await;
}

#[tokio::test(start_paused = true)]
async fn unreads_drops_group_on_row_menu_mark_read() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| group_ids(v) == ["C2", "D1"]).await;
}

#[tokio::test(start_paused = true)]
async fn unreads_drops_group_on_leave() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::Leave {
        channel: "C1".into(),
    });
    r.until(|v| group_ids(v) == ["C2", "D1"]).await;
}

#[tokio::test(start_paused = true)]
async fn unreads_group_mark_failure_toasts() {
    let r = start().await;
    r.s.fail_marks.store(true, Ordering::SeqCst);
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::MarkGroupRead {
        channel: "C1".into(),
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't mark as read. Slack returned an error (no)."
    );
    assert_eq!(group_ids(&v), ["C2", "D1"]);
}

#[tokio::test(start_paused = true)]
async fn unreads_mark_all_read_empties_view_and_undo_restores() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::MarkAllRead);
    r.until(|v| v.view.is_some() && groups(v).is_empty()).await;
    r.send(Command::UndoMarkAllRead);
    let v = r.until(|v| groups(v).len() == 3).await;
    assert!(groups(&v).iter().all(|g| !g.rows.is_empty()));
}

#[tokio::test(start_paused = true)]
async fn unreads_messages_not_cached() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let r = start_with(Shared::default(), store_at(Some(&path))).await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.settle().await;
    let other = Store::open(&path).unwrap();
    for id in ["C1", "C2", "D1"] {
        let cached: Vec<MessageRecord> = other.latest_messages(id, 100).unwrap();
        assert!(cached.is_empty(), "{id} cached {cached:?}");
    }
}

fn varied() -> Shared {
    Shared {
        varied: true,
        ..Shared::default()
    }
}

async fn choose(r: &Run, choice: SideChoice, ids: &[&str]) -> Arc<ViewState> {
    r.send(Command::SetSideChoice(choice));
    r.until(|v| loaded(v) && group_ids(v) == ids).await
}

fn empty(v: &ViewState) -> Option<UnreadEmpty> {
    v.view.as_ref()?.unread_list()?.empty
}

#[tokio::test(start_paused = true)]
async fn unreads_each_sort_order() {
    let r = start_with(varied(), store_at(None)).await;
    r.show(ViewKind::Unreads).await;
    let v = r.until(loaded).await;
    // Recommended: mentions first, then sidebar order.
    assert_eq!(group_ids(&v), ["C2", "D1", "C1", "G1"]);
    let sidebar: Vec<&str> = v
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .map(|c| c.id.as_str())
        .filter(|id| ["C1", "C2", "D1", "G1"].contains(id))
        .collect();
    let sort = SideChoice::UnreadSort;
    choose(&r, sort(UnreadSort::Sidebar), &sidebar).await;
    choose(&r, sort(UnreadSort::Newest), &["G1", "C1", "C2", "D1"]).await;
    choose(&r, sort(UnreadSort::Oldest), &["D1", "C2", "C1", "G1"]).await;
    choose(
        &r,
        sort(UnreadSort::Alphabetical),
        &["C1", "C2", "D1", "G1"],
    )
    .await;
    // Sorting fetches nothing again.
    assert_eq!(r.s.ranges.lock().unwrap().len(), 4);
}

#[tokio::test(start_paused = true)]
async fn unreads_each_filter() {
    let r = start_with(varied(), store_at(None)).await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    let filter = SideChoice::UnreadFilter;
    let v = choose(&r, filter(UnreadFilter::Channels), &["C2", "C1"]).await;
    let view = v.view.clone().unwrap();
    assert_eq!(view.unread_list().unwrap().filter, UnreadFilter::Channels);
    choose(&r, filter(UnreadFilter::DirectMessages), &["D1", "G1"]).await;
    choose(&r, filter(UnreadFilter::Mentions), &["C2", "D1"]).await;
    choose(&r, filter(UnreadFilter::All), &["C2", "D1", "C1", "G1"]).await;
}

/// The cap counts what the filter leaves, in the chosen order.
#[tokio::test(start_paused = true)]
async fn unreads_cap_comes_after_sort_and_filter() {
    let s = Shared {
        extra: 30,
        ..Shared::default()
    };
    let r = start_with(s, store_at(None)).await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    let filter = SideChoice::UnreadFilter(UnreadFilter::DirectMessages);
    choose(&r, filter, &["D1"]).await;
    r.send(Command::SetSideChoice(SideChoice::UnreadFilter(
        UnreadFilter::All,
    )));
    r.send(Command::SetSideChoice(SideChoice::UnreadSort(
        UnreadSort::Oldest,
    )));
    // All again, oldest first: D1 leads the 25.
    r.until(|v| groups(v).len() == 25 && loaded(v) && group_ids(v)[0] == "D1")
        .await;
}

/// Quick changes, with answers for older choices still on the way, end in the last one.
#[tokio::test(start_paused = true)]
async fn unreads_quick_changes_do_not_mix_groups() {
    let r = start_with(varied(), store_at(None)).await;
    r.show(ViewKind::Unreads).await;
    for f in [
        UnreadFilter::Channels,
        UnreadFilter::DirectMessages,
        UnreadFilter::Mentions,
    ] {
        r.send(Command::SetSideChoice(SideChoice::UnreadFilter(f)));
    }
    let v = r.until(|v| loaded(v) && group_ids(v) == ["C2", "D1"]).await;
    assert!(groups(&v).iter().all(|g| !g.rows.is_empty()));
    r.settle().await;
    let after = r.core.view();
    assert_eq!(group_ids(&after), ["C2", "D1"]);
}

#[tokio::test(start_paused = true)]
async fn unreads_filtered_mark_read_covers_every_match_and_undoes() {
    let s = Shared {
        extra: 30,
        ..Shared::default()
    };
    let r = start_with(s, store_at(None)).await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::SetSideChoice(SideChoice::UnreadFilter(
        UnreadFilter::Channels,
    )));
    r.until(|v| loaded(v) && !group_ids(v).iter().any(|id| id == "D1"))
        .await;
    r.send(Command::MarkShownRead(UnreadFilter::Channels.into()));
    let v = r.until(|v| empty(v) == Some(UnreadEmpty::Filtered)).await;
    let t = v.toast.as_ref().unwrap();
    assert_eq!(t.text, "Marked channels as read");
    assert_eq!(t.undo, Some(Command::UndoMarkAllRead));
    assert!(!row(&v, "X29").unread, "past the 25 too");
    assert!(row(&v, "D1").unread);
    r.send(Command::UndoMarkAllRead);
    let v = r.until(|v| groups(v).len() == 25).await;
    assert!(row(&v, "X29").unread);
}

#[tokio::test(start_paused = true)]
async fn unreads_says_why_it_is_empty() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::SetSideChoice(SideChoice::UnreadFilter(
        UnreadFilter::DirectMessages,
    )));
    r.until(|v| group_ids(v) == ["D1"]).await;
    r.send(Command::MarkGroupRead {
        channel: "D1".into(),
    });
    r.until(|v| empty(v) == Some(UnreadEmpty::Filtered)).await;
    r.send(Command::MarkAllRead);
    r.until(|v| empty(v) == Some(UnreadEmpty::CaughtUp)).await;
}

/// Past the 25 there is still unread: the view does not call it caught up.
#[tokio::test(start_paused = true)]
async fn unreads_says_when_more_are_left() {
    let s = Shared {
        extra: 30,
        ..Shared::default()
    };
    let r = start_with(s, store_at(None)).await;
    r.show(ViewKind::Unreads).await;
    let v = r.until(loaded).await;
    for g in groups(&v) {
        r.send(Command::MarkGroupRead {
            channel: g.channel.clone(),
        });
    }
    r.until(|v| empty(v) == Some(UnreadEmpty::More)).await;
}

#[tokio::test(start_paused = true)]
async fn unreads_choices_are_remembered() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let r = start_with(varied(), store_at(Some(&path))).await;
    r.send(Command::SetSideChoice(SideChoice::UnreadSort(
        UnreadSort::Alphabetical,
    )));
    r.send(Command::SetSideChoice(SideChoice::UnreadFilter(
        UnreadFilter::Channels,
    )));
    r.settle().await;
    drop(r);
    let r = start_with(varied(), Store::open(&path).unwrap()).await;
    r.show(ViewKind::Unreads).await;
    let v = r.until(loaded).await;
    let view = v.view.clone().unwrap();
    let list = view.unread_list().unwrap();
    assert_eq!(
        (list.sort, list.filter),
        (UnreadSort::Alphabetical, UnreadFilter::Channels)
    );
    assert_eq!(group_ids(&v), ["C1", "C2"]);
}

/// Custom sections S1 (#general) and S2 (the DM); #random stays under Channels.
fn sectioned(store: Store, ids: &[(&str, &str)]) -> Store {
    let record = |(id, channel): &(&str, &str)| SectionRecord {
        id: (*id).into(),
        name: (*id).into(),
        emoji: String::new(),
        kind: "standard".into(),
        next_id: None,
        channel_ids: vec![(*channel).into()],
    };
    let records: Vec<SectionRecord> = ids.iter().map(record).collect();
    store.replace_sections(&records).unwrap();
    store
}

const SECTIONS: [(&str, &str); 2] = [("S1", "C1"), ("S2", "D1")];

#[tokio::test(start_paused = true)]
async fn unreads_sections_limit_the_list_and_what_is_marked() {
    let r = start_with(Shared::default(), sectioned(store_at(None), &SECTIONS)).await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::ChooseUnreadSection(Some("S1".into())));
    let v = r.until(|v| loaded(v) && group_ids(v) == ["C1"]).await;
    let scope = v.view.as_ref().unwrap().unread_list().unwrap().scope();
    assert_eq!(scope.sections, ["S1"]);
    r.send(Command::MarkShownRead(scope));
    let v = r.until(|v| empty(v) == Some(UnreadEmpty::Filtered)).await;
    assert!(!row(&v, "C1").unread);
    assert!(row(&v, "C2").unread && row(&v, "D1").unread);
    r.settle().await;
    assert_eq!(*r.s.marks.lock().unwrap(), [("C1".into(), T3.into())]);
    // A section deleted between the press and the mark: nothing else is taken instead.
    r.send(Command::MarkShownRead(UnreadScope {
        filter: UnreadFilter::All,
        sections: vec!["GONE".into()],
    }));
    r.settle().await;
    assert_eq!(r.s.marks.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn unreads_deleted_section_falls_out_of_the_choice() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let r = start_with(
        Shared::default(),
        sectioned(store_at(Some(&path)), &SECTIONS),
    )
    .await;
    r.send(Command::ChooseUnreadSection(Some("S1".into())));
    r.send(Command::ChooseUnreadSection(Some("S2".into())));
    r.settle().await;
    drop(r);
    let open = |left: &[(&str, &str)]| sectioned(Store::open(&path).unwrap(), left);
    // One of the two is left: it still limits.
    let r = start_with(Shared::default(), open(&SECTIONS[1..])).await;
    r.show(ViewKind::Unreads).await;
    r.until(|v| loaded(v) && group_ids(v) == ["D1"]).await;
    drop(r);
    // None left: everything shows.
    let r = start_with(Shared::default(), open(&[])).await;
    r.show(ViewKind::Unreads).await;
    r.until(|v| loaded(v) && groups(v).len() == 3).await;
}

fn scope(v: &ViewState) -> UnreadScope {
    v.view.as_ref().unwrap().unread_list().unwrap().scope()
}

/// The view open and limited to section `id`, which holds #general alone.
async fn limited_to(store: Store, id: &str) -> Run {
    let r = start_with(Shared::default(), store).await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::ChooseUnreadSection(Some(id.into())));
    r.until(|v| loaded(v) && group_ids(v) == ["C1"]).await;
    r
}

/// The chosen section is gone: the list, the label and the scope all say everything.
async fn shows_everything(r: &Run) {
    let v = r.until(|v| loaded(v) && groups(v).len() == 3).await;
    assert!(scope(&v).sections.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_section_deleted_here_regroups_the_open_view() {
    let r = limited_to(sectioned(store_at(None), &SECTIONS), "S1").await;
    r.send(Command::DeleteSection { id: "S1".into() });
    shows_everything(&r).await;
}

#[tokio::test(start_paused = true)]
async fn a_section_deleted_elsewhere_regroups_the_open_view() {
    let r = limited_to(sectioned(store_at(None), &SECTIONS), "S1").await;
    r.gw.send(GatewayEvent::Event(Event::SectionDeleted {
        id: "S1".into(),
    }))
    .unwrap();
    shows_everything(&r).await;
}

/// Starred goes from the sidebar when it empties: it stays chosen, shows and marks nothing.
#[tokio::test(start_paused = true)]
async fn a_chosen_section_that_empties_shows_and_marks_nothing() {
    let store = store_at(None);
    store
        .replace_sections(&[SectionRecord {
            id: "ST".into(),
            name: String::new(),
            emoji: String::new(),
            kind: "stars".into(),
            next_id: None,
            channel_ids: vec!["C1".into()],
        }])
        .unwrap();
    let r = limited_to(store, "ST").await;
    r.send(Command::SetStarred {
        channels: vec!["C1".into()],
        starred: false,
    });
    let v = r.until(|v| groups(v).is_empty()).await;
    let list = v.view.as_ref().unwrap().unread_list().unwrap();
    assert_eq!(list.sections_label(), "Sections: Starred");
    assert_eq!(scope(&v).sections, ["ST"]);
    r.send(Command::MarkShownRead(scope(&v)));
    r.settle().await;
    assert!(r.s.marks.lock().unwrap().is_empty());
}

fn can_mark(v: &ViewState) -> bool {
    v.view.as_ref().unwrap().unread_list().unwrap().can_mark()
}

#[tokio::test(start_paused = true)]
async fn marking_chosen_sections_covers_only_the_shown_conversations() {
    let ids: Vec<String> = (0..30).map(|i| format!("X{i:02}")).collect();
    let store = store_at(None);
    store
        .replace_sections(&[SectionRecord {
            id: "S1".into(),
            name: "S1".into(),
            emoji: String::new(),
            kind: "standard".into(),
            next_id: None,
            channel_ids: ids,
        }])
        .unwrap();
    let s = Shared {
        extra: 30,
        ..Shared::default()
    };
    let r = start_with(s, store).await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::ChooseUnreadSection(Some("S1".into())));
    let v = r
        .until(|v| loaded(v) && group_ids(v).iter().all(|id| id.starts_with('X')))
        .await;
    assert_eq!(groups(&v).len(), 25);
    assert!(can_mark(&v));
    r.send(Command::MarkShownRead(scope(&v)));
    let v = r.until(|v| empty(v) == Some(UnreadEmpty::More)).await;
    assert!(!can_mark(&v), "nothing shown to mark: no button");
    assert!(row(&v, "X29").unread, "not shown, so not marked");
}
