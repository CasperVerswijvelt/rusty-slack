//! What lies on a page: form fields, stamps. And that drawing it carries nothing out.

use crate::files::{annotated, appearance};
use crate::{RED, WHITE, at, open};
use slack_pdf::{PdfError, Rgba};
use std::io::ErrorKind;
use std::net::TcpListener;

const FIELD: &str = "/Subtype /Widget /FT /Tx /T (name) /V (HHH) /DA (/Helv 12 Tf 1 0 0 rg)";
const RED_QUARTER: &str = "1 0 0 rg 0 0 50 50 re f";

/// Red letters that the reader has to lay out: many files leave the appearance to it. They fit the
/// field: PDFKit shrinks a value that does not, and once in about a thousand times forgets to.
pub fn field() -> Vec<u8> {
    annotated("", FIELD, b"null")
}

pub fn stamp() -> Vec<u8> {
    let stamp = "/Subtype /Stamp /AP << /N 6 0 R >>";
    annotated("", stamp, &appearance("", RED_QUARTER))
}

fn draw(bytes: &[u8]) -> Rgba {
    open(bytes).unwrap().render(0, 200).unwrap()
}

/// Letters get their red from another colour space, so it is not the exact one.
fn reds(image: &Rgba) -> usize {
    let (pixels, _) = image.pixels.as_chunks::<4>();
    pixels
        .iter()
        .filter(|pixel| pixel[0] > 200 && pixel[1] < 80 && pixel[2] < 80)
        .count()
}

#[test]
fn a_filled_in_field_shows_its_value() {
    let written_out = format!("{FIELD} /AP << /N 6 0 R >>");
    let image = draw(&annotated("", &written_out, &appearance("", RED_QUARTER)));
    assert_eq!(at(&image, 2, 102), RED);
    assert_eq!(at(&image, 150, 50), WHITE);

    let image = draw(&field());
    assert!(reds(&image) > 100, "{}", reds(&image));
    assert_eq!(at(&image, 150, 50), WHITE);
}

#[test]
fn a_stamp_is_drawn_in_its_place() {
    let image = draw(&stamp());
    assert_eq!(reds(&image), 100 * 100);
    assert_eq!(at(&image, 1, 198), RED);
    assert_eq!(at(&image, 98, 102), RED);
    assert_eq!(at(&image, 102, 98), WHITE);
}

/// PDFKit tries every size from the asked one down, at about 40 KB each: gigabytes for this file.
#[test]
fn a_field_with_absurd_letters_is_broken() {
    let field = FIELD.replace(" 12 Tf", " 100000000 Tf");
    let result = open(&annotated("", &field, b"null"))
        .unwrap()
        .render(0, 200);
    assert_eq!(result.unwrap_err(), PdfError::Broken);
}

/// Every place a script can start from by itself changes the value, and then never ends.
#[test]
fn no_script_runs() {
    let script =
        "<< /S /JavaScript /JS (this.getField\\(\"name\"\\).value = \"\"; for \\(;;\\);) >>";
    let catalog = format!(
        "/OpenAction {script} /AA << /WC {script} >> \
         /Names << /JavaScript << /Names [(start) {script}] >> >>"
    );
    let events = [
        "E", "X", "D", "U", "Fo", "Bl", "PO", "PC", "PV", "PI", "K", "F", "V", "C",
    ]
    .map(|event| format!("/{event} {script} "));
    let field = format!("{FIELD} /A {script} /AA << {} >>", events.concat());
    let image = draw(&annotated(&catalog, &field, b"null"));
    assert!(image == draw(&self::field()));
}

/// A server on this machine that nothing may call.
#[test]
fn nothing_is_fetched() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let url = format!("http://{}/x", server.local_addr().unwrap());
    let file = format!("<< /Type /Filespec /FS /URL /F ({url}) >>");
    let catalog = format!("/OpenAction << /S /URI /URI ({url}) >>");
    // A picture and a page kept elsewhere, next to a part that is here.
    let look = appearance(
        &format!(
            "/XObject << /P << /Type /XObject /Subtype /Image /Width 1 /Height 1 /Length 0 \
             /BitsPerComponent 8 /ColorSpace /DeviceRGB /F {file} >> \
             /R << /Type /XObject /Subtype /Form /BBox [0 0 50 50] /Ref << /F {file} /Page 0 >> >> >>"
        ),
        "1 0 0 rg 0 0 25 50 re f q 25 0 0 50 25 0 cm /P Do Q /R Do",
    );
    for annotation in [
        "/Subtype /Stamp /AP << /N 6 0 R >>".to_owned(),
        format!("/Subtype /Link /A << /S /URI /URI ({url}) >>"),
        format!("/Subtype /Link /A << /S /GoToR /F {file} /D [0 /Fit] >>"),
        format!("{FIELD} /AA << /PO << /S /SubmitForm /F {file} >> >>"),
        format!("/Subtype /FreeText /DA (/Helv 9 Tf) /RC (<body><img src=\"{url}\"/></body>)"),
    ] {
        let image = draw(&annotated(&catalog, &annotation, &look));
        if annotation.contains("/Stamp") {
            assert_eq!(at(&image, 25, 150), RED);
        }
        let call = server.accept().map(|_| ()).unwrap_err();
        assert_eq!(call.kind(), ErrorKind::WouldBlock, "{annotation}");
    }
}

/// Opened, drawn and closed on workers, while others do the same and the main thread waits.
#[test]
fn documents_on_several_threads_do_not_disturb_each_other() {
    let files = [field(), stamp()];
    let expected = files.each_ref().map(|file| draw(file));
    std::thread::scope(|scope| {
        for thread in 0..8 {
            let (files, expected) = (&files, &expected);
            scope.spawn(move || {
                for round in 0..25 {
                    let n = (thread + round) % 2;
                    assert!(draw(&files[n]) == expected[n]);
                }
            });
        }
    });
}
