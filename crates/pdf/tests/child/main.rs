//! Drawing in a child process: files that would end the app, and children that misbehave.
#![cfg(target_os = "macos")]

#[path = "../render/files.rs"]
mod files;

use files::{TestFile, WHOLE_RED, memory, page, pdf};
use slack_pdf::{CHILD_ARG, Drawer, PdfError};
use std::fs::Permissions;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const CHILD: &str = env!("CARGO_BIN_EXE_slack-pdf-child");
const NEVER: Duration = Duration::from_secs(3600);

fn open(program: &Path, file: &TestFile) -> Result<Drawer, PdfError> {
    Drawer::open(program, file.path(), Box::new(|| false))
}

fn normal() -> TestFile {
    TestFile::new(&pdf(&[
        page("/MediaBox [0 0 200 100]", WHOLE_RED),
        page("/MediaBox [0 0 100 100]", ""),
    ]))
}

fn assert_draws() {
    let drawer = open(Path::new(CHILD), &normal()).unwrap();
    assert_eq!(drawer.page_count(), 2);
    let image = drawer.render(0, 2400).unwrap();
    assert_eq!((image.width, image.height), (2400, 1200));
    let (pixels, _) = image.pixels.as_chunks::<4>();
    assert!(pixels.len() == 2400 * 1200 && pixels.iter().all(|pixel| *pixel == [255, 0, 0, 255]));
    let image = drawer.render(1, 10).unwrap();
    assert!((image.width, image.height) == (10, 10) && image.pixels.iter().all(|b| *b == 255));
    assert_eq!(drawer.render(2, 10).unwrap_err(), PdfError::Broken);
    assert!(
        drawer.render(0, 10).is_ok(),
        "a wrong page number costs nothing"
    );
}

fn is_gone(process: u32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(process as i32, 0) == -1 }
}

/// A program that answers what the test says instead of drawing.
fn fake(script: &str) -> TestFile {
    let file = TestFile::new(format!("#!/bin/sh\n{script}\n").as_bytes());
    std::fs::set_permissions(file.path(), Permissions::from_mode(0o700)).unwrap();
    file
}

/// The shell command that says one message.
fn say(kind: u32, a: u32, b: u32) -> String {
    let bytes = [kind, a, b].map(u32::to_le_bytes).concat();
    let octal: String = bytes.iter().map(|byte| format!("\\{byte:03o}")).collect();
    format!("printf '{octal}'\n")
}

#[test]
fn pages_are_drawn_and_closing_ends_the_child() {
    assert_draws();
    let drawer = open(Path::new(CHILD), &normal()).unwrap();
    let process = drawer.process_id().unwrap();
    assert!(!is_gone(process));
    drop(drawer);
    assert!(is_gone(process));
}

#[test]
fn a_page_comes_with_its_text() {
    let font = "/Resources << /Font << /F1 << /Type /Font /Subtype /Type1 \
                /BaseFont /Helvetica >> >> >>";
    let file = TestFile::new(&pdf(&[
        page(
            &format!("/MediaBox [0 0 200 100] {font}"),
            "BT /F1 12 Tf 10 50 Td (An invented page) Tj ET",
        ),
        page("/MediaBox [0 0 100 100]", ""),
    ]));
    let drawer = open(Path::new(CHILD), &file).unwrap();
    let text = drawer.render(0, 100).unwrap().text.unwrap();
    assert_eq!((&*text.text, text.cut), ("An invented page", false));
    let scan = drawer.render(1, 100).unwrap().text.unwrap();
    assert_eq!((&*scan.text, scan.cut), ("", false));
}

#[test]
fn an_over_long_text_is_refused_and_the_picture_stays() {
    let (opened, drawn) = (say(2, 1, 0), say(3, 1, 1));
    let long = say(6, 16_001, 0);
    let program = fake(&format!(
        "{opened}{drawn}printf 'rgba'\n{long}exec /bin/sleep 3600"
    ));
    let mut drawer = open(program.path(), &normal()).unwrap();
    drawer.answer_within(NEVER);
    let process = drawer.process_id().unwrap();
    let image = drawer.render(0, 100).unwrap();
    assert_eq!((&*image.pixels, image.text), (&b"rgba"[..], None));
    assert!(is_gone(process));
    // The next page starts another child, which is asked for no text.
    let image = drawer.render(0, 100).unwrap();
    assert_eq!((&*image.pixels, image.text), (&b"rgba"[..], None));
    assert_ne!(drawer.process_id(), Some(process));
    assert!(drawer.process_id().is_some());
}

#[test]
fn a_file_that_takes_all_memory_is_broken() {
    let wide = "/Subtype /Widget /FT /Tx /T (name) /V (HHH) /DA (/Helv 100000000 Tf 1 0 0 rg)";
    for bytes in [files::memory_bomb(), files::annotated("", wide, b"null")] {
        let drawer = open(Path::new(CHILD), &TestFile::new(&bytes)).unwrap();
        let process = drawer.process_id().unwrap();
        assert_eq!(drawer.render(0, 2400).unwrap_err(), PdfError::Broken);
        assert!(is_gone(process));
        assert_eq!(drawer.render(0, 2400).unwrap_err(), PdfError::Broken);
    }
    assert_draws();
}

#[test]
fn a_file_that_overflows_the_stack_is_broken() {
    let file = TestFile::new(&files::deep_tree(400_000));
    let drawn = open(Path::new(CHILD), &file).and_then(|drawer| drawer.render(0, 100));
    assert_eq!(drawn.unwrap_err(), PdfError::Broken);
    assert_draws();
}

#[test]
fn an_endless_page_ends_at_the_time_limit() {
    let mut drawer = open(Path::new(CHILD), &TestFile::new(&files::endless_page())).unwrap();
    let process = drawer.process_id().unwrap();
    drawer.answer_within(Duration::from_secs(1));
    let start = Instant::now();
    assert_eq!(drawer.render(0, 100).unwrap_err(), PdfError::Broken);
    assert!(
        start.elapsed() >= Duration::from_secs(1),
        "not a page that fails by itself"
    );
    assert!(is_gone(process));
    assert_draws();
}

#[test]
fn closing_ends_a_page_that_is_being_drawn() {
    let closed = Arc::new(AtomicBool::new(false));
    let seen = closed.clone();
    let file = TestFile::new(&files::endless_page());
    let asks = Box::new(move || seen.load(Ordering::SeqCst));
    let mut drawer = Drawer::open(Path::new(CHILD), file.path(), asks).unwrap();
    drawer.answer_within(NEVER);
    let process = drawer.process_id().unwrap();
    let drawing = std::thread::spawn(move || drawer.render(0, 100));
    closed.store(true, Ordering::SeqCst);
    assert_eq!(drawing.join().unwrap().unwrap_err(), PdfError::Broken);
    assert!(is_gone(process));
}

/// The app was killed: nobody ends the child, and it is busy.
#[test]
fn a_child_leaves_with_the_app() {
    let file = TestFile::new(&files::endless_page());
    let mut child = Command::new(CHILD)
        .arg(CHILD_ARG)
        .arg(file.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut opened = [0; 12];
    child
        .stdout
        .as_mut()
        .unwrap()
        .read_exact(&mut opened)
        .unwrap();
    let request = [1u32, 0, 100].map(u32::to_le_bytes).concat();
    let mut input = child.stdin.take().unwrap();
    input.write_all(&request).unwrap();
    drop(input);
    assert!(child.wait().unwrap().success());
}

#[test]
fn a_false_answer_is_refused() {
    let stay = "exec /bin/sleep 3600";
    let opened = say(2, 1, 0);
    for (name, answer) in [
        ("too wide", say(3, 101, 100)),
        ("too high", say(3, 100, u32::MAX)),
        ("empty", say(3, 0, 100)),
        ("unknown", say(9, 100, 100)),
        ("opened again", opened.clone()),
    ] {
        // What follows must not be taken for the next answer.
        let next = say(3, 1, 1);
        let program = fake(&format!("{opened}{answer}{next}{next}{stay}"));
        let mut drawer = open(program.path(), &normal()).unwrap();
        drawer.answer_within(NEVER);
        let process = drawer.process_id().unwrap();
        for _ in 0..2 {
            assert_eq!(
                drawer.render(0, 100).unwrap_err(),
                PdfError::Broken,
                "{name}"
            );
        }
        assert!(is_gone(process), "{name}");
    }
    for (name, answer) in [("no pages", say(2, 0, 0)), ("a page", say(3, 1, 1))] {
        let program = fake(&format!("{answer}{stay}"));
        assert_eq!(
            open(program.path(), &normal()).err(),
            Some(PdfError::Broken),
            "{name}"
        );
    }
}

#[test]
fn a_child_that_stops_midway_is_broken() {
    let opened = say(2, 1, 0);
    let half = format!("{opened}{}printf 'some pixels'", say(3, 100, 100));
    for script in [
        half.clone(),
        format!("{half}\nkill -KILL $$"),
        format!("{opened}printf 'half'"),
        opened.clone(),
    ] {
        let program = fake(&script);
        let drawer = open(program.path(), &normal()).unwrap();
        assert_eq!(
            drawer.render(0, 100).unwrap_err(),
            PdfError::Broken,
            "{script}"
        );
    }
    let program = fake("exit 0");
    assert_eq!(
        open(program.path(), &normal()).err(),
        Some(PdfError::Broken)
    );
    let missing = Path::new("/no/such/program");
    assert_eq!(open(missing, &normal()).err(), Some(PdfError::Broken));
}

#[test]
fn a_child_gets_no_environment_and_no_other_descriptor() {
    // SAFETY: a copy of stderr that, unlike those of Rust, a new process inherits.
    assert_eq!(unsafe { libc::dup2(2, 77) }, 77);
    assert!(std::env::var_os("HOME").is_some());
    let opened = say(2, 1, 0);
    let program = fake(&format!(
        "[ -e /dev/fd/77 ] && exit 1\n[ -n \"$HOME\" ] && exit 1\n{opened}"
    ));
    assert_eq!(open(program.path(), &normal()).unwrap().page_count(), 1);
}

#[test]
fn a_protected_file_says_so() {
    let file = files::encrypted(Some("secret"));
    assert_eq!(
        open(Path::new(CHILD), &file).err(),
        Some(PdfError::Protected)
    );
    let missing = Drawer::open(Path::new(CHILD), Path::new("/no.pdf"), Box::new(|| false));
    assert_eq!(missing.err(), Some(PdfError::Broken));
}

/// The app's bundle makes whatever runs from it an app, unless it says otherwise.
#[test]
fn a_child_is_no_app_with_a_dock_icon() {
    let tmp = tempfile::tempdir().unwrap();
    let bundle = tmp.path().join("child.app");
    let program = bundle.join("Contents/MacOS/child");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::copy(CHILD, &program).unwrap();
    let plist = "<plist version=\"1.0\"><dict><key>CFBundleExecutable</key><string>child</string>\
                 <key>CFBundlePackageType</key><string>APPL</string></dict></plist>";
    std::fs::write(bundle.join("Contents/Info.plist"), plist).unwrap();
    let drawer = open(&program, &normal()).unwrap();
    drawer.render(0, 100).unwrap();
    let listed = Command::new("/usr/bin/lsappinfo")
        .arg("list")
        .output()
        .unwrap();
    let listed = String::from_utf8_lossy(&listed.stdout);
    let line = format!("pid = {} ", drawer.process_id().unwrap());
    assert!(!listed.contains(&line), "{listed}");
    drop(drawer);
}

/// `cargo test --release -p slack-pdf --test child -- --ignored --nocapture`. `PDF_CHILD` names
/// another child, such as the app.
#[test]
#[ignore = "measures memory and time: run alone"]
fn memory_stays_flat_over_200_renders() {
    let program = std::env::var("PDF_CHILD").unwrap_or(CHILD.into());
    let mb = |bytes: u64| bytes as f64 / 1e6;
    let app = std::process::id();
    let small = normal();
    for _ in 0..5 {
        let start = Instant::now();
        let drawer = open(Path::new(&program), &small).unwrap();
        let opened = start.elapsed();
        drop(drawer.render(0, 2400).unwrap());
        println!("opened {opened:.0?}, first page {:.0?}", start.elapsed());
    }

    let file = files::picture_book(50);
    println!("app before: {:.1} MB", mb(memory(app)));
    let start = Instant::now();
    let drawer = open(Path::new(&program), &file).unwrap();
    let child = drawer.process_id().unwrap();
    let (mut marks, mut app_peak) = (Vec::new(), 0);
    for n in 0..200 {
        let image = drawer.render(n % 50, 2400).unwrap();
        if n == 0 {
            println!("first page of the book: {:.0?}", start.elapsed());
        }
        app_peak = app_peak.max(memory(app));
        drop(image);
        if n % 10 == 9 {
            marks.push(memory(child));
        }
        if n == 49 {
            println!("50 pages: {:.1?}", start.elapsed());
        }
    }
    println!("app peak: {:.1} MB", mb(app_peak));
    println!(
        "child, every 10 pages: {:.0?} MB",
        marks.iter().map(|m| mb(*m)).collect::<Vec<_>>()
    );
    drop(drawer);
    assert!(is_gone(child));
    println!("app after: {:.1} MB, child gone", mb(memory(app)));
    let highest = marks.iter().max().unwrap();
    assert!(*highest < marks[0] + 30_000_000, "{marks:?}");
}
