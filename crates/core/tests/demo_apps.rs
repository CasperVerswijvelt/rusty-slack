//! #app-controls of the demo (#103): every family of controls through the normal core loop.
//! Paused tokio time, no network.

use slack_core::interact::control::{Control, Kind};
use slack_core::interact::menu::MenuState;
use slack_core::interact::{Choice, OptionKey};
use slack_core::*;
use std::time::Duration;

async fn wait(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

async fn start() -> Core {
    let core = Core::start_demo_in_runtime(
        false,
        DemoWorkspace::Main,
        chrono_tz::Europe::Brussels,
        || {},
    );
    wait(50).await;
    core.send(Command::OpenChannel("CDEMOAPP".into()));
    wait(50).await;
    core
}

/// Each control, with the index of its message.
fn controls(core: &Core) -> Vec<(usize, Control)> {
    let v = core.view();
    let of = |(i, m): (usize, &std::sync::Arc<MessageRow>)| {
        let blocks = m
            .blocks
            .iter()
            .chain(m.attachments.iter().flat_map(|a| &a.blocks));
        let lists = blocks.filter_map(|b| match b {
            BlockRow::Actions(list) => Some(list),
            _ => None,
        });
        let all = lists.flatten().map(|c| (i, (*c.control).clone()));
        all.collect::<Vec<_>>()
    };
    v.messages.iter().enumerate().flat_map(of).collect()
}

fn control(core: &Core, label: &str) -> (usize, Control) {
    let mut all = controls(core).into_iter();
    all.find(|(_, c)| c.label == label).expect(label)
}

/// What the app wrote under message `at`.
fn said(core: &Core, at: usize) -> Option<String> {
    let v = core.view();
    let m = &v.messages[at];
    let footer = m.attachments.first().and_then(|a| a.footer.clone());
    footer.or_else(|| match m.blocks.last() {
        Some(BlockRow::Context(items)) => match &items[..] {
            [ContextItem::Text(spans)] => Some(plain_text(spans)),
            _ => None,
        },
        _ => None,
    })
}

fn plain_text(spans: &[Span]) -> String {
    let word = |s: &Span| match s {
        Span::Text { text, .. } => text.clone(),
        Span::UserMention { name, .. } => name.clone(),
        s => panic!("{s:?}"),
    };
    spans.iter().map(word).collect()
}

async fn use_it(core: &Core, label: &str, choice: Choice) -> usize {
    let (at, c) = control(core, label);
    core.send(Command::UseControl {
        id: c.id.unwrap(),
        stamp: c.stamp.unwrap(),
        choice,
    });
    wait(50).await;
    at
}

fn own(i: usize) -> Choice {
    Choice::Options(vec![OptionKey::Own(i)])
}

#[tokio::test(start_paused = true)]
async fn the_channel_has_every_kind_ready_to_use() {
    let core = start().await;
    let all = controls(&core);
    assert!(
        all.iter()
            .all(|(_, c)| c.enabled && c.kind != Kind::Unsupported)
    );
    let has = |f: &dyn Fn(&Kind) -> bool| all.iter().any(|(_, c)| f(&c.kind));
    for kind in [
        Kind::Button,
        Kind::Overflow,
        Kind::Date,
        Kind::Time,
        Kind::DateTime,
        Kind::Checkboxes,
        Kind::Radios,
    ] {
        assert!(has(&|k| *k == kind), "{kind:?}");
    }
    for several in [false, true] {
        assert!(has(
            &|k| matches!(k, Kind::Menu { multi, search: Some(_), .. } if *multi == several)
        ));
    }
}

/// A use shows its choice, and a moment later the app's edit says what it was. The next use
/// replaces that line.
#[tokio::test(start_paused = true)]
async fn the_app_edits_its_message_to_say_what_was_chosen() {
    let core = start().await;
    let at = use_it(&core, "Approve", Choice::Press).await;
    assert_eq!(said(&core, at), None);
    assert!(control(&core, "Approve").1.busy);
    wait(1000).await;
    assert_eq!(said(&core, at).as_deref(), Some("You pressed Approve"));
    assert!(!control(&core, "Approve").1.busy);

    let person = Choice::Users(vec!["UDEMO1".into()]);
    let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
    for (label, choice) in [
        ("Size", own(1)),
        ("Service", own(3)),
        ("Assignee", person),
        ("Channel", Choice::Channels(vec!["CDEMOAPP".into()])),
        ("Date", Choice::Date(day)),
        ("Choose a date and time", Choice::DateTime(1_797_840_000)),
        // The checkboxes, named after the text above them.
        ("Release checklist", Choice::Cleared),
    ] {
        let at = use_it(&core, label, choice.clone()).await;
        wait(1000).await;
        let c = control(&core, label).1;
        // Still chosen in the edited message, and named by the app.
        let texts = c.selected.map_or_else(Vec::new, |s| s.texts);
        let line = said(&core, at).unwrap();
        if choice == Choice::Cleared {
            assert_eq!((texts.len(), &*line), (0, "You took your choice away"));
        } else {
            let text = texts[0].trim_start_matches(['@', '#']);
            assert!(
                line.starts_with("You chose") && line.contains(text),
                "{line}"
            );
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_older_attachment_answers_too() {
    let core = start().await;
    let at = use_it(&core, "Snooze", own(1)).await;
    wait(1000).await;
    assert_eq!(said(&core, at).as_deref(), Some("You chose Tomorrow"));
    use_it(&core, "Done", Choice::Press).await;
    wait(1000).await;
    assert_eq!(said(&core, at).as_deref(), Some("You pressed Done"));
}

#[tokio::test(start_paused = true)]
async fn the_app_searches_its_options() {
    let core = start().await;
    let search = |label: &str, query: &str| {
        core.send(Command::SearchControlOptions {
            id: control(&core, label).1.id.unwrap(),
            query: query.into(),
        });
    };
    let state = || core.view().control_menu.as_ref().unwrap().state.clone();
    search("City", "o");
    wait(1000).await;
    assert_eq!(state(), MenuState::TooShort(2));
    search("City", "os");
    wait(1000).await;
    let MenuState::Ready(groups) = state() else {
        panic!("{:?}", state());
    };
    let choice = groups[0].rows[0].choice.clone();
    let at = use_it(&core, "City", choice).await;
    wait(1000).await;
    assert_eq!(said(&core, at).as_deref(), Some("You chose Oslo"));
    search("Search", "");
    wait(1000).await;
    assert_eq!(state(), MenuState::Failed);
}

/// One app fails, one never answers: neither edits its message.
#[tokio::test(start_paused = true)]
async fn failing_apps_leave_their_message() {
    let core = start().await;
    let toast = || core.view().toast.as_ref().map(|t| t.text.clone());
    let at = use_it(&core, "Try it", Choice::Press).await;
    assert_eq!(toast().as_deref(), Some("The app didn't respond"));
    assert_eq!(said(&core, at), None);
    let at = use_it(&core, "No answer", Choice::Press).await;
    assert!(control(&core, "No answer").1.busy);
    wait(3500).await;
    assert!(!control(&core, "No answer").1.busy);
    assert!(toast().unwrap().starts_with("No answer yet"));
    assert_eq!(said(&core, at), None);
}
