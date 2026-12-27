//! The thread pane: opening, replying with "Also send", closing and resizing. Headless, on demo
//! data (#general has one thread with three replies, one of them also sent to the channel).

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{State, theme};
use slack_core::{Command, Doc};
use support::{
    count, demo_runtime_keys, emoji_doc, focused_key, has_text, hover, info, press, settle, wait,
};

fn pane_width(rt: &Runtime<State>) -> f32 {
    info(rt, "inspector-pane").map_or(0.0, |e| e.rect[2])
}

/// Opens #general and its thread from the "N replies" label; returns the root's ts.
fn open_thread(rt: &mut Runtime<State>) -> String {
    rt.click("CDEMOGEN");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(rt);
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
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
    settle(rt);
    root
}

#[test]
fn reply_in_thread_on_broadcast_opens_the_parent_thread() {
    let mut rt = demo_runtime_keys();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    let row = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.broadcast)
        .expect("a broadcast row")
        .clone();
    let parent = row.thread_ts.clone().expect("the parent's ts");
    assert_ne!(parent, row.ts);
    hover(&mut rt, &row.ts);
    rt.click(&format!("reply-{}", row.ts));
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::OpenThread {
            channel: "CDEMOGEN".into(),
            ts: parent,
        })
    );
}

#[test]
fn reply_count_opens_thread_pane() {
    let mut rt = demo_runtime_keys();
    let root = open_thread(&mut rt);
    let channel = rt.state.view_state().selected.clone().unwrap();
    assert!(rt.state.sent_commands().contains(&Command::OpenThread {
        channel,
        ts: root.clone()
    }));

    let thread = rt.state.view_state().thread.clone().unwrap();
    assert_eq!(thread.root_ts, root);
    assert!(thread.rows.len() > 1, "root and replies");
    // The pane opened to its default width, with its parts drawn.
    assert_eq!(pane_width(&rt), theme::THREAD_W);
    assert!(has_text(&rt, "Thread") && has_text(&rt, &thread.title));
    for row in &thread.rows {
        assert!(
            info(&rt, &format!("thread-{}", row.ts)).is_some(),
            "row drawn"
        );
    }
    assert!(info(&rt, "thread-composer-input").is_some());
    let label = format!(
        "{}{}",
        thread.broadcast_label,
        thread.broadcast_target.as_deref().unwrap_or_default()
    );
    assert!(has_text(&rt, &label));
    // The composer is focused for the reply.
    let focused = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key);
    assert_eq!(focused.as_deref(), Some("thread-composer-input"));
    // No "Reply in thread" button inside the thread.
    let r = info(&rt, &format!("thread-{}", thread.rows[1].ts))
        .unwrap()
        .rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
    assert!(info(&rt, &format!("thread-reply-{}", thread.rows[1].ts)).is_none());
    assert!(info(&rt, &format!("thread-react-{}", thread.rows[1].ts)).is_some());
}

#[test]
fn reply_with_also_send_broadcasts() {
    let mut rt = demo_runtime_keys();
    let root = open_thread(&mut rt);
    let channel = rt.state.view_state().selected.clone().unwrap();
    let is_send = |c: &Command| matches!(c, Command::SendDoc { .. });

    // Checked: the reply goes to the channel too.
    press(&mut rt, Key::Text("on it".into()), Mods::NONE);
    assert_eq!(rt.state.thread_composer_text(), "on it");
    rt.click("thread-broadcast");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state
            .sent_commands()
            .iter()
            .filter(|c| is_send(c))
            .collect::<Vec<_>>(),
        [&Command::SendDoc {
            conversation: channel.clone(),
            thread: Some(root.clone()),
            doc: Doc::from_mrkdwn("on it"),
            broadcast: true,
        }]
    );
    assert_eq!(rt.state.thread_composer_text(), "");

    // The checkbox resets: the next reply stays in the thread.
    rt.click("thread-composer-input");
    press(&mut rt, Key::Text("and again".into()), Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    let sends: Vec<_> = rt
        .state
        .sent_commands()
        .iter()
        .filter(|c| is_send(c))
        .cloned()
        .collect();
    assert_eq!(sends.len(), 2);
    assert_eq!(
        sends[1],
        Command::SendDoc {
            conversation: channel,
            thread: Some(root),
            doc: Doc::from_mrkdwn("and again"),
            broadcast: false,
        }
    );
}

#[test]
fn close_button_and_cmd_period_close_the_pane() {
    let mut rt = demo_runtime_keys();
    open_thread(&mut rt);
    let is_close = |c: &Command| matches!(c, Command::CloseThread);

    rt.click("thread-close");
    wait(&mut rt, "the thread to close", |s| {
        s.view_state().thread.is_none()
    });
    settle(&mut rt);
    assert_eq!(count(&rt, is_close), 1);
    assert_eq!(pane_width(&rt), 0.0);

    open_thread(&mut rt);
    assert_eq!(pane_width(&rt), theme::THREAD_W);
    press(&mut rt, Key::Command('.'), Mods::CMD);
    wait(&mut rt, "the thread to close", |s| {
        s.view_state().thread.is_none()
    });
    settle(&mut rt);
    assert_eq!(count(&rt, is_close), 2);
    assert_eq!(pane_width(&rt), 0.0);
}

#[test]
fn thread_pane_resize_clamps() {
    let mut rt = demo_runtime_keys();
    open_thread(&mut rt);
    let (x, y) = rt.find("inspector-grip").expect("thread grip");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);

    // Dragging the edge left widens the pane, to its maximum.
    rt.pointer_move(x - 2000.0, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(pane_width(&rt), theme::THREAD_MAX_W);
    rt.pointer_move(x + 2000.0, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(pane_width(&rt), theme::THREAD_MIN_W);
    rt.pointer_up(x, y);
}

#[test]
fn up_in_empty_reply_composer_edits_last_own_reply() {
    let mut rt = demo_runtime_keys();
    open_thread(&mut rt);
    let mut own = String::new();
    rt.state.edit_view(|v| {
        let t = v.thread.as_mut().unwrap();
        let m = std::sync::Arc::make_mut(t.rows.last_mut().unwrap());
        m.is_own = true;
        m.edit_text = Some("my reply".into());
        m.edit_doc = Some(Doc::from_mrkdwn("my reply"));
        own = m.ts.clone();
        t.last_own_ts = Some(own.clone());
    });
    rt.invalidate();
    settle(&mut rt);

    // Plain Up edits it, as Cmd+Up does.
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(own.as_str()));
    assert_eq!(rt.state.edit_field_text(), Some("my reply"));
    assert!(info(&rt, "edit-input").is_some());
    // Enter saves it as an edit of that reply, and the reply field has the focus back.
    press(&mut rt, Key::Text(" too".into()), Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    let channel = rt.state.view_state().selected.clone().unwrap();
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::EditDoc {
            conversation: channel,
            ts: own,
            doc: Doc::from_mrkdwn("my reply too")
        })
    );
    let focused = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key);
    assert_eq!(focused.as_deref(), Some("thread-composer-input"));
}

#[test]
fn composer_emoji_button_inserts_in_the_reply() {
    let mut rt = demo_runtime_keys();
    open_thread(&mut rt);
    // The demo prefills a channel draft: it must stay as it is.
    let channel_draft = rt.state.composer_text().to_string();
    press(&mut rt, Key::Text("ok ".into()), Mods::NONE);
    rt.click("thread-composer-emoji");
    settle(&mut rt);
    press(&mut rt, Key::Text("tada".into()), Mods::NONE);
    let first = slack_core::search_emoji("tada", 1, &Default::default())[0]
        .name
        .clone();
    press(&mut rt, Key::Enter, Mods::NONE);
    // A standard emoji is a pill showing its glyph (D14).
    assert_eq!(rt.state.thread_composer_doc(), emoji_doc("ok ", &first));
    assert_eq!(rt.state.composer_text(), channel_draft);
}

#[test]
fn thread_shift_up_focuses_newest_reply() {
    let mut rt = demo_runtime_keys();
    open_thread(&mut rt);
    let (mut own, mut other) = (String::new(), String::new());
    rt.state.edit_view(|v| {
        let t = v.thread.as_mut().unwrap();
        let n = t.rows.len();
        let m = std::sync::Arc::make_mut(&mut t.rows[n - 1]);
        m.is_own = true;
        m.edit_text = Some("my reply".into());
        m.edit_doc = Some(Doc::from_mrkdwn("my reply"));
        own = m.ts.clone();
        let m = std::sync::Arc::make_mut(&mut t.rows[n - 2]);
        m.is_own = false;
        other = m.ts.clone();
        t.last_own_ts = Some(own.clone());
    });
    rt.invalidate();
    settle(&mut rt);

    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    assert_eq!(rt.state.focused_message(), Some(own.as_str()));
    assert_eq!(rt.state.editing(), None);
    // Up and Down move; T does nothing; E edits a reply of yours.
    press(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.focused_message(), Some(other.as_str()));
    let sent = rt.state.sent_commands().len();
    press(&mut rt, Key::Text("t".into()), Mods::NONE);
    assert_eq!(rt.state.sent_commands().len(), sent);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Text("e".into()), Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(own.as_str()));
    press(&mut rt, Key::Escape, Mods::NONE);
    // Delete asks, R opens the picker for the reply, Down past the newest returns to the composer.
    press(&mut rt, Key::Up, Mods::SHIFT);
    assert_eq!(rt.state.focused_message(), Some(own.as_str()));
    press(&mut rt, Key::Text("r".into()), Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.picker_message(), Some(own.as_str()));
    press(&mut rt, Key::Escape, Mods::NONE);
    press(&mut rt, Key::Up, Mods::SHIFT);
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt);
    assert!(info(&rt, "delete-confirm").is_some());
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Up, Mods::SHIFT);
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.focused_message(), None);
    let focused = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key);
    assert_eq!(focused.as_deref(), Some("thread-composer-input"));
}

#[test]
fn focus_dropped_when_the_thread_changes() {
    let mut rt = demo_runtime_keys();
    open_thread(&mut rt);
    press(&mut rt, Key::Up, Mods::SHIFT);
    assert!(rt.state.focused_message().is_some());
    press(&mut rt, Key::Command('.'), Mods::CMD);
    wait(&mut rt, "the thread to close", |s| {
        s.view_state().thread.is_none()
    });
    settle(&mut rt);
    open_thread(&mut rt);
    // Reopening focuses the composer, which hides a message focus: blur it first.
    press(&mut rt, Key::Tab, Mods::NONE);
    assert_ne!(focused_key(&rt).as_deref(), Some("composer-input"));
    assert_eq!(rt.state.focused_message(), None);
}

#[test]
fn focused_reply_is_scrolled_into_view() {
    let mut rt = demo_runtime_keys();
    let root = open_thread(&mut rt);
    // A thread much longer than the pane.
    rt.state.edit_view(|v| {
        let t = v.thread.as_mut().unwrap();
        let tpl = t.rows.last().unwrap().clone();
        for i in 0..40 {
            let mut m = (*tpl).clone();
            m.ts = format!("1700000{i:03}.000100");
            t.rows.push(std::sync::Arc::new(m));
        }
    });
    rt.invalidate();
    settle(&mut rt);
    let n = rt.state.view_state().thread.as_ref().unwrap().rows.len();
    press(&mut rt, Key::Up, Mods::SHIFT);
    for _ in 1..n {
        press(&mut rt, Key::Up, Mods::NONE);
    }
    settle(&mut rt);
    assert_eq!(rt.state.focused_message(), Some(root.as_str()));
    assert!(
        info(&rt, &format!("thread-{root}")).is_some(),
        "the focused root is not mounted"
    );
}

#[test]
fn clicking_a_reply_notification_opens_the_thread() {
    let mut rt = demo_runtime_keys();
    let root = open_thread(&mut rt);
    // Elsewhere, with no thread open.
    rt.click("CDEMORND");
    wait(&mut rt, "another channel", |s| {
        s.view_state().thread.is_none() && s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    rt.state.notification_clicked("CDEMOGEN", Some(&root));
    wait(&mut rt, "the thread", |s| {
        s.view_state()
            .thread
            .as_ref()
            .is_some_and(|t| t.root_ts == root)
    });
}

/// The bar under the root: who replied, how often and when last.
#[test]
fn the_reply_bar_swaps_its_words_on_hover_and_nothing_moves() {
    let mut rt = demo_runtime_keys();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    let root = (rt.state.view_state().messages.iter())
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    let key = |part: &str| format!("replies-{part}{root}");
    let parts = ["", "count-", "last-", "view-"];
    let rects = |rt: &Runtime<State>| {
        parts.map(|p| info(rt, &key(p)).unwrap_or_else(|| panic!("{p}")).rect)
    };
    let shown = |rt: &Runtime<State>, p: &str| info(rt, &key(p)).unwrap().opacity > 0.5;
    let before = rects(&rt);
    assert!(shown(&rt, "last-") && !shown(&rt, "view-"));

    hover(&mut rt, &key(""));
    settle(&mut rt);
    assert!(!shown(&rt, "last-") && shown(&rt, "view-"));
    assert_eq!(rects(&rt), before);
}

/// In the smallest window, zoomed, the words after the count give way and the count does not.
#[test]
fn a_narrow_column_keeps_the_reply_count_whole() {
    let mut rt = demo_runtime_keys();
    rt.click("CDEMOENG");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    settle(&mut rt);
    // The thread of more repliers than the bar pictures: the widest.
    let root = (rt.state.view_state().messages.iter())
        .max_by_key(|m| m.reply_count)
        .expect("a thread root")
        .ts
        .clone();
    let count = format!("replies-count-{root}");
    let whole = info(&rt, &count).expect("the count").rect[2];
    rt.set_viewport((theme::MIN_WINDOW.0, 1600.0), 1.0);
    while rt.state.zoom_percent() < 150 {
        press(&mut rt, Key::Command('='), Mods::CMD);
    }
    settle(&mut rt);
    let count = info(&rt, &count).expect("the count, zoomed");
    let bar = info(&rt, &format!("replies-{root}")).unwrap().rect;
    assert_eq!(count.rect[2], whole);
    assert!(
        count.rect[0] + count.rect[2] <= bar[0] + bar[2],
        "{count:?} {bar:?}"
    );
}

#[test]
fn closing_a_thread_from_the_dms_view_gives_the_composer_the_focus() {
    let mut rt = demo_runtime_keys();
    rt.click("rail-tile-DMs");
    wait(&mut rt, "the DMs list", |s| s.view_state().side.is_some());
    rt.click("dm-row-DDEMO1");
    wait(&mut rt, "the dm", |s| {
        s.view_state().selected.as_deref() == Some("DDEMO1")
    });
    settle(&mut rt);
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    hover(&mut rt, &ts);
    rt.click(&format!("reply-{ts}"));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    settle(&mut rt);
    support::click_title_bar(&mut rt);
    settle(&mut rt);
    assert_eq!(focused_key(&rt), None);
    support::click(&mut rt, "thread-close");
    wait(&mut rt, "the thread to close", |s| {
        s.view_state().thread.is_none()
    });
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));

    // The same by the shortcut.
    hover(&mut rt, &ts);
    rt.click(&format!("reply-{ts}"));
    wait(&mut rt, "the thread again", |s| {
        s.view_state().thread.is_some()
    });
    settle(&mut rt);
    support::click_title_bar(&mut rt);
    settle(&mut rt);
    assert_eq!(focused_key(&rt), None);
    support::press(&mut rt, Key::Command('.'), support::primary());
    wait(&mut rt, "the thread to close", |s| {
        s.view_state().thread.is_none()
    });
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));

    // And for a full profile.
    let user_id = "UDEMO2".to_string();
    rt.state.send(Command::OpenFullProfile { user_id });
    wait(&mut rt, "the profile", |s| {
        s.view_state().full_profile.is_some()
    });
    settle(&mut rt);
    support::click_title_bar(&mut rt);
    settle(&mut rt);
    assert_eq!(focused_key(&rt), None);
    support::press(&mut rt, Key::Command('.'), support::primary());
    wait(&mut rt, "the profile to close", |s| {
        s.view_state().full_profile.is_none()
    });
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}
