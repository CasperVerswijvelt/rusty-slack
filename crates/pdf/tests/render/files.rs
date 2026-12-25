//! The test files. Two test programs share them, and neither uses all.
#![allow(dead_code)]

use objc2_core_foundation::{CFDictionary, CFRetained, CFString, CFURL, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGContext, CGPDFContextClose, CGPDFContextCreateWithURL, kCGPDFContextOwnerPassword,
    kCGPDFContextUserPassword,
};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

pub const WHOLE_RED: &str = "1 0 0 rg -1000000 -1000000 2000000 2000000 re f";

/// Removed on drop.
pub struct TestFile(PathBuf);

impl TestFile {
    fn unwritten() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("slack-pdf-{}-{n}.pdf", std::process::id());
        Self(std::env::temp_dir().join(name))
    }

    pub fn new(bytes: &[u8]) -> Self {
        let file = Self::unwritten();
        std::fs::write(&file.0, bytes).unwrap();
        file
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn stream(attributes: &str, content: &[u8]) -> Vec<u8> {
    let head = format!("<< {attributes} /Length {} >>\nstream\n", content.len());
    [head.as_bytes(), content, b"\nendstream"].concat()
}

/// Writes the objects from number 1 on, the first being the catalog. One at a time, so that a big
/// file does not fill the memory a test measures.
fn write_document(out: &mut impl Write, objects: impl Iterator<Item = Vec<u8>>) {
    let mut start = 0;
    let mut put = |bytes: &[u8]| {
        out.write_all(bytes).unwrap();
        start += bytes.len();
        start
    };
    let mut end = put(b"%PDF-1.4\n");
    let mut table = String::from("0000000000 65535 f \n");
    let mut size = 1;
    for object in objects {
        table += &format!("{end:010} 00000 n \n");
        put(format!("{size} 0 obj\n").as_bytes());
        put(&object);
        end = put(b"\nendobj\n");
        size += 1;
    }
    put(format!("xref\n0 {size}\n{table}").as_bytes());
    let trailer = format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{end}\n%%EOF\n");
    put(trailer.as_bytes());
}

#[derive(Clone)]
pub struct Page {
    attributes: String,
    content: String,
    /// Object `{x}` of the attributes.
    extra: Option<Vec<u8>>,
}

pub fn page(attributes: &str, content: &str) -> Page {
    Page {
        attributes: attributes.into(),
        content: content.into(),
        extra: None,
    }
}

pub fn pdf(pages: &[Page]) -> Vec<u8> {
    let mut out = Vec::new();
    write_pdf(&mut out, pages.len(), pages.iter().cloned());
    out
}

fn write_pdf(out: &mut impl Write, count: usize, pages: impl Iterator<Item = Page>) {
    let first = |index: usize| 3 + index * 3;
    let kids: String = (0..count)
        .map(|index| format!("{} 0 R ", first(index)))
        .collect();
    let head = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Count {count} /Kids [{kids}] >>").into_bytes(),
    ];
    let pages = pages.enumerate().flat_map(|(index, page)| {
        let (content, extra) = (first(index) + 1, first(index) + 2);
        let attributes = page.attributes.replace("{x}", &extra.to_string());
        [
            format!("<< /Type /Page /Parent 2 0 R /Contents {content} 0 R {attributes} >>")
                .into_bytes(),
            stream("", page.content.as_bytes()),
            page.extra.unwrap_or(b"null".to_vec()),
        ]
    });
    write_document(out, head.into_iter().chain(pages));
}

/// An empty 100 x 100 page with one annotation on its lower left quarter. The annotation is object
/// 5 and `appearance`, which it may refer to, is object 6.
pub fn annotated(catalog: &str, annotation: &str, appearance: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let form = "/AcroForm << /Fields [5 0 R] /DR << /Font << /Helv << /Type /Font \
                /Subtype /Type1 /BaseFont /Helvetica >> >> >> >>";
    let objects = [
        format!("<< /Type /Catalog /Pages 2 0 R {form} {catalog} >>").into_bytes(),
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R /Annots [5 0 R] >>"
            .to_vec(),
        stream("", b""),
        format!("<< /Type /Annot /F 4 /Rect [0 0 50 50] {annotation} >>").into_bytes(),
        appearance.to_vec(),
    ];
    write_document(&mut out, objects.into_iter());
    out
}

/// What an annotation looks like: `content` on 50 x 50 points.
pub fn appearance(resources: &str, content: &str) -> Vec<u8> {
    let head = "/Type /XObject /Subtype /Form /BBox [0 0 50 50]";
    let attributes = format!("{head} /Resources << {resources} >>");
    stream(&attributes, content.as_bytes())
}

/// A page with a form that is red and then draws itself.
pub fn endless_form() -> Vec<u8> {
    let resources = "/Resources << /XObject << /F {x} 0 R >> >>";
    let form = "/Type /XObject /Subtype /Form /BBox [0 0 100 100] ";
    // The only page's extra object is number 5.
    let form = format!("{form}{}", resources.replace("{x}", "5"));
    pdf(&[Page {
        attributes: format!("/MediaBox [0 0 100 100] {resources}"),
        content: "/F Do".into(),
        extra: Some(stream(&form, b"1 0 0 rg 0 0 100 100 re f /F Do")),
    }])
}

/// 5 million times "save the state": PDFKit keeps gigabytes while it draws. Compressed, 10 KB do.
pub fn memory_bomb() -> Vec<u8> {
    one_page("", &stream("", &b"q ".repeat(5_000_000)), &[])
}

/// Forms that each draw the next one 20 times, 12 deep: no memory, and no end.
pub fn endless_page() -> Vec<u8> {
    let next = |number: usize| format!("/Resources << /XObject << /F {number} 0 R >> >>");
    let twenty = b"/F Do ".repeat(20);
    let forms: Vec<_> = (0..12)
        .map(|depth| {
            let form = "/Type /XObject /Subtype /Form /BBox [0 0 100 100]";
            stream(&format!("{form} {}", next(6 + depth)), &twenty)
        })
        .chain([appearance("", "1 0 0 rg 0 0 50 50 re f")])
        .collect();
    one_page(&next(5), &stream("", &twenty), &forms)
}

/// `forms` are the objects from number 5 on.
fn one_page(attributes: &str, content: &[u8], forms: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    let head = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R";
    let objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>".to_vec(),
        format!("{head} {attributes} >>").into_bytes(),
        content.to_vec(),
    ];
    write_document(&mut out, objects.into_iter().chain(forms.iter().cloned()));
    out
}

/// One page, `depth` levels down in the page tree.
pub fn deep_tree(depth: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let catalog = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    let levels = (2..2 + depth).map(|number| {
        let (parent, kid) = (number - 1, number + 1);
        let parent = if number == 2 {
            String::new()
        } else {
            format!("/Parent {parent} 0 R")
        };
        format!("<< /Type /Pages /Count 1 /Kids [{kid} 0 R] {parent} >>").into_bytes()
    });
    let page = format!(
        "<< /Type /Page /Parent {} 0 R /MediaBox [0 0 9 9] >>",
        depth + 1
    );
    let objects = std::iter::once(catalog)
        .chain(levels)
        .chain([page.into_bytes()]);
    write_document(&mut out, objects);
    out
}

/// Every page fills up with its own 1000 x 1000 picture: 3 MB decoded.
pub fn picture_book(count: usize) -> TestFile {
    let picture = |seed: usize| {
        let mut value = seed as u32 + 1;
        let noise = (0..3_000_000).map(|_| {
            value = value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (value >> 24) as u8
        });
        let head = "/Type /XObject /Subtype /Image /Width 1000 /Height 1000 \
                    /ColorSpace /DeviceRGB /BitsPerComponent 8";
        stream(head, &noise.collect::<Vec<_>>())
    };
    let pages = (0..count).map(|index| Page {
        attributes: "/MediaBox [0 0 600 600] /Resources << /XObject << /P {x} 0 R >> >>".into(),
        content: "600 0 0 600 0 0 cm /P Do".into(),
        extra: Some(picture(index)),
    });
    let file = TestFile::unwritten();
    write_pdf(&mut File::create(file.path()).unwrap(), count, pages);
    file
}

/// One red page, written by the system. Without `password` it only has an owner's password.
pub fn encrypted(password: Option<&str>) -> TestFile {
    let file = TestFile::unwritten();
    let url = CFURL::from_file_path(file.path()).unwrap();
    let owner = CFString::from_static_str("owner");
    // SAFETY: constant strings of the framework.
    let (owner_key, user_key) = unsafe { (kCGPDFContextOwnerPassword, kCGPDFContextUserPassword) };
    let user = password.map(CFString::from_str);
    let mut keys = vec![owner_key];
    let mut values: Vec<&CFString> = vec![&owner];
    if let Some(user) = &user {
        keys.push(user_key);
        values.push(user);
    }
    let options: CFRetained<CFDictionary<CFString, CFString>> =
        CFDictionary::from_slices(&keys, &values);
    let area = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(100.0, 100.0));
    // SAFETY: `area` outlives the calls, and the options hold strings under string keys.
    let context =
        unsafe { CGPDFContextCreateWithURL(Some(&url), &area, Some(options.as_opaque())) }.unwrap();
    // SAFETY: as above.
    unsafe { CGContext::begin_page(Some(&context), &area) };
    CGContext::set_rgb_fill_color(Some(&context), 1.0, 0.0, 0.0, 1.0);
    CGContext::fill_rect(Some(&context), area);
    CGContext::end_page(Some(&context));
    CGPDFContextClose(Some(&context));
    file
}

/// A process's memory as Activity Monitor counts it, in bytes.
pub fn memory(process: u32) -> u64 {
    // SAFETY: plain numbers, for which zero is valid.
    let mut usage: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
    // SAFETY: `usage` is the struct the flavour asks for.
    let result = unsafe {
        libc::proc_pid_rusage(
            process as i32,
            libc::RUSAGE_INFO_V4,
            (&raw mut usage).cast(),
        )
    };
    assert_eq!(result, 0);
    usage.ri_phys_footprint
}
