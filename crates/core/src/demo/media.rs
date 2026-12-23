//! Demo media generated in code (no files, no network): avatars `demo:avatar-<n>`, team icons
//! `demo:team-<team id>`, images
//! `demo:image-<landscape|wide|portrait|square>` (4:3, 16:9, 3:4, 1:1) and `demo:image-gif`
//! (200 x 150, animated), custom emoji `demo:emoji-demo-dance` (animated GIF, 8 frames) and
//! `demo:emoji-demo-ship`, the clips `demo:clip-<name>` (`demo/clips.rs`), and the files
//! `demo:file-<name>.pdf|zip` (a tiny valid PDF, an empty zip) so a demo download saves something.

use std::borrow::Cow;

const AVATAR: u32 = 72;
const EMOJI: u32 = 64;
const DANCE_FRAMES: u32 = 8;

/// Avatar colours, one per user in turn. With the three patterns, 24 distinct avatars.
const COLOURS: [[u8; 3]; 8] = [
    [0x4a, 0x15, 0x4b],
    [0x1d, 0x9b, 0xd1],
    [0x2b, 0xac, 0x76],
    [0xe0, 0x1e, 0x5a],
    [0xec, 0xb2, 0x2e],
    [0x36, 0xc5, 0xf0],
    [0x7c, 0x3a, 0xed],
    [0xd9, 0x5f, 0x0e],
];

/// The bytes and content type for a `demo:` key; `None` for any other key.
pub(crate) fn generate(key: &str) -> Option<(Vec<u8>, &'static str)> {
    let name = key.strip_prefix("demo:")?;
    if let Some(n) = name.strip_prefix("avatar-") {
        return Some((avatar(n.parse().ok()?), "image/png"));
    }
    if let Some(team) = name.strip_prefix("team-") {
        return Some((team_icon(team), "image/png"));
    }
    // The picture-only GIF of #links: 200 x 150, 12 frames, looping.
    if name == "image-gif" {
        return Some((bouncer(), "image/gif"));
    }
    if let Some(img) = name.strip_prefix("image-") {
        let (w, h, seed) = match img {
            "landscape" => (720, 540, 0),
            "wide" => (720, 405, 1),
            "portrait" => (480, 640, 2),
            "square" => (600, 600, 3),
            _ => return None,
        };
        return Some((scene(w, h, seed), "image/png"));
    }
    // Bytes no decoder takes: the UI keeps the placeholder.
    if name == "corrupt" {
        return Some((b"not an image".to_vec(), "image/png"));
    }
    if let Some(clip) = name.strip_prefix("clip-") {
        return super::clips::bytes(clip);
    }
    if let Some(file) = name.strip_prefix("file-") {
        return match file.rsplit_once('.')?.1 {
            "pdf" => Some((PDF.to_vec(), "application/pdf")),
            "zip" => Some((ZIP.to_vec(), "application/zip")),
            _ => None,
        };
    }
    match name.strip_prefix("emoji-")? {
        "demo-dance" => Some((dance(), "image/gif")),
        "demo-ship" => Some((ship(), "image/png")),
        _ => None,
    }
}

/// A one-page PDF with no content.
const PDF: &[u8] = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\n\
trailer<</Root 1 0 R/Size 4>>\n%%EOF\n";

/// A zip with no entries: just the end-of-central-directory record.
const ZIP: &[u8] = b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";

fn png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().expect("png header");
    writer.write_image_data(rgba).expect("png data");
    writer.finish().expect("png end");
    out
}

/// A rounded square in the user's colour with a lighter pattern: dots, stripes or a ring.
fn avatar(n: u32) -> Vec<u8> {
    let [r, g, b] = COLOURS[n as usize % COLOURS.len()];
    let light = [r / 2 + 128, g / 2 + 128, b / 2 + 128];
    let size = AVATAR as i32;
    let radius = 10;
    let mut px = Vec::with_capacity((AVATAR * AVATAR * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            // Outside the rounded corners: transparent.
            let cx = x.clamp(radius, size - 1 - radius);
            let cy = y.clamp(radius, size - 1 - radius);
            let inside = (x - cx).pow(2) + (y - cy).pow(2) <= radius * radius;
            let on = match n % 3 {
                0 => (x % 18 - 9).pow(2) + (y % 18 - 9).pow(2) < 16,
                1 => (x + y) % 16 < 5,
                _ => {
                    let d = (x - size / 2).pow(2) + (y - size / 2).pow(2);
                    (196..400).contains(&d)
                }
            };
            let [r, g, b] = if on { light } else { [r, g, b] };
            px.extend_from_slice(&[r, g, b, if inside { 255 } else { 0 }]);
        }
    }
    png(AVATAR, AVATAR, &px)
}

/// A rounded square in a colour picked by the team id, with a light block in one corner.
fn team_icon(team: &str) -> Vec<u8> {
    let pick = team
        .bytes()
        .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    let [r, g, b] = COLOURS[pick as usize % COLOURS.len()];
    let size = AVATAR as i32;
    let radius = 14;
    let mut px = Vec::with_capacity((AVATAR * AVATAR * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let cx = x.clamp(radius, size - 1 - radius);
            let cy = y.clamp(radius, size - 1 - radius);
            let inside = (x - cx).pow(2) + (y - cy).pow(2) <= radius * radius;
            let block = (16..40).contains(&x) && (16..40).contains(&y);
            let [r, g, b] = if block { [0xff, 0xff, 0xff] } else { [r, g, b] };
            px.extend_from_slice(&[r, g, b, if inside { 255 } else { 0 }]);
        }
    }
    png(AVATAR, AVATAR, &px)
}

/// Sky, a sun and rolling hills; `seed` picks the palette and the hills' phase.
fn scene(w: u32, h: u32, seed: u32) -> Vec<u8> {
    let skies = [
        ([0x8e, 0xc5, 0xfc], [0xe0, 0xc3, 0xfc]),
        ([0xff, 0x9a, 0x8b], [0xff, 0xd3, 0xa5]),
        ([0x43, 0xc6, 0xac], [0xf8, 0xff, 0xae]),
        ([0x2b, 0x58, 0x76], [0x4e, 0x43, 0x76]),
    ];
    let (top, bottom) = skies[seed as usize % skies.len()];
    let (wf, hf) = (w as f32, h as f32);
    let sun = (wf * 0.7, hf * 0.3, hf.min(wf) * 0.1);
    let phase = seed as f32;
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let t = y as f32 / hf;
        let sky = [0, 1, 2].map(|i| (top[i] as f32 * (1.0 - t) + bottom[i] as f32 * t) as u8);
        for x in 0..w {
            let (xf, yf) = (x as f32, y as f32);
            let far = hf * (0.62 + 0.06 * (xf / wf * 5.0 + phase).sin());
            let near = hf * (0.78 + 0.05 * (xf / wf * 3.0 + phase * 2.0).cos());
            let c = if yf > near {
                [0x2e, 0x6b, 0x3a]
            } else if yf > far {
                [0x4c, 0x9a, 0x55]
            } else if (xf - sun.0).powi(2) + (yf - sun.1).powi(2) < sun.2 * sun.2 {
                [0xff, 0xe0, 0x66]
            } else {
                sky
            };
            px.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    png(w, h, &px)
}

/// A blob that bounces, squashing as it lands: 8 frames, looping.
fn dance() -> Vec<u8> {
    // Index 0 is transparent.
    let palette = [
        0xff, 0xff, 0xff, // clear
        0x8e, 0x44, 0xad, // body
        0x2c, 0x1a, 0x33, // eyes
        0xc8, 0xc8, 0xd0, // shadow
    ];
    let size = EMOJI as i32;
    let mut out = Vec::new();
    {
        let mut enc =
            gif::Encoder::new(&mut out, EMOJI as u16, EMOJI as u16, &palette).expect("gif header");
        enc.set_repeat(gif::Repeat::Infinite).expect("gif loop");
        for f in 0..DANCE_FRAMES {
            let t = f as f32 / DANCE_FRAMES as f32 * std::f32::consts::PI;
            let lift = t.sin();
            // Wide and short on the ground, round in the air.
            let rx = 18.0 + 5.0 * (1.0 - lift);
            let ry = 18.0 - 5.0 * (1.0 - lift);
            let cy = 56.0 - ry - 18.0 * lift;
            let cx = 32.0;
            let mut buf = vec![0u8; (EMOJI * EMOJI) as usize];
            for y in 0..size {
                for x in 0..size {
                    let (xf, yf) = (x as f32 + 0.5, y as f32 + 0.5);
                    let i = (y * size + x) as usize;
                    let shadow_w = 16.0 - 6.0 * lift;
                    if ((xf - cx) / shadow_w).powi(2) + ((yf - 59.0) / 2.5).powi(2) <= 1.0 {
                        buf[i] = 3;
                    }
                    if ((xf - cx) / rx).powi(2) + ((yf - cy) / ry).powi(2) <= 1.0 {
                        let eye = |ex: f32| (xf - ex).powi(2) + (yf - (cy - 3.0)).powi(2) <= 6.0;
                        buf[i] = if eye(cx - 7.0) || eye(cx + 7.0) { 2 } else { 1 };
                    }
                }
            }
            let frame = gif::Frame {
                width: EMOJI as u16,
                height: EMOJI as u16,
                delay: 8,
                dispose: gif::DisposalMethod::Background,
                transparent: Some(0),
                buffer: Cow::Owned(buf),
                ..gif::Frame::default()
            };
            enc.write_frame(&frame).expect("gif frame");
        }
    }
    out
}

/// A ball rolling across a striped floor: the demo's GIF (200 x 150, 12 frames, looping).
fn bouncer() -> Vec<u8> {
    let palette = [
        0x1f, 0x3a, 0x5f, // sky
        0x2b, 0x4f, 0x7e, // floor
        0xf2, 0xc1, 0x4e, // ball
        0xc2, 0x78, 0x1c, // ball shade
    ];
    let (w, h) = (200i32, 150i32);
    let mut out = Vec::new();
    {
        let mut enc =
            gif::Encoder::new(&mut out, w as u16, h as u16, &palette).expect("gif header");
        enc.set_repeat(gif::Repeat::Infinite).expect("gif loop");
        for f in 0..12 {
            let t = f as f32 / 12.0;
            let cx = 30.0 + 140.0 * (0.5 - 0.5 * (t * std::f32::consts::TAU).cos());
            let cy = 112.0 - 60.0 * (t * std::f32::consts::TAU * 2.0).sin().abs();
            let mut buf = vec![0u8; (w * h) as usize];
            for y in 0..h {
                for x in 0..w {
                    let (xf, yf) = (x as f32 + 0.5, y as f32 + 0.5);
                    let i = (y * w + x) as usize;
                    if y >= 124 && (x / 20) % 2 == 0 {
                        buf[i] = 1;
                    }
                    let d = (xf - cx).powi(2) + (yf - cy).powi(2);
                    if d <= 22.0 * 22.0 {
                        buf[i] = if xf - cx + (yf - cy) > 14.0 { 3 } else { 2 };
                    }
                }
            }
            let frame = gif::Frame {
                width: w as u16,
                height: h as u16,
                delay: 6,
                buffer: Cow::Owned(buf),
                ..gif::Frame::default()
            };
            enc.write_frame(&frame).expect("gif frame");
        }
    }
    out
}

/// A sailing boat on a wave.
fn ship() -> Vec<u8> {
    let size = EMOJI as i32;
    let mut px = Vec::with_capacity((EMOJI * EMOJI * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (xf, yf) = (x as f32, y as f32);
            let wave = 54.0 + 2.5 * (xf / 5.0).sin();
            let hull = (40..=50).contains(&y) && x >= 10 + (y - 40) && x <= 54 - (y - 40);
            let mast = (31..=32).contains(&x) && (8..40).contains(&y);
            // Main sail right of the mast, jib left of it.
            let sail = ((10..38).contains(&y) && x > 32 && xf < 33.0 + (yf - 10.0) * 0.7)
                || ((14..38).contains(&y) && x < 31 && xf > 30.0 - (yf - 14.0) * 0.55);
            let c: [u8; 4] = if yf >= wave {
                [0x1d, 0x6f, 0xb8, 255]
            } else if hull {
                [0x8b, 0x4a, 0x2b, 255]
            } else if mast {
                [0x5a, 0x3a, 0x22, 255]
            } else if sail {
                [0xf5, 0xf5, 0xf0, 255]
            } else {
                [0, 0, 0, 0]
            };
            px.extend_from_slice(&c);
        }
    }
    png(EMOJI, EMOJI, &px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_gif_has_multiple_frames() {
        let (bytes, ct) = generate("demo:emoji-demo-dance").unwrap();
        assert_eq!(ct, "image/gif");
        let mut opts = gif::DecodeOptions::new();
        opts.set_color_output(gif::ColorOutput::Indexed);
        let mut dec = opts.read_info(bytes.as_slice()).unwrap();
        let mut frames = 0;
        let mut first: Option<Vec<u8>> = None;
        let mut differs = false;
        while let Some(f) = dec.read_next_frame().unwrap() {
            frames += 1;
            match &first {
                None => first = Some(f.buffer.to_vec()),
                Some(b) => differs |= *b != f.buffer.to_vec(),
            }
        }
        assert_eq!(frames, 8);
        assert!(differs, "the frames move");
    }

    #[test]
    fn demo_images_have_their_aspect() {
        for (name, w, h) in [
            ("landscape", 720, 540),
            ("wide", 720, 405),
            ("portrait", 480, 640),
            ("square", 600, 600),
        ] {
            let (bytes, _) = generate(&format!("demo:image-{name}")).unwrap();
            let info = png::Decoder::new(std::io::Cursor::new(bytes))
                .read_info()
                .unwrap();
            assert_eq!((info.info().width, info.info().height), (w, h), "{name}");
        }
        assert!(generate("demo:avatar-3").is_some());
        assert!(generate("demo:team-TDEMO2").is_some());
        assert!(generate("demo:emoji-demo-ship").is_some());
        assert!(generate("demo:nope").is_none());
        let (pdf, ct) = generate("demo:file-Design spec v2.pdf").unwrap();
        assert!(pdf.starts_with(b"%PDF") && ct == "application/pdf");
        let (zip, ct) = generate("demo:file-icons-10.zip").unwrap();
        assert!(zip.len() == 22 && zip.starts_with(b"PK") && ct == "application/zip");
        assert!(generate("demo:file-notes.txt").is_none());
        assert!(generate("https://files.slack.com/a.png").is_none());
    }
}
