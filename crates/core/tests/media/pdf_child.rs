//! The large view with the system's drawer, whose child here is a script that never draws.

use crate::media_support::*;
use crate::pdf::{pdf, start};
use slack_core::{PdfCommand, PdfDraw};
use std::os::unix::fs::PermissionsExt;

/// The child says it opened one page, notes its id and then hangs.
#[tokio::test]
async fn closing_ends_a_child_that_never_answers() {
    let dir = temp_dir("pdf-child-program");
    std::fs::create_dir_all(&dir).unwrap();
    let (program, note) = (dir.join("child"), dir.join("id"));
    let opened = r"\002\000\000\000\001\000\000\000\000\000\000\000";
    let script = format!(
        "#!/bin/sh\nprintf '{opened}'\necho $$ > '{0}.new'\n/bin/mv '{0}.new' '{0}'\nexec /bin/sleep 3600\n",
        note.display()
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    slack_core::set_child_program(program);

    let run = start(pdf(), "pdf-child", PdfDraw::default()).await;
    run.open_pdf();
    // Both waits send something, as `until` looks again only after a change.
    let again = || run.core.send(Command::ShowToast { text: "x".into() });
    run.until(|_, v| {
        again();
        note.exists() && v.pdf_view.as_ref().is_some_and(|p| p.pages == 1)
    })
    .await;
    let id: i32 = std::fs::read_to_string(&note)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    // SAFETY: signal 0 only asks whether the process exists.
    let alive = || unsafe { libc::kill(id, 0) == 0 };
    assert!(alive());
    run.pdf(PdfCommand::Close);
    run.until(|_, v| {
        again();
        v.pdf_view.is_none() && !alive()
    })
    .await;
}
