//! The demo's dialogs (#103), opened by id as `RUSTY_SLACK_DEMO_OPEN` does, through the normal
//! core loop. Paused tokio time, no network.

use slack_core::dialogs::view_data::{DialogRow, DialogView, InputField, InputRow, Phase};
use slack_core::interact::control::{Control, Kind};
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
        ("dialog-long", Phase::Ready),
        ("dialog-message", Phase::Ready),
        ("dialog-controls", Phase::Ready),
        ("dialog-second", Phase::Ready),
        (
            "dialog-no-load",
            Phase::Failed("This form could not be loaded.".into()),
        ),
    ] {
        let core = open(id).await;
        let d = dialog(&core);
        assert_eq!(d.phase, phase, "{id}");
        assert_eq!(d.first_error.is_some(), id == "dialog-errors", "{id}");
        let empty = ["dialog-loading", "dialog-no-load"].contains(&id);
        assert_eq!(d.rows.is_empty(), empty, "{id}");
        assert_eq!(d.depth, 1 + usize::from(id == "dialog-second"), "{id}");
        let sends = !["dialog-message", "dialog-no-load"].contains(&id);
        assert_eq!(d.submit.is_some(), sends, "{id}");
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
        count: 1,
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

/// The control of the dialog labelled `label`, in a field or outside one.
fn control(d: &DialogView, label: &str) -> Control {
    let found = d.rows.iter().find_map(|r| match r {
        DialogRow::Input(i) => match &i.field {
            InputField::Control(c) if i.label == label => Some((**c).clone()),
            _ => None,
        },
        DialogRow::Controls(list) => list.iter().find(|c| c.label == label).cloned(),
        DialogRow::Section { accessory, .. } => {
            (accessory.label == label).then(|| (**accessory).clone())
        }
        _ => None,
    });
    found.expect(label)
}

fn use_it(core: &Core, c: Control, choice: Choice) {
    core.send(Command::UseControl {
        id: c.id.unwrap(),
        stamp: c.stamp.unwrap(),
        choice,
    });
}

/// The control of #app-controls labelled `label`, and the line under its message.
fn in_channel(core: &Core, label: &str) -> (Control, Option<String>) {
    let v = core.view();
    for m in &v.messages {
        let lists = m.blocks.iter().filter_map(|b| match b {
            BlockRow::Actions(list) => Some(list),
            _ => None,
        });
        let Some(c) = lists.flatten().find(|c| c.control.label == label) else {
            continue;
        };
        let line = match m.blocks.last() {
            Some(BlockRow::Context(items)) => match &items[..] {
                [ContextItem::Text(spans)] => Some(
                    spans
                        .iter()
                        .map(|s| match s {
                            Span::Text { text, .. } => text.clone(),
                            s => panic!("{s:?}"),
                        })
                        .collect(),
                ),
                _ => None,
            },
            _ => None,
        };
        return ((*c.control).clone(), line);
    }
    panic!("{label}")
}

#[tokio::test(start_paused = true)]
async fn the_button_opens_the_form_and_its_message_says_what_was_sent() {
    let core = open("CDEMOAPP").await;
    let (button, said) = in_channel(&core, "Book a room");
    assert_eq!(said, None);
    use_it(&core, button, Choice::Press);
    wait().await;
    let key = dialog(&core).key;
    core.send(Command::SubmitDialog { key });
    wait().await;
    assert!(core.view().dialog.is_none());
    // The day's text depends on the year the test runs in.
    let said = in_channel(&core, "Book a room").1.expect("a line");
    assert!(said.starts_with("Booked Lighthouse on "), "{said}");
    assert!(said.ends_with(": Quarterly planning"), "{said}");
}

#[tokio::test(start_paused = true)]
async fn a_reporting_control_in_a_dialog_gets_an_ok() {
    let core = open("dialog-controls").await;
    let d = dialog(&core);
    assert!(input(&d, "Told at once").reports);
    assert!(!input(&d, "Told on submit").reports);
    for (label, choice) in [
        ("Told at once", Choice::Options(vec![OptionKey::Own(1)])),
        ("Check the room", Choice::Press),
    ] {
        use_it(&core, control(&dialog(&core), label), choice);
        wait().await;
        assert!(core.view().toast.is_none(), "{label}");
        // A button the app leaves unanswered waits a little longer.
        wait().await;
        assert!(!control(&dialog(&core), label).busy, "{label}");
    }
}

#[tokio::test(start_paused = true)]
async fn one_form_holds_every_family() {
    let core = open("dialog-controls").await;
    let d = dialog(&core);
    let mut kinds = Vec::new();
    for r in &d.rows {
        match r {
            DialogRow::Input(i) => match &i.field {
                InputField::Control(c) => kinds.push(c.kind),
                InputField::Unsupported(_) => panic!("{}", i.label),
                InputField::Text(_) => {}
            },
            DialogRow::Controls(list) => kinds.extend(list.iter().map(|c| c.kind)),
            DialogRow::Section { accessory, .. } => kinds.push(accessory.kind),
            _ => {}
        }
    }
    for kind in [
        Kind::Button,
        Kind::Overflow,
        Kind::Date,
        Kind::Time,
        Kind::DateTime,
        Kind::Checkboxes,
        Kind::Radios,
    ] {
        assert!(kinds.contains(&kind), "{kind:?}");
    }
    for (several, searched) in [(false, false), (false, true), (true, false), (true, true)] {
        assert!(
            kinds
                .iter()
                .any(|k| matches!(k, Kind::Menu { multi, search, .. }
                if *multi == several && search.is_some() == searched)),
            "{several} {searched}"
        );
    }
    // Optional ones, filled, can be emptied.
    assert!(input(&d, "Backup room").can_clear && input(&d, "Reminder day").can_clear);
    use_it(&core, control(&d, "Add a guest"), Choice::Press);
    wait().await;
    assert_eq!(dialog(&core).depth, 2);
}
