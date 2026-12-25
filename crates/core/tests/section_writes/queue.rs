//! Section writes go to Slack one after another, each worked out from what Slack holds when it
//! is sent, and no older section list goes over them.

use super::arranging::File;
use super::*;

fn ids(channels: &[&str]) -> Vec<String> {
    channels.iter().map(|c| c.to_string()).collect()
}

fn move_to(channels: &[&str], section: &str) -> Command {
    Command::MoveToSection {
        channels: ids(channels),
        section: section.into(),
    }
}

fn star(channels: &[&str], starred: bool) -> Command {
    Command::SetStarred {
        channels: ids(channels),
        starred,
    }
}

fn moved(insert: &[(&str, &[&str])], remove: &[(&str, &[&str])]) -> Call {
    Call::Move {
        insert: pairs(insert),
        remove: pairs(remove),
    }
}

fn starred(c: &str, on: bool) -> Call {
    Call::Star(c.into(), on)
}

/// Projects lists C2; Team and Later are empty. Every write waits for a permit.
fn gated() -> (Fake, UnboundedSender<GatewayEvent>, Arc<Semaphore>) {
    let (mut f, gw) = fake();
    two_listings(&mut f);
    f.sections[2].channel_ids.clear();
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    (f, gw, gate)
}

fn place_of(r: &Run, id: &str) -> String {
    section_of(&r.core.view(), id).unwrap()
}

#[tokio::test(start_paused = true)]
async fn an_unstar_during_a_bulk_star_comes_after_it() {
    let (f, gw, gate) = gated();
    let r = start(f, gw).await;
    r.send(star(&["C2", "C3"], true));
    r.settle().await;
    r.send(star(&["C3"], false));
    r.settle().await;
    assert_eq!(place_of(&r, "C3"), "LCH", "shown at once");
    assert_eq!(r.calls(), [starred("C2", true)]);
    gate.add_permits(3);
    r.settle().await;
    let sent = [
        starred("C2", true),
        starred("C3", true),
        starred("C3", false),
    ];
    assert_eq!(r.calls(), sent);
    assert_eq!(place_of(&r, "C3"), "LCH");
}

#[tokio::test(start_paused = true)]
async fn a_second_move_waits_for_every_call_of_the_first() {
    let (f, gw, gate) = gated();
    let r = start(f, gw).await;
    r.send(move_to(&["C1"], "LPR"));
    r.send(Command::MoveHome {
        channels: ids(&["C1"]),
    });
    r.settle().await;
    assert_eq!(place_of(&r, "C1"), "LCH", "shown at once");
    gate.add_permits(5);
    r.settle().await;
    let sent = [
        starred("C1", false),
        moved(&[("LPR", &["C1"])], &[("LCH", &["C1"])]),
        moved(&[("LCH", &["C1"])], &[("LPR", &["C1"])]),
    ];
    assert_eq!(r.calls(), sent);
}

#[tokio::test(start_paused = true)]
async fn after_a_refused_move_the_next_leaves_where_slack_has_it() {
    let (f, gw, gate) = gated();
    let fail = f.fail.clone();
    fail.store(true, Ordering::SeqCst);
    let r = start(f, gw).await;
    r.send(move_to(&["C2"], "LTM"));
    r.send(move_to(&["C2"], "LLA"));
    r.settle().await;
    gate.add_permits(1);
    r.until(|v| v.toast.is_some()).await;
    r.settle().await;
    fail.store(false, Ordering::SeqCst);
    gate.add_permits(1);
    r.settle().await;
    let from = |to| moved(&[(to, &["C2"])], &[("LPR", &["C2"])]);
    assert_eq!(r.calls(), [from("LTM"), from("LLA")]);
    assert_eq!(place_of(&r, "C2"), "LLA");
}

/// A refused star, then its unstar: Slack has no star to take off, but still lists it.
#[tokio::test(start_paused = true)]
async fn an_unstar_after_a_refused_star_takes_no_star_off() {
    let (mut f, gw, gate) = gated();
    f.fail_star = Some("C2".into());
    let r = start(f, gw).await;
    r.send(star(&["C2"], true));
    r.send(star(&["C2"], false));
    gate.add_permits(5);
    r.settle().await;
    let home = moved(&[("LCH", &["C2"])], &[("LPR", &["C2"])]);
    assert_eq!(r.calls(), [starred("C2", true), home]);
}

#[tokio::test(start_paused = true)]
async fn what_moved_on_from_a_section_being_made_leaves_its_old_one() {
    let (f, gw, gate) = gated();
    let r = start(f, gw).await;
    r.send(Command::CreateSection {
        name: "New".into(),
        emoji: String::new(),
        channels: ids(&["C1", "C2"]),
    });
    r.until(|v| titles(v).contains(&"New")).await;
    r.send(move_to(&["C1", "C2"], "LTM"));
    r.settle().await;
    gate.add_permits(5);
    r.settle().await;
    let sent = [
        Call::Create("New".into(), String::new()),
        starred("C1", false),
        moved(
            &[("LTM", &["C1", "C2"])],
            &[("LCH", &["C1"]), ("LPR", &["C2"])],
        ),
    ];
    assert_eq!(r.calls(), sent);
    assert_eq!([place_of(&r, "C1"), place_of(&r, "C2")], ["LTM", "LTM"]);
}

#[tokio::test(start_paused = true)]
async fn a_refused_delete_leaves_what_moved_on_in_its_new_section() {
    let (f, gw, gate) = gated();
    let fail = f.fail.clone();
    fail.store(true, Ordering::SeqCst);
    let r = start(f, gw).await;
    r.send(Command::DeleteSection { id: "LPR".into() });
    r.send(move_to(&["C2"], "LTM"));
    r.settle().await;
    gate.add_permits(1);
    r.until(|v| v.toast.is_some()).await;
    r.settle().await;
    assert_eq!(place_of(&r, "C2"), "LTM");
    fail.store(false, Ordering::SeqCst);
    gate.add_permits(1);
    r.settle().await;
    let out = moved(&[("LTM", &["C2"])], &[("LPR", &["C2"])]);
    assert_eq!(r.calls(), [Call::Delete("LPR".into()), out]);
    assert_eq!(place_of(&r, "C2"), "LTM");
}

/// Into a section, that section deleted, and the move refused: back where Slack has it.
#[tokio::test(start_paused = true)]
async fn a_refused_move_into_a_deleted_section_goes_back() {
    let (f, gw, gate) = gated();
    let fail = f.fail.clone();
    fail.store(true, Ordering::SeqCst);
    let r = start(f, gw).await;
    r.send(move_to(&["C2"], "LTM"));
    r.send(Command::DeleteSection { id: "LTM".into() });
    r.settle().await;
    gate.add_permits(1);
    r.until(|v| v.toast.is_some()).await;
    r.settle().await;
    fail.store(false, Ordering::SeqCst);
    gate.add_permits(1);
    r.settle().await;
    assert_eq!(place_of(&r, "C2"), "LPR");
}

/// The first move's event comes while the second waits.
#[tokio::test(start_paused = true)]
async fn an_event_does_not_undo_a_move_on_its_way() {
    let (f, gw, gate) = gated();
    let r = start(f, gw).await;
    r.send(move_to(&["C2"], "LTM"));
    r.send(move_to(&["C2"], "LLA"));
    gate.add_permits(1);
    r.settle().await;
    r.event(Event::SectionChannelsUpserted {
        section: "LTM".into(),
        channels: ids(&["C2"]),
    });
    r.settle().await;
    assert_eq!(place_of(&r, "C2"), "LLA");
    gate.add_permits(1);
    r.settle().await;
    let last = moved(&[("LLA", &["C2"])], &[("LTM", &["C2"])]);
    assert_eq!(r.calls().last(), Some(&last));
    assert_eq!(place_of(&r, "C2"), "LLA");
}

#[tokio::test(start_paused = true)]
async fn a_star_already_as_asked_is_no_failure() {
    let (mut f, gw) = fake();
    f.fail_star = Some("C1".into());
    f.fail_star_code = "not_starred";
    let r = start(f, gw).await;
    r.send(move_to(&["C1"], "LPR"));
    r.settle().await;
    assert_eq!(place_of(&r, "C1"), "LPR");
    assert_eq!(r.calls().len(), 2);
    assert_eq!(r.core.view().toast, None);

    let (mut f, gw) = fake();
    f.fail_star = Some("C3".into());
    f.fail_star_code = "already_starred";
    let r = start(f, gw).await;
    r.send(star(&["C3"], true));
    r.settle().await;
    assert_eq!(place_of(&r, "C3"), "LST");
    assert_eq!(r.core.view().toast, None);
}

#[tokio::test(start_paused = true)]
async fn sign_out_drops_the_writes_that_wait() {
    let (f, gw, gate) = gated();
    let r = start(f, gw).await;
    r.send(move_to(&["C2"], "LTM"));
    r.send(move_to(&["C2"], "LLA"));
    r.settle().await;
    r.send(Command::SignOut);
    r.settle().await;
    gate.add_permits(5);
    r.settle().await;
    assert_eq!(r.calls().len(), 1);
}

/// A list asked for before a write and answered after it is old: it is read again.
#[tokio::test(start_paused = true)]
async fn an_older_section_list_does_not_undo_a_write() {
    let (mut f, gw) = fake();
    two_listings(&mut f);
    let mut list = f.sections.clone();
    let (later, sections_gate) = (f.later_sections.clone(), f.sections_gate.clone());
    let r = start(f, gw).await;
    let gate = Arc::new(Semaphore::new(0));
    *sections_gate.lock().unwrap() = Some(gate.clone());
    r.send(Command::Refresh);
    r.settle().await;
    r.send(Command::RenameSection {
        id: "LPR".into(),
        name: "Ops".into(),
        emoji: "fire".into(),
    });
    r.send(Command::DeleteSection { id: "LLA".into() });
    r.settle().await;
    // What Slack has now, with a section another client made.
    list[1].name = "Ops".into();
    list[2].next_id = Some("LCH".into());
    list[3] = api_sec("LX", "Extra", ApiSectionKind::Standard, None, &[]);
    *later.lock().unwrap() = Some(list);
    gate.add_permits(1);
    r.settle().await;
    let now = ["Starred", "Ops", "Team", "Channels"];
    assert_eq!(titles(&r.core.view()), now, "the old answer");
    gate.add_permits(1);
    let v = r.until(|v| titles(v).contains(&"Extra")).await;
    assert_eq!(titles(&v)[..3], now[..3]);
    assert!(!titles(&v).contains(&"Later"));
}

/// A list asked for after a star, an unstar or a move, and answered before Slack took it. It
/// arrives while the write is on its way, or after.
#[tokio::test(start_paused = true)]
async fn a_section_list_from_during_a_write_does_not_undo_it() {
    let cases = [
        (star(&["C2"], true), "C2", 1, 0),
        (star(&["D1"], false), "D1", 0, 5),
        (move_to(&["C2"], "LTM"), "C2", 1, 2),
    ];
    for (cmd, id, from, to) in cases {
        for list_first in [true, false] {
            let (f, gw, gate) = gated();
            let mut list = f.sections.clone();
            let home = list[to].id.clone();
            let (later, sections_gate) = (f.later_sections.clone(), f.sections_gate.clone());
            let r = start(f, gw).await;
            let answer = Arc::new(Semaphore::new(0));
            *sections_gate.lock().unwrap() = Some(answer.clone());
            r.send(cmd.clone());
            r.until(|v| section_of(v, id).as_ref() == Some(&home)).await;
            r.send(Command::Refresh);
            r.settle().await;
            // What Slack has once it took the write, with a section another client made.
            list[from].channel_ids.retain(|c| c != id);
            list[to].channel_ids.push(id.into());
            list[3].name = "Extra".into();
            *later.lock().unwrap() = Some(list);
            let steps = [&answer, &gate];
            for i in if list_first { [0, 1] } else { [1, 0] } {
                steps[i].add_permits(if i == 0 { 1 } else { 5 });
                r.settle().await;
                assert_eq!(place_of(&r, id), home, "{cmd:?}, list first: {list_first}");
            }
            answer.add_permits(1);
            r.until(|v| titles(v).contains(&"Extra")).await;
            assert_eq!(place_of(&r, id), home, "{cmd:?}, list first: {list_first}");
        }
    }
}

fn rename(name: &str, emoji: &str) -> Command {
    Command::RenameSection {
        id: "LPR".into(),
        name: name.into(),
        emoji: emoji.into(),
    }
}

/// Name and emoji the sidebar shows for Projects, `None` without the section.
fn look(r: &Run) -> Option<(String, String)> {
    let v = r.core.view();
    let s = v.sections.iter().find(|s| s.id == "LPR")?;
    Some((s.title.clone(), s.emoji.clone().unwrap_or_default()))
}

fn named(name: &str, emoji: &str) -> Option<(String, String)> {
    Some((name.into(), emoji.into()))
}

/// Another client's or our own change of the section, as Slack reports it.
fn renamed(name: Option<&str>, emoji: Option<&str>) -> Event {
    Event::SectionUpserted {
        id: "LPR".into(),
        name: name.map(Into::into),
        emoji: emoji.map(Into::into),
        kind: None,
        next_id: None,
        last_update: None,
    }
}

#[tokio::test(start_paused = true)]
async fn refused_renames_end_on_what_slack_holds() {
    for (first_ok, elsewhere) in [(false, false), (false, true), (true, false), (true, true)] {
        let case = format!("first taken: {first_ok}, changed elsewhere: {elsewhere}");
        let (f, gw, gate) = gated();
        let fail = f.fail.clone();
        fail.store(!first_ok, Ordering::SeqCst);
        let r = start(f, gw).await;
        r.send(rename("Ops", "rocket"));
        r.send(rename("Ops", "fire"));
        r.settle().await;
        gate.add_permits(1);
        r.settle().await;
        assert_eq!(look(&r), named("Ops", "fire"), "{case}");
        if elsewhere {
            r.event(renamed(None, Some("tada")));
            r.settle().await;
            assert_eq!(look(&r), named("Ops", "fire"), "{case}");
        }
        fail.store(true, Ordering::SeqCst);
        gate.add_permits(1);
        r.settle().await;
        let name = if first_ok { "Ops" } else { "Projects" };
        let emoji = if elsewhere { "tada" } else { "rocket" };
        assert_eq!(look(&r), named(name, emoji), "{case}");
        assert_eq!(r.calls().len(), 2, "{case}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_refused_delete_puts_back_the_name_slack_holds() {
    for first_ok in [false, true] {
        let (f, gw, gate) = gated();
        let fail = f.fail.clone();
        fail.store(!first_ok, Ordering::SeqCst);
        let r = start(f, gw).await;
        r.send(rename("Ops", "fire"));
        r.send(Command::DeleteSection { id: "LPR".into() });
        r.settle().await;
        gate.add_permits(1);
        r.settle().await;
        if first_ok {
            // Its own event does not bring the section back.
            r.event(renamed(Some("Ops"), Some("fire")));
            r.settle().await;
        }
        assert_eq!(look(&r), None, "first taken: {first_ok}");
        fail.store(true, Ordering::SeqCst);
        gate.add_permits(1);
        r.settle().await;
        let now = if first_ok {
            named("Ops", "fire")
        } else {
            named("Projects", "rocket")
        };
        assert_eq!(look(&r), now, "first taken: {first_ok}");
        assert_eq!(titles(&r.core.view())[2..], ["Team", "Later", "Channels"]);
    }
}

/// Slack's events come in the order it applied the renames, here all before our answer.
#[tokio::test(start_paused = true)]
async fn an_accepted_rename_ends_on_the_last_name_slack_took() {
    let cases: [(&[&str], &str); 3] = [
        (&["Ops", "Infra"], "Infra"),
        (&["Infra", "Ops"], "Ops"),
        (&["Infra"], "Ops"),
    ];
    for (heard, last) in cases {
        let file = File::new(&format!("rename-heard-{}", heard.concat()));
        let (f, gw, gate) = gated();
        let r = start_on(file.open(), f, gw).await;
        r.send(rename("Ops", "fire"));
        r.settle().await;
        assert_eq!(r.calls().len(), 1, "on its way");
        for name in heard {
            r.event(renamed(Some(name), Some("fire")));
        }
        r.settle().await;
        assert_eq!(look(&r), named("Ops", "fire"), "{heard:?}");
        gate.add_permits(1);
        r.settle().await;
        assert_eq!(look(&r), named(last, "fire"), "{heard:?}");
        let cached = file.open().sections().unwrap();
        let s = cached.iter().find(|s| s.id == "LPR").unwrap();
        assert_eq!(s.name, last, "cached, {heard:?}");
    }
}
