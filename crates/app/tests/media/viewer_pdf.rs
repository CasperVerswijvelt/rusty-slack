//! A PDF in the large view (D13): its pages, keys and buttons, the error, and no view where
//! PDFs are not drawn. Headless, on demo data. The page states are set on the view, so these
//! run on every system.

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, FilesCommand, PdfCommand, PdfPicture, PdfView, ViewStatus};
use std::sync::Arc;

use crate::support;
use support::{
    click, demo_runtime_keys, demo_state, focused_key, has_key, has_text, info, press, settle,
    step, wait,
};

/// The demo's 50 page handbook, in the DM with Grace.
pub(crate) const PDF: &str = "FDEMOPDF1";
/// A 14 page PDF of #design, on the first page of the Files view.
const LISTED: &str = "FDEMO280F";

/// A window tall enough to have that row on screen.
fn files() -> Runtime<State> {
    let mut rt = Runtime::new(
        demo_state(),
        ui::view,
        (1200.0, 1600.0),
        Env::new(true, 1.0),
    );
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    click(&mut rt, "rail-tile-Files");
    wait(&mut rt, "files", |s| {
        (s.view_state().view.as_ref()).is_some_and(|d| d.state == ViewStatus::Ready)
    });
    rt
}

/// The DM with the handbook open, PDFs drawn here or not.
pub(crate) fn dm(can_view: bool) -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    click(&mut rt, "DDEMO2");
    wait(&mut rt, "the DM", |s| {
        s.view_state().selected.as_deref() == Some("DDEMO2") && !s.view_state().messages.is_empty()
    });
    rt.state.edit_view(|v| v.can_view_pdf = can_view);
    rt.invalidate();
    settle(&mut rt);
    rt
}

/// Sets what core says of the open PDF.
pub(crate) fn show(rt: &mut Runtime<State>, page: u32, pages: u32, error: Option<&str>) {
    let view = PdfView {
        file_id: PDF.into(),
        page,
        pages,
        picture: None,
        loading: error.is_none(),
        error: error.map(Into::into),
        can_retry: false,
    };
    rt.state.edit_view(move |v| v.pdf_view = Some(view));
    rt.invalidate();
    settle(rt);
}

pub(crate) fn pdf_commands(rt: &Runtime<State>) -> Vec<PdfCommand> {
    (rt.state.sent_commands().iter())
        .filter_map(|c| match c {
            Command::Pdf(c) => Some(c.clone()),
            _ => None,
        })
        .collect()
}

fn disabled(rt: &Runtime<State>, key: &str) -> bool {
    info(rt, key).unwrap_or_else(|| panic!("{key}")).disabled
}

fn key(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::NONE);
    settle(rt);
}

fn open() -> PdfCommand {
    PdfCommand::Open {
        file_id: PDF.into(),
        message: Some(("DDEMO2".into(), String::new())),
    }
}

#[test]
fn a_card_opens_it_and_closing_returns_the_focus() {
    let mut rt = dm(true);
    click(&mut rt, &format!("file-open-{PDF}"));
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(PDF));
    assert!(matches!(
        &pdf_commands(&rt)[..],
        [PdfCommand::Open { file_id, message: Some((channel, _)) }]
            if file_id == PDF && channel == "DDEMO2"
    ));
    assert_ne!(pdf_commands(&rt), [open()], "with the message's ts");
    show(&mut rt, 1, 14, None);
    assert!(has_text(&rt, "2 of 14") && has_text(&rt, "Loading…"));
    assert!(has_key(&rt, "viewer-download") && has_key(&rt, "viewer-more"));
    assert!(!has_key(&rt, "viewer-rotate") && !has_key(&rt, "viewer-copy-all"));
    key(&mut rt, Key::Escape);
    assert_eq!(rt.state.viewer_file(), None);
    assert_eq!(pdf_commands(&rt).last(), Some(&PdfCommand::Close));
    assert_eq!(focused_key(&rt), Some(format!("file-open-{PDF}")));
}

#[test]
fn the_keys_and_buttons_turn_pages_and_stop_at_the_ends() {
    let mut rt = dm(true);
    click(&mut rt, &format!("file-open-{PDF}"));
    settle(&mut rt);
    let turns = |rt: &Runtime<State>| -> Vec<i32> {
        (pdf_commands(rt).iter())
            .filter_map(|c| match c {
                PdfCommand::Page { step } => Some(*step),
                _ => None,
            })
            .collect()
    };
    show(&mut rt, 0, 14, None);
    assert!(disabled(&rt, "viewer-page-previous") && !disabled(&rt, "viewer-page-next"));
    for k in [Key::Left, Key::PageUp] {
        key(&mut rt, k);
    }
    assert!(turns(&rt).is_empty(), "the first page");
    for k in [Key::Right, Key::PageDown] {
        key(&mut rt, k);
    }
    click(&mut rt, "viewer-page-next");
    assert_eq!(turns(&rt), [1, 1, 1]);
    show(&mut rt, 13, 14, None);
    assert!(!disabled(&rt, "viewer-page-previous") && disabled(&rt, "viewer-page-next"));
    for k in [Key::Right, Key::PageDown] {
        key(&mut rt, k);
    }
    assert_eq!(turns(&rt).len(), 3, "the last page");
    key(&mut rt, Key::Left);
    key(&mut rt, Key::PageUp);
    click(&mut rt, "viewer-page-previous");
    assert_eq!(turns(&rt)[3..], [-1, -1, -1]);
    assert_eq!(rt.state.viewer_file(), Some(PDF), "still open");
}

#[test]
fn a_file_that_cannot_show_offers_the_download() {
    let mut rt = dm(true);
    rt.state.edit_view(|v| v.can_download = true);
    click(&mut rt, &format!("file-open-{PDF}"));
    settle(&mut rt);
    show(&mut rt, 0, 0, Some("Can't show this PDF"));
    assert!(has_text(&rt, "Can't show this PDF"));
    assert!(has_key(&rt, "viewer-pdf-download"));
    assert!(!has_key(&rt, "viewer-pager") && !has_key(&rt, "viewer-zoom-in"));
    assert!(!has_key(&rt, "viewer-pdf-retry"), "it fails the same again");
    click(&mut rt, "viewer-pdf-download");
    assert!(rt.state.sent_commands().iter().any(|c| matches!(
        c,
        Command::Files(FilesCommand::Download { file_id, .. }) if file_id == PDF
    )));
    assert_eq!(rt.state.viewer_file(), Some(PDF), "still open");
}

#[test]
fn a_file_that_did_not_arrive_offers_retry() {
    let mut rt = dm(true);
    click(&mut rt, &format!("file-open-{PDF}"));
    settle(&mut rt);
    show(&mut rt, 0, 0, Some("Couldn't load the file"));
    rt.state
        .edit_view(|v| v.pdf_view.as_mut().unwrap().can_retry = true);
    rt.invalidate();
    settle(&mut rt);
    click(&mut rt, "viewer-pdf-retry");
    let opens = pdf_commands(&rt);
    assert_eq!(opens.len(), 2);
    assert_eq!(opens[0], opens[1]);
    // A deleted file cannot come any more.
    rt.state
        .edit_view(|v| v.deleted_files = Arc::new([PDF.to_string()].into()));
    rt.invalidate();
    settle(&mut rt);
    assert!(disabled(&rt, "viewer-pdf-retry"));
}

/// Brings `change` to core's view of the PDF in a wake-up; whether element `key` then fades out.
fn fades_out(rt: &mut Runtime<State>, key: &str, change: impl FnOnce(&mut PdfView)) -> bool {
    let mut v = rt.state.view_state().clone();
    change(v.pdf_view.as_mut().unwrap());
    rt.update(|s, tx| s.wake_with(v, tx));
    step(rt, 0.02);
    let fading = |e: &rune::ElementInfo| e.key.as_deref() == Some(key) && e.exiting;
    let fades = rt.elements().iter().any(fading);
    settle(rt);
    fades
}

#[test]
fn the_first_page_and_an_error_fade_in_and_a_page_turned_does_not() {
    let mut rt = dm(true);
    click(&mut rt, &format!("file-open-{PDF}"));
    settle(&mut rt);
    show(&mut rt, 0, 3, None);
    rt.core_mut().enable_motion_needs_cause();
    let page = |page: u32| {
        move |p: &mut PdfView| {
            let (width, height) = (300, 400);
            let pixels = vec![255; 300 * 400 * 4].into();
            p.page = page;
            p.picture = Some(PdfPicture {
                page,
                width,
                height,
                pixels,
                text: None,
            });
            (p.loading, p.error) = (false, None);
        }
    };
    let fail = |p: &mut PdfView| {
        (p.picture, p.error) = (None, Some("Can't show this PDF".into()));
    };
    let again = |p: &mut PdfView| (p.loading, p.error) = (true, None);
    let (loading, shown, failed) = ("viewer-pdf-loading", "viewer-pdf-page", "viewer-pdf-failed");
    assert!(fades_out(&mut rt, loading, page(0)));
    assert!(has_key(&rt, "viewer-image") && has_key(&rt, "viewer-zoom-in"));
    assert!(!fades_out(&mut rt, shown, page(1)));
    assert!(fades_out(&mut rt, shown, fail));
    assert!(fades_out(&mut rt, failed, again));
    assert!(fades_out(&mut rt, loading, fail));
}

#[test]
fn no_view_where_pdfs_are_not_drawn() {
    let rt = dm(false);
    assert!(has_key(&rt, &format!("file-{PDF}")));
    assert!(!has_key(&rt, &format!("file-open-{PDF}")), "a plain card");
    assert!(pdf_commands(&rt).is_empty());
}

#[test]
fn a_row_of_the_files_view_downloads_where_pdfs_are_not_drawn() {
    let mut rt = files();
    rt.state.edit_view(|v| {
        v.can_view_pdf = false;
        v.can_download = true;
    });
    rt.invalidate();
    settle(&mut rt);
    click(&mut rt, &format!("file-row-{LISTED}"));
    assert_eq!(rt.state.viewer_file(), None);
    assert!(pdf_commands(&rt).is_empty());
    assert!(rt.state.sent_commands().iter().any(|c| matches!(
        c,
        Command::Files(FilesCommand::DownloadViewFile { id }) if id == LISTED
    )));
}

/// Against the real drawer: the demo's PDF opens from the Files view and its pages turn.
#[cfg(target_os = "macos")]
#[test]
fn the_demo_pdf_draws_and_turns() {
    slack_core::set_child_program(env!("CARGO_BIN_EXE_rusty-slack").into());
    let mut rt = files();
    let listed = (rt.state.view_state().view.as_ref())
        .and_then(|d| d.files())
        .is_some_and(|f| {
            f.iter()
                .any(|f| f.id == LISTED && f.large == Some(slack_core::LargeView::Pdf))
        });
    assert!(listed);
    let row = format!("file-row-{LISTED}");
    click(&mut rt, &row);
    let page = |n: u32| {
        move |s: &State| {
            (s.view_state().pdf_view.as_ref())
                .is_some_and(|p| !p.loading && p.picture.as_ref().is_some_and(|i| i.page == n))
        }
    };
    wait(&mut rt, "page 1", page(0));
    assert!(has_text(&rt, "1 of 14"));
    // Fitted, and zoomed up to the drawn pixels only.
    assert!(
        rt.state
            .viewer_percent((1200.0, 800.0))
            .is_some_and(|p| p < 100)
    );
    key(&mut rt, Key::Right);
    wait(&mut rt, "page 2", page(1));
    assert!(has_text(&rt, "2 of 14"));
    let elements = rt.elements();
    let said = (elements.iter())
        .find(|e| e.key.as_deref() == Some("viewer-image") && !e.exiting)
        .and_then(|e| e.description.as_deref());
    assert!(
        said.is_some_and(|d| d.starts_with("Page 2 of 14. ")),
        "{said:?}"
    );
    key(&mut rt, Key::Escape);
    wait(&mut rt, "closed", |s| s.view_state().pdf_view.is_none());
    assert_eq!(focused_key(&rt), Some(row));
}

/// The app as a drawing child: it answers for the file and ends with its input, with nothing of
/// the app started. Had it gone on, `--snap` without the demo would have ended it with an error.
#[cfg(target_os = "macos")]
#[test]
fn a_drawing_child_starts_no_part_of_the_app() {
    use std::process::{Command, Stdio};
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().to_path_buf();
    let out = Command::new(env!("CARGO_BIN_EXE_rusty-slack"))
        .args(["--rusty-slack-pdf-child", "/no.pdf", "--snap", "x.png"])
        .env("HOME", &home)
        .env_remove("RUSTY_SLACK_DEMO")
        .current_dir(&home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    // One answer, that the file is broken, or none when its input ended first.
    assert!(
        matches!(out.stdout.len(), 0 | 12) && out.stderr.is_empty(),
        "{out:?}"
    );
    assert_eq!(std::fs::read_dir(&home).unwrap().count(), 0);
    std::fs::remove_dir(&home).unwrap();
}
