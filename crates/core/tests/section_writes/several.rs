//! Moves of several conversations, the way home, and a section's emoji.

use super::*;

fn move_to(channels: &[&str], section: &str) -> Command {
    Command::MoveToSection {
        channels: channels.iter().map(|c| c.to_string()).collect(),
        section: section.into(),
    }
}

fn move_home(channels: &[&str]) -> Command {
    Command::MoveHome {
        channels: channels.iter().map(|c| c.to_string()).collect(),
    }
}

fn places(v: &ViewState, ids: &[&str]) -> Vec<String> {
    ids.iter().filter_map(|id| section_of(v, id)).collect()
}

#[tokio::test(start_paused = true)]
async fn several_move_in_one_write_and_a_failure_puts_all_back() {
    let (mut f, gw) = fake();
    two_listings(&mut f);
    f.fail.store(true, Ordering::SeqCst);
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    let r = start(f, gw).await;
    let all = ["C2", "C3"];
    // Twice the same one and an unknown one change nothing.
    r.send(move_to(&["C2", "C3", "C2", "CGONE"], "LLA"));
    r.until(|v| places(v, &all) == ["LLA", "LLA"]).await;
    gate.add_permits(1);
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(places(&v, &all), ["LPR", "LCH"]);
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't move 2 conversations. Slack had a problem. Please try again."
    );
    assert_eq!(
        r.calls(),
        [Call::Move {
            insert: pairs(&[("LLA", &all)]),
            remove: pairs(&[("LPR", &["C2"]), ("LTM", &["C2"]), ("LCH", &["C3"]),]),
        }]
    );
}

fn unstar(c: &str) -> Call {
    Call::Star(c.into(), false)
}

/// Slack is not known to take a star off with `bulkUpdate`.
#[tokio::test(start_paused = true)]
async fn leaving_starred_takes_the_star_off_first() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.send(move_home(&["D1"]));
    r.settle().await;
    assert_eq!(places(&r.core.view(), &["D1"]), ["LDM"]);
    assert_eq!(r.calls(), [unstar("D1")], "home needs no more");
    r.send(move_to(&["C1"], "LPR"));
    r.settle().await;
    assert_eq!(places(&r.core.view(), &["C1"]), ["LPR"]);
    let into = Call::Move {
        insert: pairs(&[("LPR", &["C1"])]),
        remove: pairs(&[("LCH", &["C1"])]),
    };
    assert_eq!(r.calls(), [unstar("D1"), unstar("C1"), into]);
    assert_eq!(r.core.view().toast, None);
}

#[tokio::test(start_paused = true)]
async fn a_refused_unstar_puts_that_one_back_and_moves_the_rest() {
    let (mut f, gw) = fake();
    f.fail_star = Some("C1".into());
    let r = start(f, gw).await;
    r.send(move_to(&["C1", "C3"], "LPR"));
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(places(&v, &["C1", "C3"]), ["LST", "LPR"]);
    let toast = v.toast.clone().unwrap();
    assert_eq!(
        toast.text,
        "Couldn't move #general. Slack had a problem. Please try again."
    );
    r.settle().await;
    assert_eq!(r.core.view().toast.as_ref().unwrap().seq, toast.seq);
}

/// The star came off, then the section refused it: the star goes back on.
#[tokio::test(start_paused = true)]
async fn a_refused_move_out_of_starred_gives_the_star_back() {
    let (mut f, gw) = fake();
    let fail = f.fail.clone();
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    let r = start(f, gw).await;
    r.send(move_to(&["C1"], "LPR"));
    r.settle().await;
    gate.add_permits(1);
    r.settle().await;
    // The move waits: it fails, what follows does not.
    fail.store(true, Ordering::SeqCst);
    gate.add_permits(1);
    r.settle().await;
    fail.store(false, Ordering::SeqCst);
    gate.add_permits(1);
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(places(&v, &["C1"]), ["LST"]);
    assert_eq!(r.calls().last(), Some(&Call::Star("C1".into(), true)));
}

#[tokio::test(start_paused = true)]
async fn two_failed_moves_of_one_go_back_to_where_it_was_first() {
    let (mut f, gw) = fake();
    two_listings(&mut f);
    f.fail.store(true, Ordering::SeqCst);
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    let r = start(f, gw).await;
    r.send(move_to(&["C3"], "LPR"));
    r.settle().await;
    r.send(move_to(&["C3"], "LLA"));
    r.settle().await;
    gate.add_permits(1);
    r.settle().await;
    assert_eq!(places(&r.core.view(), &["C3"]), ["LLA"], "moved on");
    gate.add_permits(1);
    r.settle().await;
    assert_eq!(places(&r.core.view(), &["C3"]), ["LCH"]);
}

#[tokio::test(start_paused = true)]
async fn a_failed_move_leaves_what_moved_on_meanwhile() {
    let (mut f, gw) = fake();
    two_listings(&mut f);
    let fail = f.fail.clone();
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    let r = start(f, gw).await;
    r.send(move_to(&["C2", "C3"], "LLA"));
    r.send(move_home(&["C2"]));
    r.settle().await;
    assert_eq!(places(&r.core.view(), &["C2", "C3"]), ["LCH", "LLA"]);
    // The first write fails, the second does not.
    fail.store(true, Ordering::SeqCst);
    gate.add_permits(1);
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(places(&v, &["C2", "C3"]), ["LCH", "LCH"]);
    fail.store(false, Ordering::SeqCst);
    gate.add_permits(1);
    r.settle().await;
    assert_eq!(places(&r.core.view(), &["C2", "C3"]), ["LCH", "LCH"]);
}

#[tokio::test(start_paused = true)]
async fn one_failed_star_of_several_goes_back_alone() {
    let (mut f, gw) = fake();
    f.fail_star = Some("C2".into());
    let r = start(f, gw).await;
    r.send(Command::SetStarred {
        channels: vec!["C2".into(), "C3".into()],
        starred: true,
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(places(&v, &["C2", "C3"]), ["LPR", "LST"]);
    let toast = v.toast.clone().unwrap();
    assert_eq!(
        toast.text,
        "Couldn't star #random. Slack had a problem. Please try again."
    );
    r.settle().await;
    assert_eq!(r.core.view().toast.as_ref().unwrap().seq, toast.seq);
    let star = |c: &str| Call::Star(c.into(), true);
    assert_eq!(r.calls(), [star("C2"), star("C3")]);
}

#[tokio::test(start_paused = true)]
async fn home_is_found_per_conversation() {
    let (mut f, gw) = fake();
    f.bot_dm = true;
    f.sections[1].channel_ids.push("D9".into());
    let r = start(f, gw).await;
    let all = ["C1", "D1", "C2", "D9"];
    assert_eq!(places(&r.core.view(), &all), ["LST", "LST", "LPR", "LPR"]);
    r.send(move_home(&all));
    r.settle().await;
    // Slack's list has no Apps section: that one is only taken out of the others.
    let home = ["LCH", "LDM", "LCH", "recent_apps"];
    assert_eq!(places(&r.core.view(), &all), home);
    let moved = Call::Move {
        insert: pairs(&[("LCH", &["C2"])]),
        remove: pairs(&[("LPR", &["C2", "D9"])]),
    };
    let sent = [unstar("C1"), unstar("D1"), moved];
    assert_eq!(r.calls(), sent);
    // Home already: nothing to send.
    r.send(move_home(&all));
    r.settle().await;
    assert_eq!(r.calls(), sent);
}

#[tokio::test(start_paused = true)]
async fn a_failed_move_home_puts_back_what_no_section_lists() {
    let (mut f, gw) = fake();
    f.bot_dm = true;
    f.fail.store(true, Ordering::SeqCst);
    f.sections[1].channel_ids.push("D9".into());
    let r = start(f, gw).await;
    r.send(move_home(&["D9"]));
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(places(&v, &["D9"]), ["LPR"]);
}

#[tokio::test(start_paused = true)]
async fn a_star_read_during_a_move_out_of_starred_is_dropped() {
    let (mut f, gw) = fake();
    // Slack still has D1 starred: the move below has not reached it.
    f.star_list = Some(vec!["C1".into(), "D1".into()]);
    let (list_gate, write_gate) = (Arc::new(Semaphore::new(0)), Arc::new(Semaphore::new(0)));
    f.list_gate = Some(list_gate.clone());
    f.gate = Some(write_gate.clone());
    let r = start(f, gw).await;
    r.send(move_home(&["D1"]));
    r.settle().await;
    list_gate.add_permits(2);
    r.settle().await;
    assert_eq!(places(&r.core.view(), &["D1"]), ["LDM"]);
}

#[tokio::test(start_paused = true)]
async fn a_new_section_takes_only_the_conversations_still_in_it() {
    let (mut f, gw) = fake();
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    let r = start(f, gw).await;
    r.send(Command::CreateSection {
        name: "Later".into(),
        emoji: String::new(),
        channels: vec!["C1".into(), "C2".into(), "C3".into()],
    });
    r.until(|v| titles(v).contains(&"Later")).await;
    r.send(move_to(&["C3"], "LPR"));
    r.settle().await;
    gate.add_permits(4);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(places(&v, &["C1", "C2", "C3"]), ["LNEW", "LNEW", "LPR"]);
    let into = Call::Move {
        insert: pairs(&[("LNEW", &["C1", "C2"])]),
        remove: pairs(&[("LCH", &["C1"]), ("LPR", &["C2"])]),
    };
    let on = Call::Move {
        insert: pairs(&[("LPR", &["C3"])]),
        remove: pairs(&[("LCH", &["C3"])]),
    };
    assert_eq!(r.calls()[2..], [into, on]);
}

#[tokio::test(start_paused = true)]
async fn a_section_emoji_is_made_changed_and_put_back() {
    let (f, gw) = fake();
    let fail = f.fail.clone();
    let r = start(f, gw).await;
    let look = |v: &ViewState, id: &str| {
        let s = v.sections.iter().find(|s| s.id == id).unwrap();
        (s.title.clone(), s.emoji.clone())
    };
    let is = |name: &str, emoji: Option<&str>| (name.to_string(), emoji.map(str::to_string));
    assert_eq!(
        look(&r.core.view(), "LPR"),
        is("Projects", Some("rocket")),
        "from Slack"
    );
    assert_eq!(look(&r.core.view(), "LCH").1, None);
    r.send(Command::CreateSection {
        name: "Later".into(),
        emoji: ":eyes:".into(),
        channels: Vec::new(),
    });
    let v = r.until(|v| v.sections.iter().any(|s| s.id == "LNEW")).await;
    assert_eq!(look(&v, "LNEW"), is("Later", Some("eyes")));
    let rename = |name: &str, emoji: &str| Command::RenameSection {
        id: "LPR".into(),
        name: name.into(),
        emoji: emoji.into(),
    };
    // The emoji alone; then nothing at all.
    r.send(rename("Projects", "fire"));
    r.send(rename("Projects", "fire"));
    r.settle().await;
    assert_eq!(
        r.calls(),
        [
            Call::Create("Later".into(), "eyes".into()),
            Call::Rename("LPR".into(), "Projects".into(), "fire".into()),
        ]
    );
    // From another client.
    r.event(Event::SectionUpserted {
        id: "LPR".into(),
        name: None,
        emoji: Some("tada".into()),
        kind: None,
        next_id: None,
        last_update: None,
    });
    r.until(|v| look(v, "LPR") == is("Projects", Some("tada")))
        .await;
    fail.store(true, Ordering::SeqCst);
    r.send(rename("Work", ""));
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(look(&v, "LPR"), is("Projects", Some("tada")));
}
