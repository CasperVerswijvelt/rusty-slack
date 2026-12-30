//! The row actions of the Files view: menu, share, and the viewer opened from a list. Headless,
//! on demo data.

use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{
    Command, DemoWorkspace, DownloadState, FileItem, FilesCommand, ShareCommand, Source, ViewBody,
    ViewStatus,
};

use crate::support;
use support::{
    click, demo_runtime_keys, focused_key, has_key, has_text, hover, info, press, settle,
    type_text, wait,
};

fn listed(s: &State) -> bool {
    let v = s.view_state();
    !v.files_bar.loading
        && (v.view.as_ref()).is_some_and(|d| d.files().is_some() && d.state == ViewStatus::Ready)
}

fn files(rt: &Runtime<State>) -> &[FileItem] {
    rt.state
        .view_state()
        .view
        .as_ref()
        .unwrap()
        .files()
        .unwrap()
}

/// The Files view narrowed to type `slug`, and its first file.
fn view_of(slug: &str) -> (Runtime<State>, FileItem) {
    let mut rt = demo_runtime_keys();
    click(&mut rt, "rail-tile-Files");
    wait(&mut rt, "files", listed);
    click(&mut rt, "files-chip-type-open");
    click(&mut rt, &format!("files-type-{slug}"));
    wait(&mut rt, "the type", |s| {
        listed(s) && s.view_state().files_bar.kind.is_some()
    });
    rt.state.edit_view(|v| v.can_download = true);
    rt.invalidate();
    settle(&mut rt);
    let first = files(&rt)[0].clone();
    (rt, first)
}

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    let (x, y) = (r[0] + 40.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    settle(rt);
}

fn open_menu(rt: &mut Runtime<State>, id: &str) {
    hover(rt, &format!("file-row-{id}"));
    click(rt, &format!("file-row-{id}-more"));
    settle(rt);
}

fn disabled(rt: &Runtime<State>, key: &str) -> bool {
    info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .disabled
}

fn sent(rt: &Runtime<State>, f: impl Fn(&Command) -> bool) -> Vec<Command> {
    (rt.state.sent_commands().iter())
        .filter(|c| f(c))
        .cloned()
        .collect()
}

/// Changes the listed file `id`, as core would publish it.
fn change(rt: &mut Runtime<State>, id: &str, f: impl Fn(&mut FileItem)) {
    rt.state.edit_view(|v| {
        let data = std::sync::Arc::make_mut(v.view.as_mut().unwrap());
        let ViewBody::Files(files) = &mut data.body else {
            panic!("not the Files view");
        };
        f(files.iter_mut().find(|x| x.id == id).unwrap());
    });
    rt.invalidate();
    settle(rt);
}

#[test]
fn what_cannot_be_done_is_disabled() {
    let (mut rt, doc) = view_of("google-docs");
    open_menu(&mut rt, &doc.id);
    for key in ["open", "share", "copy", "jump"] {
        assert!(!disabled(&rt, &format!("row-action-{key}")), "{key}");
    }
    // An external file has nothing to download or show on disk.
    for key in ["download", "reveal"] {
        assert!(disabled(&rt, &format!("row-action-{key}")), "{key}");
    }
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    change(&mut rt, &doc.id, |f| {
        f.permalink = None;
        f.can_jump = false;
    });
    right_click(&mut rt, &format!("file-row-{}", doc.id));
    for key in ["open", "share", "copy", "jump"] {
        assert!(disabled(&rt, &format!("row-action-{key}")), "{key}");
    }
    assert!(disabled(&rt, &format!("file-row-{}-share", doc.id)));
}

#[test]
fn share_sends_the_link_with_the_note() {
    // A picture: its row can be pressed, so focused, also while nothing can be downloaded.
    let (mut rt, f) = view_of("images");
    hover(&mut rt, &format!("file-row-{}", f.id));
    click(&mut rt, &format!("file-row-{}-share", f.id));
    wait(&mut rt, "the destinations", |s| {
        !s.view_state().forward_targets.is_empty()
    });
    assert!(has_text(&rt, "Share this file"));
    assert!(has_text(&rt, &f.name));
    let to = rt.state.view_state().forward_targets[0].id.clone();
    rt.click(&format!("forward-target-{to}"));
    settle(&mut rt);
    type_text(&mut rt, "Worth a look");
    rt.click("forward-send");
    settle(&mut rt);
    assert_eq!(
        sent(&rt, |c| matches!(
            c,
            Command::Share(ShareCommand::Link { .. })
        )),
        [Command::Share(ShareCommand::Link {
            to,
            url: f.permalink.clone().unwrap(),
            note: "Worth a look".into(),
        })]
    );
    assert!(!has_key(&rt, "forward-modal"));
    let row = format!("file-row-{}", f.id);
    assert_eq!(focused_key(&rt), Some(row.clone()));
    // Closed without sending too.
    click(&mut rt, &format!("{row}-share"));
    settle(&mut rt);
    assert!(has_key(&rt, "forward-modal"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(row));
}

#[test]
fn a_picture_opens_the_viewer_and_closing_returns_the_focus() {
    let (mut rt, f) = view_of("images");
    let row = format!("file-row-{}", f.id);
    click(&mut rt, &row);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(f.id.as_str()));
    click(&mut rt, "viewer-download");
    assert_eq!(
        sent(&rt, |c| matches!(
            c,
            Command::Files(FilesCommand::DownloadViewFile { .. })
        )),
        [Command::Files(FilesCommand::DownloadViewFile {
            id: f.id.clone()
        })]
    );
    click(&mut rt, "viewer-more");
    settle(&mut rt);
    assert!(!has_key(&rt, "viewer-menu-thread"));
    assert!(!disabled(&rt, "viewer-menu-copy"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), None);
    assert_eq!(focused_key(&rt).as_deref(), Some(row.as_str()));
}

#[test]
fn an_external_file_goes_to_the_browser() {
    let (mut rt, doc) = view_of("google-docs");
    rt.take_url_requests();
    click(&mut rt, &format!("file-row-{}", doc.id));
    let asked = format!("{:?}", rt.take_url_requests());
    assert!(asked.contains(doc.permalink.as_deref().unwrap()), "{asked}");
    assert!(
        sent(&rt, |c| matches!(
            c,
            Command::Files(FilesCommand::DownloadViewFile { .. })
        ))
        .is_empty()
    );
}

#[test]
fn jump_to_message_sends_the_command() {
    let (mut rt, f) = view_of("snippets");
    open_menu(&mut rt, &f.id);
    click(&mut rt, "row-action-jump");
    assert_eq!(
        sent(&rt, |c| matches!(
            c,
            Command::Files(FilesCommand::Jump { .. })
        )),
        [Command::Files(FilesCommand::Jump {
            id: f.id,
            channel: None,
        })]
    );
}

#[test]
fn a_downloaded_file_opens_and_shows_from_the_menu() {
    let (mut rt, f) = view_of("snippets");
    rt.state.edit_view(|v| {
        v.downloads
            .insert(f.id.clone(), slack_core::DownloadState::Done);
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(has_text(&rt, "Downloaded"));
    let label = info(&rt, &format!("file-row-{}", f.id)).unwrap().label;
    assert_eq!(label, Some(f.a11y_label(true, "Downloaded")));
    open_menu(&mut rt, &f.id);
    assert!(disabled(&rt, "row-action-download"));
    assert!(!disabled(&rt, "row-action-open"));
    click(&mut rt, "row-action-reveal");
    assert_eq!(
        sent(&rt, |c| matches!(
            c,
            Command::Files(FilesCommand::OpenDownload { .. })
        )),
        [Command::Files(FilesCommand::OpenDownload {
            file_id: f.id.clone(),
            reveal: true,
        })]
    );
}

#[test]
fn the_keyboard_reaches_the_row_actions() {
    let (mut rt, f) = view_of("snippets");
    let row = format!("file-row-{}", f.id);
    for _ in 0..80 {
        press(&mut rt, Key::Tab, Mods::NONE);
        if focused_key(&rt).as_deref() == Some(row.as_str()) {
            break;
        }
    }
    assert_eq!(focused_key(&rt).as_deref(), Some(row.as_str()));
    for action in ["download", "share", "more"] {
        press(&mut rt, Key::Tab, Mods::NONE);
        assert_eq!(focused_key(&rt), Some(format!("{row}-{action}")));
    }
}

#[test]
fn a_running_download_keeps_the_focus_on_its_own_row() {
    let folder = tempfile::tempdir().unwrap();
    let demo = Source::Demo {
        live: false,
        workspace: DemoWorkspace::Main,
    };
    let downloads = Some(folder.path().to_path_buf());
    let mut state = State::with_downloads(None, Some(demo), chrono_tz::Tz::UTC, downloads);
    state.record_commands();
    let mut rt = support::launch(state, true);
    click(&mut rt, "rail-tile-Files");
    wait(&mut rt, "files", listed);
    // A zip row's press is the download; the other row has the button.
    for (slug, part) in [("archives", ""), ("pdfs", "-download")] {
        click(&mut rt, "files-chip-type-open");
        click(&mut rt, &format!("files-type-{slug}"));
        wait(&mut rt, "the type", |s| {
            listed(s) && s.view_state().files_bar.kind.is_some()
        });
        let id = files(&rt)[0].id.clone();
        let key = format!("file-row-{id}{part}");
        rt.update(|_, tx| tx.focus(key.clone(), true));
        settle(&mut rt);
        rt.state.edit_view(|v| {
            v.downloads.insert(id.clone(), DownloadState::Running);
        });
        rt.invalidate();
        settle(&mut rt);
        assert_eq!(focused_key(&rt), Some(key.clone()), "{slug}");
        let before = rt.state.sent_commands().len();
        support::space(&mut rt);
        assert_eq!(rt.state.sent_commands().len(), before, "{slug}");
    }
}
