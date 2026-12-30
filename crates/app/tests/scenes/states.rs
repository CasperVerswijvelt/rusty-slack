//! States a message and the list get into: a long card opened, the unread bar, a file being
//! downloaded and one that failed.

use super::shell::design_file_card;
use super::support::{self, settle, wait};
use rune::Runtime;
use rusty_slack::ui::{self, State};
use slack_core::{AttachmentKind, AttachmentRow, DownloadState, Span, TextStyle};
use std::sync::Arc;

/// The last message with a long attachment, after "Show more".
pub fn attachment_opened(rt: &mut Runtime<State>) {
    let card = AttachmentRow {
        id: 1,
        kind: AttachmentKind::Bot,
        bar_color: None,
        pretext: Vec::new(),
        service: None,
        author: None,
        title: None,
        text: vec![Span::Text {
            text: ["line"; 12].join("\n"),
            style: TextStyle::default(),
        }],
        text_long: true,
        fields: Vec::new(),
        image: None,
        thumb: None,
        footer: None,
        footer_icon: None,
        time_label: None,
        can_hide: false,
        forward: None,
        blocks: Vec::new(),
        picture: None,
    };
    let mut ts = String::new();
    rt.state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().expect("a message"));
        ts = m.ts.clone();
        m.attachments = vec![card];
    });
    rt.invalidate();
    settle(rt);
    rt.click(&format!("show-more-{ts}-1"));
    settle(rt);
}

pub fn unread_bar(rt: &mut Runtime<State>) {
    rt.state.open_channel("CDEMOFIRE");
    wait(rt, "the bar", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOFIRE")
            && s.view_state().unread_bar.is_some()
    });
    settle(rt);
}

fn download(rt: &mut Runtime<State>, state: DownloadState) {
    design_file_card(rt);
    let ids: Vec<String> = (rt.state.view_state().messages.iter())
        .flat_map(|m| m.files.iter())
        .filter(|f| f.preview.is_none())
        .map(|f| f.id.clone())
        .collect();
    rt.state.edit_view(|v| {
        v.can_download = true;
        for id in ids {
            v.downloads.insert(id, state.clone());
        }
    });
    rt.invalidate();
    settle(rt);
}

pub fn downloading(rt: &mut Runtime<State>) {
    download(rt, DownloadState::Running);
}

pub fn download_failed(rt: &mut Runtime<State>) {
    download(rt, DownloadState::Failed);
}

/// `view`, one arrow down: the keyed row is marked.
pub fn keyed(rt: &mut Runtime<State>, view: fn(&mut Runtime<State>)) {
    view(rt);
    rt.on_key = Some(ui::on_key);
    support::press(rt, rune::Key::Down, rune::Mods::NONE);
    support::settle(rt);
    assert!(support::has_key(rt, "focus-bar"), "no keyed row");
}
