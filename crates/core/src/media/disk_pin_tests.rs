//! The two pinned files of the cache, a clip and a PDF: neither unpins the other.

use super::*;

fn keep(cache: &DiskCache, kind: Pinned, seq: u64, name: &str) -> PathBuf {
    cache.start(kind, seq);
    let part = cache.part(kind, seq, name).unwrap();
    fs::write(&part, [0; 60]).unwrap();
    cache.keep(kind, seq, &part, name).unwrap()
}

#[test]
fn a_pdf_and_a_clip_are_pinned_apart() {
    let dir = std::env::temp_dir().join(format!("slack-core-disk-pins-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let cache = DiskCache::new(dir.clone(), 150);
    let clip = keep(&cache, Pinned::Clip, 1, "clip.mp4");
    let pdf = keep(&cache, Pinned::Pdf, 2, "doc.pdf");
    cache.write("a", &[1; 60]).unwrap();
    assert!(clip.exists() && pdf.exists(), "both in use");
    // Closing the PDF unpins it alone.
    cache.start(Pinned::Pdf, 3);
    cache.write("b", &[2; 60]).unwrap();
    assert!(!pdf.exists());
    assert!(clip.exists());
    let _ = fs::remove_dir_all(&dir);
}
