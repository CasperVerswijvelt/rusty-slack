//! The local section order and sorts: what they survive, and what takes them away.

use super::*;
use slack_core::arrange::Side;

/// A cache file in a temp folder of its own.
pub(super) struct File(tempfile::TempDir);

impl File {
    pub(super) fn new() -> File {
        let tmp = tempfile::tempdir().unwrap();
        File(tmp)
    }

    fn path(&self) -> std::path::PathBuf {
        self.0.path().join("cache.sqlite")
    }

    pub(super) fn open(&self) -> Store {
        seeded(Store::open(&self.path()).unwrap())
    }

    /// The next open resets the cache.
    fn outdate(&self) {
        let c = rusqlite::Connection::open(self.path()).unwrap();
        c.pragma_update(None, "user_version", 9999).unwrap();
    }

    /// The folded sections, for the next start.
    fn folded(&self) -> Vec<String> {
        Store::open(&self.path()).unwrap().collapsed().unwrap()
    }

    /// Everything kept about the arrangement.
    fn kept(&self) -> String {
        let c = rusqlite::Connection::open(self.path()).unwrap();
        let mut st = c.prepare("SELECT value FROM sidebar_local").unwrap();
        let rows = st.query_map([], |r| r.get::<_, String>(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }
}

fn ids(v: &ViewState) -> Vec<&str> {
    v.sections.iter().map(|s| s.id.as_str()).collect()
}

fn section<'a>(v: &'a ViewState, id: &str) -> &'a SidebarSection {
    v.sections.iter().find(|s| s.id == id).unwrap()
}

fn move_section(section: &str, side: Side, anchor: &str) -> Command {
    Command::MoveSection {
        section: section.into(),
        anchor: anchor.into(),
        side,
    }
}

fn sort_section(section: &str, sort: Option<Sort>) -> Command {
    Command::SetSectionSort {
        section: section.into(),
        sort,
    }
}

fn fold(section: &str) -> Command {
    Command::SetCollapsed {
        section: section.into(),
        collapsed: true,
    }
}

fn upsert(id: &str, name: &str, next: Option<&str>) -> Event {
    Event::SectionUpserted {
        id: id.into(),
        name: Some(name.into()),
        emoji: Some(String::new()),
        kind: Some(ApiSectionKind::Standard),
        next_id: next.map(Into::into),
        last_update: None,
    }
}

#[tokio::test(start_paused = true)]
async fn order_and_sort_survive_a_sync_an_event_a_restart_and_a_reset() {
    let file = File::new();
    let want = ["LCH", "LST", "LPR"];
    let sorts = |v: &ViewState| (section(v, "LCH").sort, section(v, "LPR").sort);
    {
        let (f, gw) = fake();
        let r = start_on(file.open(), f, gw).await;
        assert_eq!(ids(&r.core.view()), ["LST", "LPR", "LCH"]);
        r.send(move_section("LCH", Side::Before, "LST"));
        r.send(sort_section("LCH", Some(Sort::Recent)));
        r.send(sort_section("LPR", Some(Sort::Alphabetical)));
        r.settle().await;
        assert_eq!(ids(&r.core.view()), want);
        r.send(Command::Refresh);
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(ids(&r.core.view()), want, "after a sync");
        // Slack says where Projects is: the local order stays.
        r.event(upsert("LPR", "Ops", None));
        let v = r.until(|v| titles(v).contains(&"Ops")).await;
        assert_eq!(ids(&v), want, "after an event");
        assert!(r.calls().is_empty(), "nothing goes to Slack");
    }
    for reset in [false, true] {
        if reset {
            file.outdate();
        }
        let (f, gw) = fake();
        let r = start_on(file.open(), f, gw).await;
        let v = r.core.view();
        assert_eq!(ids(&v), want, "reset: {reset}");
        assert_eq!(sorts(&v), (Some(Sort::Recent), Some(Sort::Alphabetical)));
    }
}

#[tokio::test(start_paused = true)]
async fn an_order_made_in_fallback_mode_holds_when_the_list_comes() {
    let file = File::new();
    {
        let (mut f, gw) = fake();
        f.no_sections = true;
        let r = start_on(file.open(), f, gw).await;
        assert_eq!(ids(&r.core.view()), ["channels", "direct_messages"]);
        r.send(move_section("direct_messages", Side::Before, "channels"));
        r.send(sort_section("channels", Some(Sort::Recent)));
        r.settle().await;
        let v = r.core.view();
        assert_eq!(ids(&v), ["direct_messages", "channels"]);
        assert_eq!(v.sections[1].sort, Some(Sort::Recent));
    }
    let (mut f, gw) = fake();
    f.sections[0].channel_ids = vec!["C1".into()];
    let r = start_on(file.open(), f, gw).await;
    let v = r.core.view();
    assert_eq!(ids(&v), ["LST", "LPR", "LDM", "LCH"]);
    assert_eq!(section(&v, "LCH").sort, Some(Sort::Recent));
}

#[tokio::test(start_paused = true)]
async fn a_new_section_lands_after_its_neighbour_once_and_stays_there() {
    let (f, gw) = fake();
    let (mut list, later) = (f.sections.clone(), f.later_sections.clone());
    let r = start(f, gw).await;
    r.send(move_section("LCH", Side::Before, "LST"));
    r.event(upsert("LX", "Team", Some("LCH")));
    let v = r.until(|v| titles(v).contains(&"Team")).await;
    assert_eq!(ids(&v), ["LCH", "LST", "LPR", "LX"]);
    // First in Slack's list now: its place here is kept.
    let team = api_sec("LX", "Team!", ApiSectionKind::Standard, Some("LST"), &[]);
    list.insert(0, team);
    *later.lock().unwrap() = Some(list);
    r.send(Command::Refresh);
    let v = r.until(|v| titles(v).contains(&"Team!")).await;
    assert_eq!(ids(&v), ["LCH", "LST", "LPR", "LX"]);
    // It does not follow the neighbour it came in with.
    r.send(move_section("LPR", Side::Before, "LCH"));
    r.settle().await;
    assert_eq!(ids(&r.core.view()), ["LPR", "LCH", "LST", "LX"]);
}

#[tokio::test(start_paused = true)]
async fn a_hidden_empty_section_keeps_its_place() {
    let (mut f, gw) = fake();
    f.sections[0].channel_ids = vec!["C1".into()];
    let r = start(f, gw).await;
    r.send(move_section("LDM", Side::Before, "LST"));
    r.settle().await;
    assert_eq!(ids(&r.core.view()), ["LDM", "LST", "LPR", "LCH"]);
    let star = |starred| Command::SetStarred {
        channels: vec!["D1".into()],
        starred,
    };
    r.send(star(true));
    r.settle().await;
    assert_eq!(ids(&r.core.view()), ["LST", "LPR", "LCH"]);
    r.send(star(false));
    r.settle().await;
    assert_eq!(ids(&r.core.view()), ["LDM", "LST", "LPR", "LCH"]);
}

#[tokio::test(start_paused = true)]
async fn a_pending_section_moves_and_its_place_goes_to_the_real_id() {
    for event_first in [false, true] {
        let file = File::new();
        let (mut f, gw) = fake();
        let gate = Arc::new(Semaphore::new(0));
        f.gate = Some(gate.clone());
        let r = start_on(file.open(), f, gw).await;
        r.send(Command::CreateSection {
            name: "Later".into(),
            emoji: String::new(),
            channels: Vec::new(),
        });
        let v = r.until(|v| titles(v).contains(&"Later")).await;
        let pending = v.sections[2].id.clone();
        r.send(move_section(&pending, Side::After, "LCH"));
        r.send(sort_section(&pending, Some(Sort::Recent)));
        r.send(fold(&pending));
        r.settle().await;
        assert_eq!(titles(&r.core.view())[3], "Later");
        if event_first {
            r.event(upsert("LNEW", "Later", Some("LCH")));
            r.settle().await;
        }
        gate.add_permits(1);
        r.settle().await;
        let v = r.core.view();
        assert_eq!(ids(&v), ["LST", "LPR", "LCH", "LNEW"], "{event_first}");
        assert_eq!(v.sections[3].sort, Some(Sort::Recent));
        assert!(v.sections[3].collapsed, "{event_first}");
        assert_eq!(file.folded(), ["LNEW"]);
        let kept = file.kept();
        assert!(!kept.contains("pending:"), "{kept}");
        assert_eq!(kept.matches("LNEW").count(), 2, "one place, one sort");
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_create_leaves_no_key() {
    let file = File::new();
    let (mut f, gw) = fake();
    f.fail.store(true, Ordering::SeqCst);
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    let r = start_on(file.open(), f, gw).await;
    r.send(move_section("LCH", Side::Before, "LST"));
    r.send(Command::CreateSection {
        name: "Later".into(),
        emoji: String::new(),
        channels: Vec::new(),
    });
    let v = r.until(|v| titles(v).contains(&"Later")).await;
    let new = v.sections.iter().find(|s| s.title == "Later").unwrap();
    r.send(fold(&new.id));
    r.settle().await;
    assert!(file.kept().contains("pending:") && file.folded().len() == 1);
    gate.add_permits(1);
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(ids(&v), ["LCH", "LST", "LPR"]);
    assert!(!file.kept().contains("pending:"));
    assert_eq!(file.folded(), [""; 0]);
}

/// A start after a crash during a create: nothing will answer for that section.
#[tokio::test(start_paused = true)]
async fn pending_leftovers_are_dropped_at_load() {
    let file = File::new();
    {
        let (mut f, gw) = fake();
        // The create never gets its answer.
        f.gate = Some(Arc::new(Semaphore::new(0)));
        let r = start_on(file.open(), f, gw).await;
        r.send(move_section("LCH", Side::Before, "LST"));
        r.send(Command::CreateSection {
            name: "Later".into(),
            emoji: String::new(),
            channels: Vec::new(),
        });
        r.until(|v| titles(v).contains(&"Later")).await;
        assert!(file.kept().contains("pending:"));
    }
    let (f, gw) = fake();
    let r = start_on(file.open(), f, gw).await;
    r.send(move_section("LPR", Side::Before, "LCH"));
    r.settle().await;
    assert_eq!(ids(&r.core.view()), ["LPR", "LCH", "LST"]);
    assert!(!file.kept().contains("pending:"));
}

/// The numbers of pending sections start over at each start, and what is kept outlives them.
#[tokio::test(start_paused = true)]
async fn a_new_section_takes_no_choice_of_an_older_pending_one() {
    let file = File::new();
    {
        let s = file.open();
        // Past every number this run can give. Each id is two disk commits, here and when the
        // next start drops it, so no more than that: 1000 took two minutes on Windows.
        let ids = (0..100).map(|n| format!("pending:{n}"));
        let show: Vec<String> = ids
            .clone()
            .map(|id| format!("\"{id}\":\"unreads\""))
            .collect();
        for id in ids {
            s.set_collapsed(&id, true).unwrap();
        }
        let show = format!("{{{}}}", show.join(","));
        s.set_pref("sidebar_section_show", &show).unwrap();
    }
    let (mut f, gw) = fake();
    f.gate = Some(Arc::new(Semaphore::new(0)));
    let r = start_on(file.open(), f, gw).await;
    r.send(Command::CreateSection {
        name: "Later".into(),
        emoji: String::new(),
        channels: Vec::new(),
    });
    let v = r.until(|v| titles(v).contains(&"Later")).await;
    let new = v.sections.iter().find(|s| s.title == "Later").unwrap();
    assert!(new.id.starts_with("pending:"));
    assert_eq!((new.collapsed, new.show), (false, None));
    assert_eq!(file.folded(), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn a_deleted_section_is_forgotten_and_a_failed_delete_puts_it_back() {
    let (f, gw) = fake();
    let fail = f.fail.clone();
    fail.store(true, Ordering::SeqCst);
    let r = start(f, gw).await;
    let arrange = || {
        r.send(move_section("LPR", Side::Before, "LST"));
        r.send(sort_section("LPR", Some(Sort::Recent)));
    };
    arrange();
    r.settle().await;
    r.send(Command::DeleteSection { id: "LPR".into() });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(ids(&v), ["LPR", "LST", "LCH"]);
    assert_eq!(v.sections[0].sort, Some(Sort::Recent));

    // Deleted here, then deleted elsewhere: a section of that id starts anew.
    fail.store(false, Ordering::SeqCst);
    for elsewhere in [false, true] {
        r.send(if elsewhere {
            arrange();
            r.settle().await;
            assert_eq!(ids(&r.core.view()), ["LPR", "LST", "LCH"]);
            r.event(Event::SectionDeleted { id: "LPR".into() });
            Command::SetHideMuted { hide: false }
        } else {
            Command::DeleteSection { id: "LPR".into() }
        });
        r.until(|v| ids(v) == ["LST", "LCH"]).await;
        r.settle().await;
        r.event(upsert("LPR", "Projects", Some("LCH")));
        let v = r.until(|v| titles(v).contains(&"Projects")).await;
        assert_eq!(ids(&v), ["LST", "LPR", "LCH"], "elsewhere: {elsewhere}");
        assert_eq!(section(&v, "LPR").sort, None);
    }
}

#[tokio::test(start_paused = true)]
async fn a_section_gone_for_a_while_comes_back_to_its_place() {
    let (f, gw) = fake();
    let (all, later) = (f.sections.clone(), f.later_sections.clone());
    let r = start(f, gw).await;
    r.send(move_section("LPR", Side::Before, "LST"));
    let mut without = all.clone();
    without.remove(1);
    without[0].next_id = Some("LCH".into());
    *later.lock().unwrap() = Some(without);
    r.send(Command::Refresh);
    r.until(|v| ids(v) == ["LST", "LCH"]).await;
    r.settle().await;
    *later.lock().unwrap() = Some(all);
    r.send(Command::Refresh);
    r.until(|v| ids(v) == ["LPR", "LST", "LCH"]).await;
}

#[tokio::test(start_paused = true)]
async fn a_sections_own_sort_holds_against_the_sidebars() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.send(sort_section("LPR", Some(Sort::Alphabetical)));
    r.send(Command::SetSort(Sort::Recent));
    r.settle().await;
    let v = r.core.view();
    let sort = |v: &ViewState, id: &str| (section(v, id).sort, section(v, id).effective_sort);
    assert_eq!(
        sort(&v, "LPR"),
        (Some(Sort::Alphabetical), Sort::Alphabetical)
    );
    assert_eq!(sort(&v, "LCH"), (None, Sort::Recent));
    r.send(sort_section("LPR", None));
    r.settle().await;
    assert_eq!(sort(&r.core.view(), "LPR"), (None, Sort::Recent));
}

#[tokio::test(start_paused = true)]
async fn keys_and_collapse_all_follow_the_drawn_order() {
    let (mut f, gw) = fake();
    f.bot_dm = true;
    let r = start(f, gw).await;
    // The bot's section is not in Slack's list.
    r.until(|v| ids(v).contains(&"recent_apps")).await;
    r.send(move_section("recent_apps", Side::Before, "LST"));
    r.settle().await;
    let v = r.core.view();
    assert_eq!(ids(&v), ["recent_apps", "LST", "LPR", "LCH"]);
    let walked: Vec<_> = v
        .sidebar_order()
        .into_iter()
        .filter_map(|t| match t {
            NavTarget::Conversation(id) => Some(id),
            _ => None,
        })
        .collect();
    let drawn = v.sections.iter().flat_map(|s| &s.rows);
    let drawn: Vec<_> = drawn.map(|row| row.id.clone()).collect();
    assert_eq!(walked, drawn);
    assert_eq!(walked[0], "D9");
    r.send(Command::SetAllCollapsed(true));
    r.settle().await;
    let v = r.core.view();
    assert!(v.sections.iter().all(|s| s.collapsed));
    assert_eq!(ids(&v), ["recent_apps", "LST", "LPR", "LCH"]);
}
