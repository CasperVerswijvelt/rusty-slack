//! Link previews, bot attachments and forwarded cards. Headless, on demo data with attachments
//! put on the last rows.

mod support;
use rune::Runtime;
use rusty_slack::ui::State;
use slack_core::{
    AttachmentKind, AttachmentRow, BlockRow, Command, ControlKind, ControlOption, ControlRow,
    ControlStyle, EphemeralRow, ForwardCard, IconLabel, ImagePreview, MediaKey, Span, TextStyle,
};
use std::sync::Arc;
use support::{channel, demo_state, has_text, hover, info, launch, settle, wait};

fn card(id: i64, kind: AttachmentKind) -> AttachmentRow {
    AttachmentRow {
        id,
        kind,
        bar_color: None,
        pretext: Vec::new(),
        service: Some(IconLabel {
            icon: None,
            name: "Example Blog".into(),
            link: None,
        }),
        author: None,
        title: Some(("Release 2.4".into(), Some("https://example.com/r".into()))),
        text: Vec::new(),
        text_long: false,
        fields: Vec::new(),
        image: Some(ImagePreview {
            key: MediaKey("demo:image-wide".into()),
            display_w: 200,
            display_h: 100,
        }),
        thumb: None,
        footer: None,
        footer_icon: None,
        time_label: None,
        can_hide: false,
        forward: None,
        blocks: Vec::new(),
    }
}

fn forward(channel_id: Option<&str>) -> AttachmentRow {
    let mut a = card(3, AttachmentKind::Forward);
    a.title = None;
    a.image = None;
    a.forward = Some(ForwardCard {
        author: "Ken Thompson".into(),
        avatar: None,
        channel_label: "#engineering".into(),
        time_label: "Nov 30th".into(),
        spans: vec![Span::Text {
            text: "The cache is disposable".into(),
            style: TextStyle::default(),
        }],
        from_thread: false,
        link: Some("https://example.slack.com/archives/C1/p1".into()),
        channel_id: channel_id.map(str::to_string),
        ts: channel_id.map(|_| "1700000000.000100".to_string()),
    });
    a
}

/// The runtime with `rows` put on the last messages (last first); each row's ts is returned.
fn runtime(rows: Vec<Vec<AttachmentRow>>) -> (Runtime<State>, Vec<String>) {
    let mut state = demo_state();
    let mut ts = Vec::new();
    state.edit_view(|v| {
        let n = v.messages.len();
        for (i, a) in rows.into_iter().enumerate() {
            let m = Arc::make_mut(&mut v.messages[n - 1 - i]);
            m.attachments = a;
            ts.push(m.ts.clone());
        }
    });
    let mut rt = launch(state, false);
    settle(&mut rt);
    (rt, ts)
}

#[test]
fn link_unfurl_card_draws_title_and_image() {
    let (rt, ts) = runtime(vec![vec![card(1, AttachmentKind::Unfurl)]]);
    assert!(has_text(&rt, "Release 2.4"), "title");
    assert!(has_text(&rt, "Example Blog"), "service");
    assert!(info(&rt, &format!("title-{}-1", ts[0])).is_some());
    // The image keeps the box core reserved (design units, 1.25 px each), loaded or not.
    let img = info(&rt, &format!("attachment-image-{}-1", ts[0])).expect("image box");
    assert_eq!((img.rect[2].round(), img.rect[3].round()), (250.0, 125.0));
    // The card's left bar is 4 px wide.
    let bar = info(&rt, &format!("bar-{}-1", ts[0])).expect("bar");
    assert_eq!(bar.rect[2].round(), 4.0);
}

#[test]
fn hide_button_only_on_own_unfurl() {
    let mut own = card(1, AttachmentKind::Unfurl);
    own.can_hide = true;
    let other = card(2, AttachmentKind::Unfurl);
    let (mut rt, ts) = runtime(vec![vec![own], vec![other]]);
    let key = |t: &str, id: i64| format!("hide-unfurl-{t}-{id}");
    assert!(info(&rt, &key(&ts[0], 1)).is_some());
    assert!(info(&rt, &key(&ts[1], 2)).is_none());

    hover(&mut rt, &format!("attachment-{}-1", ts[0]));
    settle(&mut rt);
    rt.click(&key(&ts[0], 1));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::HideUnfurl {
            channel: channel(&rt),
            ts: ts[0].clone(),
            attachment_id: 1
        }]
    );
}

#[test]
fn forward_card_view_message_jumps() {
    let (mut rt, ts) = runtime(vec![vec![forward(Some("C1"))], vec![forward(None)]]);
    assert!(has_text(&rt, "Ken Thompson"));
    assert!(has_text(&rt, "Posted in #engineering | Nov 30th |"));
    // Without a known channel the link opens the browser: no command.
    rt.click(&format!("view-message-{}-3", ts[1]));
    assert!(rt.state.sent_commands().is_empty());
    rt.click(&format!("view-message-{}-3", ts[0]));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::JumpToMessage {
            channel: "C1".into(),
            ts: "1700000000.000100".into(),
            thread_ts: None
        }]
    );
}

fn button(label: &str, link: Option<&str>) -> ControlRow {
    ControlRow {
        label: label.into(),
        kind: ControlKind::Button,
        style: ControlStyle::Default,
        link: link.map(str::to_string),
        press: None,
    }
}

#[test]
fn link_button_opens_and_a_disabled_one_does_nothing() {
    let mut state = demo_state();
    let mut ts = String::new();
    state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().unwrap());
        m.blocks = vec![BlockRow::Actions(vec![
            button("Open runbook", Some("https://example.com/runbook")),
            button("Acknowledge", None),
        ])];
        ts = m.ts.clone();
    });
    let mut rt = launch(state, false);
    settle(&mut rt);
    rt.click(&format!("block-m-{ts}-0-control-1"));
    assert!(rt.take_url_requests().is_empty());
    assert!(rt.state.sent_commands().is_empty());
    rt.click(&format!("block-m-{ts}-0-control-0"));
    assert_eq!(rt.take_url_requests(), ["https://example.com/runbook"]);
    assert!(rt.state.sent_commands().is_empty());
}

fn overflow() -> BlockRow {
    BlockRow::Actions(vec![ControlRow {
        label: "More".into(),
        kind: ControlKind::Overflow(vec![ControlOption {
            label: "Runbook".into(),
            link: Some("https://example.com/runbook".into()),
        }]),
        style: ControlStyle::Default,
        link: None,
        press: None,
    }])
}

/// Opens #general and its thread; the root carries an overflow in both panes.
fn thread_with_overflow() -> (rune::Runtime<State>, String) {
    let mut rt = launch(demo_state(), false);
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    let mut v = rt.state.view_state().clone();
    for m in v.messages.iter_mut().filter(|m| m.ts == root) {
        Arc::make_mut(m).blocks = vec![overflow()];
    }
    for m in v
        .thread
        .as_mut()
        .unwrap()
        .rows
        .iter_mut()
        .filter(|m| m.ts == root)
    {
        Arc::make_mut(m).blocks = vec![overflow()];
    }
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    (rt, root)
}

#[test]
fn overflow_menu_opens_at_the_clicked_pane_copy() {
    let (mut rt, root) = thread_with_overflow();
    let key = format!("block-thread-m-{root}-0-control-0");
    let at = info(&rt, &key).expect("the thread copy").rect;
    rt.click(&key);
    settle(&mut rt);
    let opt = info(&rt, &format!("{key}-option-0")).expect("the menu");
    assert!(
        (opt.rect[0] - at[0]).abs() < 40.0,
        "menu at x {} for a control at x {}",
        opt.rect[0],
        at[0]
    );
}

#[test]
fn overflow_menu_closes_with_its_message_or_controls() {
    for drop_message in [true, false] {
        let (mut rt, root) = thread_with_overflow();
        rt.click(&format!("block-m-{root}-0-control-0"));
        settle(&mut rt);
        assert!(rt.state.menu_open());
        let mut v = rt.state.view_state().clone();
        if drop_message {
            v.messages.retain(|m| m.ts != root);
        } else {
            for m in v.messages.iter_mut().filter(|m| m.ts == root) {
                Arc::make_mut(m).blocks.clear();
            }
        }
        rt.state.publish_view(Arc::new(v));
        assert!(
            !rt.state.menu_open(),
            "menu left open (message dropped: {drop_message})"
        );
    }
}

/// An app's ephemeral message is not one of the pane's rows, but its menu belongs to it.
#[test]
fn overflow_menu_of_an_ephemeral_stays_until_the_row_goes() {
    let mut rt = launch(demo_state(), false);
    settle(&mut rt);
    let mut v = rt.state.view_state().clone();
    let mut message = (**v.messages.last().unwrap()).clone();
    message.ts = "1900000000.000100".into();
    message.blocks = vec![overflow()];
    v.ephemerals = vec![EphemeralRow {
        id: 1,
        conversation: v.selected.clone().unwrap(),
        thread: None,
        message,
        rev: 0,
        busy: false,
    }];
    rt.state.publish_view(Arc::new(v.clone()));
    rt.invalidate();
    settle(&mut rt);
    rt.click("block-m-1900000000.000100-0-control-0");
    rt.state.publish_view(Arc::new(v.clone()));
    assert!(rt.state.menu_open());
    v.ephemerals.clear();
    rt.state.publish_view(Arc::new(v));
    assert!(!rt.state.menu_open());
}
