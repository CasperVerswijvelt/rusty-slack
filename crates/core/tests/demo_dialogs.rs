//! The demo's dialogs (#103), opened by id as `RUSTY_SLACK_DEMO_OPEN` does, through the normal
//! core loop. Paused tokio time, no network.

use slack_core::dialogs::view_data::{DialogRow, DialogView, InputField, InputRow, Phase};
use slack_core::interact::{Choice, OptionKey};
use slack_core::*;
use std::sync::Arc;
use std::time::Duration;

async fn open(id: &str) -> Core {
    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, || {});
    core.send(Command::OpenChannel(id.into()));
    wait().await;
    core
}

async fn wait() {
    tokio::time::sleep(Duration::from_secs(5)).await;
}

fn dialog(core: &Core) -> Arc<DialogView> {
    core.view().dialog.clone().expect("an open dialog")
}

fn input(d: &DialogView, label: &str) -> InputRow {
    let mut inputs = d.rows.iter().filter_map(|r| match r {
        DialogRow::Input(i) => Some((**i).clone()),
        _ => None,
    });
    inputs.find(|i| i.label == label).expect(label)
}

#[tokio::test(start_paused = true)]
async fn each_state_opens_by_its_id() {
    let failed = Phase::Failed("The app didn't respond".into());
    for (id, phase) in [
        ("dialog-form", Phase::Ready),
        ("dialog-errors", Phase::Ready),
        ("dialog-submitting", Phase::Submitting),
        ("dialog-loading", Phase::Loading),
        ("dialog-failed", failed),
    ] {
        let core = open(id).await;
        let d = dialog(&core);
        assert_eq!(d.phase, phase, "{id}");
        assert_eq!(d.first_error.is_some(), id == "dialog-errors", "{id}");
        assert_eq!(d.rows.is_empty(), id == "dialog-loading", "{id}");
        assert_eq!(core.pending_loads(), 0, "a snap of {id} waits for it only");
    }
    assert!(open("dialog-other").await.view().dialog.is_none());
}

#[tokio::test(start_paused = true)]
async fn the_form_submits_after_the_app_refused_a_room() {
    let core = open("dialog-form").await;
    let submit = |core: &Core| {
        let key = dialog(core).key;
        core.send(Command::SubmitDialog { key });
    };
    let InputField::Text(title) = input(&dialog(&core), "Title").field else {
        panic!("no text field");
    };
    core.send(Command::SetDialogText {
        id: title.id,
        text: "Planning".into(),
    });
    for (room, taken) in [(0, true), (1, false)] {
        wait().await;
        let InputField::Control(c) = input(&dialog(&core), "Room").field else {
            panic!("no menu");
        };
        core.send(Command::UseControl {
            id: c.id.unwrap(),
            stamp: c.stamp.unwrap(),
            choice: Choice::Options(vec![OptionKey::Own(room)]),
        });
        wait().await;
        submit(&core);
        wait().await;
        assert_eq!(core.view().dialog.is_some(), taken);
        if taken {
            assert!(input(&dialog(&core), "Room").error.is_some());
        }
    }
}
