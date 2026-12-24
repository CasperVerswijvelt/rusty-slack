//! Pages drawn from small PDFs written by the tests.
#![cfg(target_os = "macos")]

mod annotations;
mod files;

use files::{TestFile, WHOLE_RED, page, pdf};
use slack_pdf::{MAX_LONGEST_PX, Pdf, PdfError, Rgba};

const WHITE: [u8; 4] = [255, 255, 255, 255];
const RED: [u8; 4] = [255, 0, 0, 255];

fn at(image: &Rgba, x: u32, y: u32) -> [u8; 4] {
    let start = (y * image.width + x) as usize * 4;
    image.pixels[start..start + 4].try_into().unwrap()
}

fn open(bytes: &[u8]) -> Result<Pdf, PdfError> {
    let file = TestFile::new(bytes);
    Pdf::open(file.path())
}

fn render_one(attributes: &str, content: &str, longest: u32) -> Result<Rgba, PdfError> {
    open(&pdf(&[page(attributes, content)]))?.render(0, longest)
}

/// Red in the top left corner of a 200 x 100 page: 40 wide, 20 high.
const TOP_LEFT_RED: &str = "1 0 0 rg 0 80 40 20 re f";

#[test]
fn counts_pages_and_gives_each_its_own_size() {
    let pdf = open(&pdf(&[
        page("/MediaBox [0 0 200 100]", ""),
        page("/MediaBox [0 0 100 400]", WHOLE_RED),
        page("/MediaBox [0 0 300 300]", ""),
    ]))
    .unwrap();
    assert_eq!(pdf.page_count(), 3);
    let sizes = [0, 1, 2].map(|n| {
        let image = pdf.render(n, 1000).unwrap();
        assert_eq!(
            image.pixels.len(),
            (image.width * image.height * 4) as usize
        );
        (image.width, image.height)
    });
    assert_eq!(sizes, [(1000, 500), (250, 1000), (1000, 1000)]);
    assert_eq!(at(&pdf.render(0, 100).unwrap(), 50, 25), WHITE);
    assert_eq!(at(&pdf.render(1, 100).unwrap(), 12, 50), RED);
    assert_eq!(pdf.render(3, 1000).unwrap_err(), PdfError::Broken);
    assert_eq!(pdf.render(usize::MAX, 1000).unwrap_err(), PdfError::Broken);
}

#[test]
fn draws_at_the_right_place_on_white() {
    let image = render_one("/MediaBox [0 0 200 100]", TOP_LEFT_RED, 400).unwrap();
    assert_eq!((image.width, image.height), (400, 200));
    assert_eq!(at(&image, 1, 1), RED);
    assert_eq!(at(&image, 78, 38), RED);
    assert_eq!(at(&image, 82, 1), WHITE);
    assert_eq!(at(&image, 1, 42), WHITE);
    assert_eq!(at(&image, 399, 199), WHITE);
}

#[test]
fn turns_the_page_clockwise() {
    // The corner with the red, and a point just past the red's long side.
    for (degrees, size, red, white) in [
        (90, (200, 400), (199, 1), (155, 1)),
        (180, (400, 200), (399, 199), (315, 199)),
        (270, (200, 400), (1, 399), (45, 399)),
        (-90, (200, 400), (1, 399), (45, 399)),
        (450, (200, 400), (199, 1), (155, 1)),
    ] {
        let attributes = format!("/MediaBox [0 0 200 100] /Rotate {degrees}");
        let image = render_one(&attributes, TOP_LEFT_RED, 400).unwrap();
        assert_eq!((image.width, image.height), size, "{degrees}");
        assert_eq!(at(&image, red.0, red.1), RED, "{degrees}");
        assert_eq!(at(&image, white.0, white.1), WHITE, "{degrees}");
    }
}

#[test]
fn shows_only_the_crop_box() {
    // The box starts away from the origin, reaches out of the media box and is turned.
    let attributes = "/MediaBox [-100 -100 100 100] /CropBox [50 0 500 100]";
    let content = "1 0 0 rg 50 0 10 10 re f";
    let image = render_one(attributes, content, 200).unwrap();
    assert_eq!((image.width, image.height), (100, 200));
    assert_eq!(at(&image, 1, 198), RED);
    assert_eq!(at(&image, 25, 198), WHITE);
    let turned = render_one(&format!("{attributes} /Rotate 90"), content, 200).unwrap();
    assert_eq!((turned.width, turned.height), (200, 100));
    assert_eq!(at(&turned, 1, 1), RED);
    assert_eq!(at(&turned, 1, 25), WHITE);
}

#[test]
fn a_box_with_swapped_corners_is_the_same_box() {
    let image = render_one("/MediaBox [200 100 0 0]", TOP_LEFT_RED, 400).unwrap();
    assert_eq!((image.width, image.height), (400, 200));
    assert_eq!(at(&image, 1, 1), RED);
}

#[test]
fn absurd_page_boxes_are_broken() {
    for media in [
        "0 0 0 0",
        "0 0 100 0",
        "0 0 0.001 100",
        "0 0 1e30 1e30",
        "0 0 99999999999 100",
        "0 0 100 99999999999999999999999999999999999999999999",
        "-99999999999 0 99999999999 100",
        "99999999999 0 99999999999 100",
        "0 0 nan inf",
    ] {
        let result = render_one(&format!("/MediaBox [{media}]"), WHOLE_RED, 2400);
        assert_eq!(result.unwrap_err(), PdfError::Broken, "{media}");
    }
    let outside = "/MediaBox [0 0 100 100] /CropBox [200 200 300 300]";
    let result = render_one(outside, WHOLE_RED, 2400);
    assert_eq!(result.unwrap_err(), PdfError::Broken);
}

#[test]
fn the_picture_stays_within_its_limits() {
    let long = "/MediaBox [0 0 2 900000]";
    let image = render_one(long, WHOLE_RED, 2400).unwrap();
    assert_eq!((image.width, image.height), (1, 2400));
    let square = "/MediaBox [0 0 100 100]";
    let image = render_one(square, WHOLE_RED, u32::MAX).unwrap();
    assert_eq!(
        (image.width, image.height),
        (MAX_LONGEST_PX, MAX_LONGEST_PX)
    );
    let image = render_one(square, WHOLE_RED, 0).unwrap();
    assert_eq!((image.width, image.height), (1, 1));
}

#[test]
fn files_that_are_no_pdf_are_broken() {
    let whole = pdf(&[page("/MediaBox [0 0 200 100]", TOP_LEFT_RED)]);
    for bytes in [
        &b""[..],
        b"<!DOCTYPE html><p>Sign in",
        b"%PDF-1.4\n",
        &whole[..60],
    ] {
        assert_eq!(open(bytes).err(), Some(PdfError::Broken));
    }
    assert_eq!(open(&pdf(&[])).err(), Some(PdfError::Broken));
    let folder = std::env::temp_dir();
    assert_eq!(Pdf::open(&folder).err(), Some(PdfError::Broken));
    let missing = folder.join("slack-pdf-no-such-file.pdf");
    assert_eq!(Pdf::open(&missing).err(), Some(PdfError::Broken));
}

/// Damage anywhere may cost the page, never the app.
#[test]
fn damaged_files_end_in_a_picture_or_an_error() {
    let plain = pdf(&[page("/MediaBox [0 0 200 100]", TOP_LEFT_RED)]);
    for whole in [plain, annotations::field(), annotations::stamp()] {
        for position in 0..whole.len() {
            let mut bytes = whole.clone();
            bytes[position] ^= 0x15;
            for bytes in [&bytes[..], &whole[..position]] {
                if let Ok(image) = open(bytes).and_then(|pdf| pdf.render(0, 50)) {
                    assert!(image.width.max(image.height) == 50);
                }
            }
        }
    }
}

#[test]
fn a_form_that_draws_itself_ends() {
    let image = open(&files::endless_form())
        .unwrap()
        .render(0, 100)
        .unwrap();
    assert_eq!(at(&image, 50, 50), RED);
}

#[test]
fn a_password_protects_unless_it_is_empty() {
    let locked = files::encrypted(Some("secret"));
    assert_eq!(Pdf::open(locked.path()).err(), Some(PdfError::Protected));
    // Only printing and the like need the owner's password.
    let readable = files::encrypted(None);
    let image = Pdf::open(readable.path()).unwrap().render(0, 100).unwrap();
    assert_eq!(at(&image, 50, 50), RED);
}

#[test]
fn draws_on_another_thread() {
    let pdf = open(&pdf(&[page("/MediaBox [0 0 100 100]", WHOLE_RED)])).unwrap();
    let image = std::thread::spawn(move || pdf.render(0, 10))
        .join()
        .unwrap();
    assert_eq!(at(&image.unwrap(), 5, 5), RED);
}

/// `cargo test -p slack-pdf -- --ignored --nocapture`
#[test]
#[ignore = "measures memory: run alone"]
fn memory_stays_flat_over_200_renders() {
    let file = files::picture_book(50);
    let pdf = Pdf::open(file.path()).unwrap();
    let mb = |bytes: u64| bytes as f64 / 1e6;
    let mut marks = Vec::new();
    println!("opened: {:.1} MB", mb(files::memory()));
    for n in 0..200 {
        drop(pdf.render(n % pdf.page_count(), 2400).unwrap());
        if n % 10 == 9 {
            marks.push(files::memory());
            println!("{:3} renders: {:.1} MB", n + 1, mb(marks[marks.len() - 1]));
        }
    }
    drop(pdf);
    println!("closed: {:.1} MB", mb(files::memory()));
    // Neither the first time through the pages nor a later one may add up.
    let highest = marks.iter().max().unwrap();
    assert!(*highest < marks[0] + 30_000_000, "{marks:?}");
}
