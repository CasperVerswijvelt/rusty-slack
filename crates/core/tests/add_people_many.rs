//! "Add people" from a pasted list or a user group, on the demo. Paused tokio time, no network.

use slack_core::*;
use std::time::Duration;

/// Private: you, ada, grace and linus.
const CHANNEL: &str = "CDEMOENG";

async fn ask(core: &Core, from: ManyFrom, seq: u64) -> PeopleMany {
    core.send(Command::AddPeopleMany(AddMany {
        conversation: CHANNEL.into(),
        from,
        picked: Vec::new(),
        seq,
    }));
    tokio::time::sleep(Duration::from_secs(5)).await;
    let found = core.view().add_people_many.clone().expect("an answer");
    assert_eq!(found.seq, seq);
    found
}

#[tokio::test(start_paused = true)]
async fn emails_names_and_groups_leave_members_out() {
    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, || {});
    core.send(Command::OpenChannel(CHANNEL.into()));
    core.send(Command::OpenDetails {
        conversation: CHANNEL.into(),
        tab: DetailsTab::Members,
    });
    tokio::time::sleep(Duration::from_secs(5)).await;
    let text = "ken@example.com, Maggie, grace, nobody@example.com, zed";
    let found = ask(&core, ManyFrom::List(text.into()), 1).await;
    let ids: Vec<&str> = found.added.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["UDEMO5", "UDEMO4"]);
    assert_eq!(found.rest, "nobody@example.com, zed");
    assert!(found.line.ends_with("Already in this channel: grace."));
    let found = ask(&core, ManyFrom::Group("SDEMODSN".into()), 2).await;
    assert!(found.added.is_empty());
    assert_eq!(
        found.line,
        "Everyone in @design is already in this channel."
    );
}
