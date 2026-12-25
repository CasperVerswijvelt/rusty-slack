//! Text files and PDFs where the files lists and the message layouts meet: the "Files and links"
//! tab, the compact layout, a hidden message box and a file deleted while open. Headless, on
//! demo data.

use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{ChannelTab, Command, PdfCommand, TextFilesCommand, TextLoad, ViewStatus};
use std::sync::Arc;

use crate::support;
use support::{click, demo_runtime_keys, focused_key, has_key, hover, info, press, settle, wait};

/// The demo's snippet and 50 page handbook, in the DM with Grace.
const SNIPPET: &str = "FDEMOTEXT1";
const PDF: &str = "FDEMOPDF1";

fn dm() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(ui::poll);
    click(&mut rt, "DDEMO2");
    wait(&mut rt, "the DM", |s| {
        s.view_state().selected.as_deref() == Some("DDEMO2") && !s.view_state().messages.is_empty()
    });
    rt
}

/// The DM's "Files and links" tab, PDFs drawn here or not by the system.
fn tab() -> Runtime<State> {
    let mut rt = dm();
    click(&mut rt, "header-tab-files");
    wait(&mut rt, "the files", |s| {
        let v = s.view_state();
        v.channel_tab == ChannelTab::Files
            && (v.channel_files.as_ref()).is_some_and(|f| f.status == ViewStatus::Ready)
    });
    rt.state.edit_view(|v| v.can_view_pdf = true);
    rt.invalidate();
    settle(&mut rt);
    rt
}

fn text_ready(s: &State) -> bool {
    (s.view_state().text_view.as_ref()).is_some_and(|t| matches!(t.load, TextLoad::Ready(_)))
}

fn disabled(rt: &Runtime<State>, key: &str) -> bool {
    info(rt, key).unwrap_or_else(|| panic!("no {key}")).disabled
}

fn asked(rt: &Runtime<State>, want: &Command) -> bool {
    rt.state.sent_commands().contains(want)
}

fn opens(id: &str) -> [Command; 2] {
    [
        Command::TextFiles(TextFilesCommand::Open {
            file_id: id.into(),
            message: None,
        }),
        Command::Pdf(PdfCommand::Open {
            file_id: id.into(),
            message: None,
        }),
    ]
}

fn escape(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

#[test]
fn a_text_row_of_the_tab_opens_large_and_gets_the_focus_back() {
    let mut rt = tab();
    let row = format!("file-row-{SNIPPET}");
    click(&mut rt, &row);
    wait(&mut rt, "the text", text_ready);
    assert_eq!(rt.state.viewer_file(), Some(SNIPPET));
    assert!(asked(&rt, &opens(SNIPPET)[0]));
    escape(&mut rt);
    assert_eq!(focused_key(&rt), Some(row));
}

#[test]
fn a_pdf_row_of_the_tab_opens_large_and_so_does_its_menu() {
    let mut rt = tab();
    let row = format!("file-row-{PDF}");
    click(&mut rt, &row);
    assert_eq!(rt.state.viewer_file(), Some(PDF));
    assert!(asked(&rt, &opens(PDF)[1]));
    escape(&mut rt);
    assert_eq!(focused_key(&rt), Some(row.clone()));
    hover(&mut rt, &row);
    click(&mut rt, &format!("{row}-more"));
    settle(&mut rt);
    click(&mut rt, "row-action-open");
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(PDF));
}

#[test]
fn a_file_deleted_while_open_leaves_no_control_that_does_nothing() {
    let mut rt = tab();
    click(&mut rt, &format!("file-row-{SNIPPET}"));
    wait(&mut rt, "the text", text_ready);
    rt.state.edit_view(|v| v.can_download = true);
    rt.invalidate();
    settle(&mut rt);
    assert!(!disabled(&rt, "viewer-download"));
    rt.state
        .edit_view(|v| v.deleted_files = Arc::new([SNIPPET.to_string()].into()));
    rt.invalidate();
    settle(&mut rt);
    assert!(has_key(&rt, "text-row-0"), "the text stays");
    assert!(disabled(&rt, "viewer-download"));
    assert!(!disabled(&rt, "viewer-copy-all"));
    click(&mut rt, "viewer-more");
    settle(&mut rt);
    assert!(disabled(&rt, "viewer-menu-copy"));
    escape(&mut rt);
    escape(&mut rt);
    assert_eq!(rt.state.viewer_file(), None);
}

#[test]
fn a_compact_message_has_the_text_card() {
    let mut rt = dm();
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    click(&mut rt, "prefs-nav-messages");
    settle(&mut rt);
    click(&mut rt, "prefs-layout-compact");
    settle(&mut rt);
    escape(&mut rt);
    assert!(has_key(&rt, "compact-time"), "compact rows");
    assert!(has_key(&rt, &format!("snippet-box-{SNIPPET}")));
    click(&mut rt, &format!("file-open-{SNIPPET}"));
    wait(&mut rt, "the text", text_ready);
    escape(&mut rt);
    assert_eq!(focused_key(&rt), Some(format!("file-open-{SNIPPET}")));
}

#[test]
fn the_snippet_shortcut_does_nothing_while_the_tab_hides_the_box() {
    let mut rt = dm();
    let primary = if cfg!(target_os = "macos") {
        Mods::CMD
    } else {
        Mods::CTRL
    };
    let shortcut = |rt: &mut Runtime<State>| {
        press(rt, Key::Enter, primary.union(Mods::SHIFT));
        settle(rt);
    };
    click(&mut rt, "composer-input");
    shortcut(&mut rt);
    assert!(has_key(&rt, "snippet-dialog"));
    escape(&mut rt);
    assert!(!has_key(&rt, "snippet-dialog"));
    click(&mut rt, "header-tab-files");
    wait(&mut rt, "the tab", |s| {
        s.view_state().channel_tab == ChannelTab::Files
    });
    settle(&mut rt);
    shortcut(&mut rt);
    assert!(!has_key(&rt, "snippet-dialog"));
}
