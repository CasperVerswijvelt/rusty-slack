//! Custom emoji: the `emoji_changed` event, reads that cross it, and adding one.

use crate::realtime_support::*;
use slack_api::{EmojiChange, EmojiValue};
use slack_core::Command;

const URL: &str = "https://emoji.slack-edge.com/T1/a/1.png";

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|&(n, v)| (n.to_string(), v.to_string()))
        .collect()
}

fn set_of(list: &[(&str, &str)]) -> CustomEmoji {
    CustomEmoji::from_pairs(pairs(list))
}

fn has(v: &ViewState, name: &str) -> bool {
    v.custom_emoji.named(name).is_some()
}

fn reads(calls: &Mutex<Vec<String>>) -> usize {
    let calls = calls.lock().unwrap();
    calls.iter().filter(|c| *c == "emoji.list").count()
}

fn adds(calls: &Mutex<Vec<String>>) -> Vec<String> {
    let calls = calls.lock().unwrap();
    let adds = calls.iter().filter(|c| c.starts_with("emoji_add"));
    adds.cloned().collect()
}

fn add(name: &str, value: &str) -> Event {
    Event::EmojiChanged(EmojiChange::Add {
        name: name.into(),
        value: EmojiValue::from(value.to_string()),
    })
}

/// Starts with `list` as the team's emoji, already applied.
async fn start_with(f: Fake, gw: UnboundedSender<GatewayEvent>, list: &[(&str, &str)]) -> Run {
    *f.emoji.lock().unwrap() = Some(pairs(list));
    let run = start(f, gw).await;
    run.until(|v| *v.custom_emoji == set_of(list)).await;
    run
}

#[tokio::test(start_paused = true)]
async fn events_change_the_set_and_take_aliases_along() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    let first = [
        ("aa1", URL),
        ("bb1", "alias:aa1"),
        ("cc1", "alias:bb1"),
        ("dd1", URL),
        ("ee1", "alias:dd1"),
    ];
    let run = start_with(f, gw, &first).await;

    let tokened = format!("{URL}?t=file-token");
    run.event(add("fresh", &tokened));
    let v = run.until(|v| has(v, "fresh")).await;
    assert_eq!(
        v.custom_emoji.resolve("fresh"),
        Some(CustomTarget::Image(MediaKey(URL.into())))
    );

    run.event(Event::EmojiChanged(EmojiChange::Rename {
        old_name: "dd1".into(),
        new_name: "zz1".into(),
        value: None,
    }));
    let v = run.until(|v| has(v, "zz1")).await;
    assert!(!has(&v, "dd1"));
    assert!(has(&v, "ee1"), "the alias follows");

    run.event(Event::EmojiChanged(EmojiChange::Remove {
        names: vec!["aa1".into()],
    }));
    let v = run.until(|v| !has(v, "aa1")).await;
    assert_eq!(
        *v.custom_emoji,
        set_of(&[("ee1", "alias:zz1"), ("fresh", URL), ("zz1", URL)])
    );
    assert_eq!(reads(&calls), 1, "no event needed a read");
}

#[tokio::test(start_paused = true)]
async fn what_cannot_be_applied_reads_the_list_again() {
    let (f, gw) = fake();
    let (list, calls) = (f.emoji.clone(), f.calls.clone());
    let run = start_with(f, gw, &[("aa1", URL)]).await;
    *list.lock().unwrap() = Some(pairs(&[("bb1", URL)]));
    run.event(Event::EmojiChanged(EmojiChange::Reload));
    run.until(|v| *v.custom_emoji == set_of(&[("bb1", URL)]))
        .await;

    // A rename of one we do not have, without a value.
    *list.lock().unwrap() = Some(pairs(&[("cc1", URL)]));
    run.event(Event::EmojiChanged(EmojiChange::Rename {
        old_name: "unknown".into(),
        new_name: "cc1".into(),
        value: None,
    }));
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert_eq!(*run.core.view().custom_emoji, set_of(&[("cc1", URL)]));
    assert_eq!(reads(&calls), 3);

    // A gap in the connection may hide events.
    *list.lock().unwrap() = Some(pairs(&[("dd1", URL)]));
    tokio::time::sleep(Duration::from_secs(120)).await;
    reconnect(&run).await;
    run.until(|v| *v.custom_emoji == set_of(&[("dd1", URL)]))
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_list_read_begun_before_an_event_does_not_undo_it() {
    let (f, gw) = fake();
    let (list, gate, calls) = (f.emoji.clone(), f.emoji_gate.clone(), f.calls.clone());
    *list.lock().unwrap() = Some(pairs(&[("old", URL)]));
    hold(&gate);
    let run = start(f, gw).await;
    assert_eq!(reads(&calls), 1);
    run.event(add("fresh", URL));
    run.until(|v| has(v, "fresh")).await;
    *list.lock().unwrap() = Some(pairs(&[("fresh", URL), ("later", URL)]));
    release(&gate);
    run.settle().await;
    let v = run.core.view();
    assert!(
        has(&v, "fresh") && !has(&v, "old"),
        "the old answer dropped"
    );
    run.until(|v| has(v, "later")).await;
    assert_eq!(reads(&calls), 2);
}

#[tokio::test(start_paused = true)]
async fn the_cache_follows_an_event() {
    let dir = std::env::temp_dir().join(format!("slack-core-emoji-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cache.sqlite");
    let store = Store::open(&path).unwrap();
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
    let (f, gw) = fake();
    *f.emoji.lock().unwrap() = Some(pairs(&[("aa1", URL)]));
    let run = start_on(store, f, gw).await;
    run.until(|v| has(v, "aa1")).await;
    run.event(add("fresh", URL));
    run.until(|v| has(v, "fresh")).await;
    drop(run);

    // The next launch cannot read the list.
    let (f, gw) = fake();
    *f.emoji.lock().unwrap() = None;
    let run = start_on(Store::open(&path).unwrap(), f, gw).await;
    assert_eq!(
        *run.core.view().custom_emoji,
        set_of(&[("aa1", URL), ("fresh", URL)])
    );
}

fn add_command(name: &str, what: NewEmoji) -> Command {
    Command::EmojiAdd(EmojiAddCommand::Add {
        name: name.into(),
        what,
    })
}

fn alias(name: &str, target: &str) -> Command {
    add_command(name, NewEmoji::Alias(target.into()))
}

fn phase(v: &ViewState) -> &AddPhase {
    &v.emoji_add.phase
}

fn refused(v: &ViewState) -> bool {
    matches!(phase(v), AddPhase::Refused(_))
}

async fn done(run: &Run, name: &str) -> Arc<ViewState> {
    let done = AddPhase::Done(name.into());
    run.until(|v| *phase(v) == done).await
}

#[tokio::test(start_paused = true)]
async fn an_alias_resolves_to_its_target_or_is_refused() {
    let (mut f, gw) = fake();
    f.emoji_addable = true;
    let calls = f.calls.clone();
    let first = [("cat", URL), ("kitty", "alias:cat"), ("dead", "alias:gone")];
    let run = start_with(f, gw, &first).await;
    assert!(run.core.view().emoji_add.available);

    // Of an alias: the target itself.
    run.send(alias(":Puss:", ":kitty:"));
    let v = done(&run, "puss").await;
    assert_eq!(
        v.custom_emoji.resolve("puss"),
        v.custom_emoji.resolve("cat")
    );
    run.send(alias("yes", "thumbsup"));
    let v = done(&run, "yes").await;
    assert!(v.custom_emoji.named("yes").unwrap().unicode.is_some());
    assert_eq!(
        adds(&calls),
        [
            "emoji_add puss Alias(\"cat\")",
            "emoji_add yes Alias(\"thumbsup\")"
        ]
    );

    // Refused here, nothing sent: no such target, a dead one, a name taken.
    for command in [
        alias("xx1", "gone"),
        alias("xx1", "dead"),
        alias("cat", "yes"),
    ] {
        run.send(Command::EmojiAdd(EmojiAddCommand::Open));
        run.until(|v| *phase(v) == AddPhase::Idle).await;
        run.send(command);
        run.until(refused).await;
    }
    assert_eq!(adds(&calls).len(), 2, "nothing more was sent");
}

#[tokio::test(start_paused = true)]
async fn a_refusal_keeps_the_set_and_says_why_and_busy_takes_no_second() {
    let (mut f, gw) = fake();
    f.emoji_addable = true;
    let (gate, fails) = (f.emoji_add_gate.clone(), f.emoji_add_fails.clone());
    let calls = f.calls.clone();
    let run = start_with(f, gw, &[("aa1", URL)]).await;
    *fails.lock().unwrap() = Some("too_many_emoji".into());
    hold(&gate);
    run.send(alias("mine", "aa1"));
    run.until(|v| *phase(v) == AddPhase::Busy).await;
    run.send(alias("yours", "aa1"));
    run.send(Command::EmojiAdd(EmojiAddCommand::Open));
    run.settle().await;
    assert_eq!(*phase(&run.core.view()), AddPhase::Busy);
    release(&gate);
    let v = run.until(refused).await;
    let why = "Couldn't add the emoji. Slack returned an error: too_many_emoji";
    assert_eq!(*phase(&v), AddPhase::Refused(why.into()));
    assert_eq!(*v.custom_emoji, set_of(&[("aa1", URL)]));
    assert_eq!(v.toast, None);
    assert_eq!(adds(&calls).len(), 1);

    // Closed while busy: the refusal is a toast, a success still lands.
    hold(&gate);
    run.send(alias("mine", "aa1"));
    run.until(|v| *phase(v) == AddPhase::Busy).await;
    run.send(Command::EmojiAdd(EmojiAddCommand::Close));
    release(&gate);
    let v = run.until(|v| v.toast.is_some()).await;
    assert_eq!(v.toast.as_ref().unwrap().text, why);
    assert_eq!(*phase(&v), AddPhase::Idle);

    *fails.lock().unwrap() = None;
    hold(&gate);
    run.send(alias("mine", "aa1"));
    run.until(|v| *phase(v) == AddPhase::Busy).await;
    run.send(Command::EmojiAdd(EmojiAddCommand::Close));
    release(&gate);
    let v = run.until(|v| has(v, "mine")).await;
    assert_eq!(*phase(&v), AddPhase::Idle);

    // Opened again before the answer: it does not close or mark the new dialog.
    hold(&gate);
    run.send(alias("later", "aa1"));
    run.until(|v| *phase(v) == AddPhase::Busy).await;
    run.send(Command::EmojiAdd(EmojiAddCommand::Close));
    run.send(Command::EmojiAdd(EmojiAddCommand::Open));
    release(&gate);
    let v = run.until(|v| has(v, "later")).await;
    run.settle().await;
    assert_eq!(*phase(&v), AddPhase::Idle);
    assert_eq!(*phase(&run.core.view()), AddPhase::Idle);
}

#[tokio::test(start_paused = true)]
async fn where_emoji_cannot_be_added_nothing_is_sent() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    let run = start_with(f, gw, &[("aa1", URL)]).await;
    run.send(alias("mine", "aa1"));
    run.settle().await;
    let v = run.core.view();
    assert!(!v.emoji_add.available);
    assert_eq!(*phase(&v), AddPhase::Idle);
    assert!(adds(&calls).is_empty());
}
