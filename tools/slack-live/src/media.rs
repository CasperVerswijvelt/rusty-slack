//! `media`: what a clip or picture in a self-DM message is made of. Only fixed words, numbers
//! and short type tokens come out: no URL, name, text or byte of the file.

use serde_json::{Value, json};

/// The file fields that hold something to fetch.
pub const URL_FIELDS: [&str; 8] = [
    "url_private",
    "url_private_download",
    "mp4",
    "mp4_low",
    "aac",
    "hls",
    "vtt",
    "thumb_video",
];
/// Most files of one message that are looked at.
pub const MAX_FILES: usize = 4;
/// Largest reply a fetch reads.
pub const MAX_BYTES: usize = 25 * 1024 * 1024;
/// How far a playlist is followed: a variant, then its init segment or first segment.
pub const PLAYLIST_DEPTH: usize = 2;
/// Most codecs reported for one fetch.
pub const MAX_CODECS: usize = 8;
/// Boxes around a sample description: `moov/trak/mdia/minf/stbl`.
const MP4_DEPTH: usize = 5;
/// The codec names a reply may show. The file picks its own bytes, so any other is `other`.
const CODECS: [&str; 24] = [
    "avc1", "avc3", "hvc1", "hev1", "av01", "vp08", "vp09", "mp4v", "mp4a", "Opus", "opus", "ac-3",
    "ec-3", "fLaC", "flac", "alac", "sowt", "twos", "lpcm", "ulaw", "alaw", "samr", "tx3g", "wvtt",
];

/// A known codec with its profile (`mp4a.40.2`, `hvc1.1.6.L93.B0`), else `other`.
fn codec(name: &str) -> String {
    let (family, profile) = name.split_once('.').unwrap_or((name, ""));
    if !CODECS.contains(&family) {
        return "other".to_owned();
    }
    let plain = !profile.is_empty()
        && profile.len() <= 20
        && profile
            .chars()
            .all(|c| c.is_ascii_hexdigit() || matches!(c, '.' | 'L' | 'H' | 'M'));
    match plain {
        true => name.to_owned(),
        false => family.to_owned(),
    }
}

/// A short type name (`video/mp4`, `slack_audio`, `mp4a.40.2`), else only its length.
pub fn token(s: &str) -> String {
    let plain = s.len() <= 40
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '+' | '.' | '_' | '-'));
    match plain {
        true => s.to_owned(),
        false => format!("str({})", s.chars().count()),
    }
}

/// The file object's own facts about a clip.
pub fn facts(file: &Value) -> Value {
    let word = |v: &Value| v.as_str().map(token);
    json!({
        "mimetype": word(&file["mimetype"]),
        "filetype": word(&file["filetype"]),
        "subtype": word(&file["subtype"]),
        "mode": word(&file["mode"]),
        "media_display_type": word(&file["media_display_type"]),
        "duration_ms": file["duration_ms"].as_u64(),
        "waveform_samples": file["audio_wave_samples"].as_array().map(Vec::len),
        "transcription": word(&file["transcription"]["status"]),
        "transcript_preview": file["transcription"]["preview"]["content"].is_string(),
        "hls_embed": file["hls_embed"].is_string(),
    })
}

/// Container and codecs, from the bytes themselves.
pub fn describe(bytes: &[u8]) -> Value {
    let kind = |k: &str| json!({"container": k});
    if bytes.get(4..8) == Some(b"ftyp".as_slice()) {
        let brand = bytes.get(8..12).map(fourcc);
        let mut codecs = Vec::new();
        sample_entries(bytes, 0, &mut codecs);
        return json!({"container": "mp4", "brand": brand, "codecs": codecs});
    }
    if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        let has = |id: &str| bytes.windows(id.len()).any(|w| w == id.as_bytes());
        let codecs: Vec<&str> = ["V_VP8", "V_VP9", "V_AV1", "V_MPEG4/ISO/AVC"]
            .into_iter()
            .chain(["A_OPUS", "A_VORBIS", "A_AAC"])
            .filter(|id| has(id))
            .collect();
        return json!({"container": "webm", "codecs": codecs});
    }
    if bytes.starts_with(b"#EXTM3U") {
        return playlist(&String::from_utf8_lossy(bytes));
    }
    let text = bytes.trim_ascii_start();
    match bytes {
        _ if text.starts_with(b"<") => kind("html"),
        [b'W', b'E', b'B', b'V', b'T', b'T', ..] => kind("vtt"),
        [b'O', b'g', b'g', b'S', ..] => kind("ogg"),
        [b'G', b'I', b'F', b'8', ..] => kind("gif"),
        [0x89, b'P', b'N', b'G', ..] => kind("png"),
        [0xff, 0xd8, ..] => kind("jpeg"),
        [0xff, 0xf1 | 0xf9, ..] => kind("aac-adts"),
        [b'I', b'D', b'3', ..] | [0xff, 0xf2 | 0xf3 | 0xfa | 0xfb, ..] => kind("mpeg-audio"),
        [0x47, ..] if bytes.get(188) == Some(&0x47) => kind("mpeg-ts"),
        _ => kind("unknown"),
    }
}

fn fourcc(b: &[u8]) -> String {
    b.iter()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
        .map(|c| char::from(*c))
        .collect()
}

/// The sample entry names under `moov/trak/mdia/minf/stbl/stsd`.
fn sample_entries(mut data: &[u8], depth: usize, out: &mut Vec<String>) {
    while let Some(head) = data.get(..8) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        // 0 is "to the end"; a 64-bit size (1) only comes on `mdat`, which ends the walk.
        let len = if len == 0 { data.len() } else { len };
        let Some(body) = data.get(8..len) else {
            return;
        };
        match &head[4..] {
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" if depth < MP4_DEPTH => {
                sample_entries(body, depth + 1, out);
            }
            b"stsd" if out.len() < MAX_CODECS => {
                if let Some(name) = body.get(12..16) {
                    out.push(codec(&fourcc(name)));
                }
            }
            _ => {}
        }
        data = &data[len..];
    }
}

fn playlist(text: &str) -> Value {
    let codecs: Vec<String> = text
        .split("CODECS=\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .map(|s| {
            let names = s.split(',').take(MAX_CODECS);
            names.map(|n| codec(n.trim())).collect()
        })
        .unwrap_or_default();
    let uris = text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    json!({"container": "hls", "codecs": codecs, "entries": uris.count(),
        "encrypted": text.contains("#EXT-X-KEY")})
}

/// What a playlist names first: its init segment, else its first variant or segment.
pub fn first_uri(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    if !text.starts_with("#EXTM3U") {
        return None;
    }
    let init = text
        .lines()
        .find(|l| l.starts_with("#EXT-X-MAP:"))
        .and_then(|l| l.split("URI=\"").nth(1))
        .and_then(|s| s.split('"').next());
    init.or_else(|| text.lines().find(|l| !l.is_empty() && !l.starts_with('#')))
        .map(str::trim)
}
