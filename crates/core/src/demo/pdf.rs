//! The demo's PDFs, written at run time with invented content, and the message that holds one in
//! the DM with Grace. Only the text of the standard fonts and filled boxes, so any reader draws
//! them.

use super::{Data, messages, place};
use slack_store::{FileRecord, MessageRecord};

const DM: &str = "DDEMO2";
const HANDBOOK: &str = "Offsite handbook.pdf";
/// Pages of a handbook (long, to page through) and of any other demo PDF.
const HANDBOOK_PAGES: usize = 50;
const PAGES: usize = 14;

const LINES: [&str; 8] = [
    "Trains leave from platform four at a quarter past eight.",
    "Bring a warm layer: the barn is cold before the stove is lit.",
    "Lunch is soup and bread, with a vegan pot on the left.",
    "Each team gets one whiteboard and ten minutes to report.",
    "The walk to the lake takes forty minutes in each direction.",
    "Rooms are shared in pairs; swap with a note on the door.",
    "Quiet hours start at eleven. The kitchen stays open.",
    "Return the bicycle keys to the box beside the stairs.",
];

/// The bytes of the demo PDF named `name`.
pub(super) fn bytes(name: &str) -> Vec<u8> {
    let title = name.trim_end_matches(".pdf").replace(['(', ')', '\\'], " ");
    let count = if name.contains("handbook") {
        HANDBOOK_PAGES
    } else {
        PAGES
    };
    document(&title, count)
}

/// An A4 document of `count` pages: a coloured band, the title, the page number, some lines and
/// a small bar chart, each page a little different.
fn document(title: &str, count: usize) -> Vec<u8> {
    let kids: Vec<String> = (0..count).map(|i| format!("{} 0 R", 5 + 2 * i)).collect();
    let mut objects = vec![
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        format!("<</Type/Pages/Kids[{}]/Count {count}>>", kids.join(" ")),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_string(),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica-Bold>>".to_string(),
    ];
    for i in 0..count {
        objects.push(format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]\
             /Resources<</Font<</F1 3 0 R/F2 4 0 R>>>>/Contents {} 0 R>>",
            6 + 2 * i
        ));
        let content = page(title, i, count);
        objects.push(format!(
            "<</Length {}>>stream\n{content}endstream",
            content.len()
        ));
    }
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out += &format!("{} 0 obj{object}endobj\n", i + 1);
    }
    let xref = out.len();
    let size = objects.len() + 1;
    out += &format!("xref\n0 {size}\n0000000000 65535 f \n");
    for at in offsets {
        out += &format!("{at:010} 00000 n \n");
    }
    out += &format!("trailer<</Root 1 0 R/Size {size}>>\nstartxref\n{xref}\n%%EOF\n");
    out.into_bytes()
}

fn page(title: &str, i: usize, count: usize) -> String {
    const BANDS: [&str; 4] = [
        "0.11 0.40 0.62",
        "0.20 0.50 0.34",
        "0.55 0.30 0.55",
        "0.70 0.42 0.18",
    ];
    let band = BANDS[i % BANDS.len()];
    let text = |font: &str, size: u32, x: u32, y: u32, words: &str| {
        format!("BT /{font} {size} Tf {x} {y} Td ({words}) Tj ET\n")
    };
    let mut out = format!("{band} rg 0 762 595 80 re f\n1 1 1 rg\n");
    out += &text("F2", 26, 48, 792, title);
    out += "0.1 0.1 0.1 rg\n";
    out += &text("F2", 18, 48, 712, &format!("Part {}", i + 1));
    for row in 0..14 {
        let line = LINES[(i + row) % LINES.len()];
        out += &text("F1", 13, 48, 676 - 22 * row as u32, line);
    }
    out += &format!("{band} rg\n");
    for bar in 0..6 {
        let h = 30 + (i * 37 + bar * 53) % 160;
        out += &format!("{} 110 52 {h} re f\n", 60 + 80 * bar);
    }
    out += "0.45 0.45 0.45 rg\n";
    out += &text("F1", 10, 270, 48, &format!("{} / {count}", i + 1));
    out
}

/// Adds the handbook's message after the newest one of the DM.
pub(super) fn extend(data: &mut Data) {
    let secs = |m: &MessageRecord| m.ts.split('.').next().unwrap().parse::<i64>().unwrap();
    let end = data.messages.iter().filter(|m| m.channel == DM);
    let end = end.map(secs).max().expect("the DM has messages");
    let url = format!("demo:file-{HANDBOOK}");
    let file = FileRecord {
        id: "FDEMOPDF1".into(),
        name: Some(HANDBOOK.into()),
        title: Some(HANDBOOK.into()),
        mimetype: Some("application/pdf".into()),
        filetype: Some("pdf".into()),
        size: Some(bytes(HANDBOOK).len() as u64),
        url_private: Some(url.clone()),
        url_private_download: Some(url),
        permalink: Some(format!(
            "https://demo.slack.com/files/UDEMO2/FDEMOPDF1/{HANDBOOK}"
        )),
        ..FileRecord::default()
    };
    let mut m = messages(
        &["Everything for the offsite"],
        DM,
        1,
        &["UDEMO2"],
        1,
        end + 60,
    )
    .remove(0);
    m.edited = false;
    m.reply_count = 0;
    m.files = vec![file];
    let top = vec![m];
    if let Some(c) = data.convs.iter_mut().find(|c| c.id == DM) {
        place(c, &top, &[], 0, data.profile.self_id());
    }
    data.messages.extend(top);
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_demo_pdfs_draw() {
        let path = std::env::temp_dir().join(format!("slack-core-demo-{}.pdf", std::process::id()));
        std::fs::write(&path, bytes("Design spec v2.pdf")).unwrap();
        let pdf = slack_pdf::Pdf::open(&path).unwrap();
        assert_eq!(pdf.page_count(), PAGES);
        let page = pdf.render(PAGES - 1, 842).unwrap();
        assert_eq!((page.width, page.height), (595, 842));
        // The band at the top is not the paper's white.
        assert_ne!(&page.pixels[..3], [255, 255, 255]);
        let dark = page.pixels.chunks(4).filter(|p| p[0] < 80).count();
        assert!(dark > 500, "the text shows: {dark}");
        std::fs::remove_file(path).unwrap();
    }
}
