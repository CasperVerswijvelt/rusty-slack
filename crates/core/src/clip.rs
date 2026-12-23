//! Video and audio files: which files are clips, what to load for one, and the numbers its
//! controls show. The clip's URL stays out of view data, like other file URLs.

use crate::view::PREVIEW_MAX;
use crate::{ImagePreview, MediaKey};
use slack_store::FileRecord;

/// A longer duration is a wrong one.
const MAX_DURATION_MS: u64 = 24 * 3600 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipKind {
    Video,
    Audio,
}

/// What a clip shows before it plays.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipRow {
    pub kind: ClipKind,
    /// Seconds, when Slack gave it.
    pub duration: Option<f64>,
    /// An audio file's waveform samples ([`wave_bars`]).
    pub wave: Option<Vec<u8>>,
    /// A video's still frame, in the box the video is drawn in.
    pub poster: Option<ImagePreview>,
    /// Bytes.
    pub size: Option<u64>,
}

/// The kind of clip `f` is: from its subtype, then its mimetype, then its filetype.
fn kind(f: &FileRecord) -> Option<ClipKind> {
    match f.clip.subtype.as_deref() {
        Some("slack_video") => return Some(ClipKind::Video),
        Some("slack_audio") => return Some(ClipKind::Audio),
        _ => {}
    }
    match f.mimetype.as_deref().and_then(|m| m.split_once('/')) {
        Some(("video", _)) => return Some(ClipKind::Video),
        Some(("audio", _)) => return Some(ClipKind::Audio),
        // A GIF stays a picture, whatever its filetype says.
        Some(("image", _)) => return None,
        _ => {}
    }
    match f.filetype.as_deref()? {
        "mp4" | "mov" | "m4v" | "webm" => Some(ClipKind::Video),
        "mp3" | "m4a" | "aac" | "wav" | "ogg" | "flac" => Some(ClipKind::Audio),
        _ => None,
    }
}

pub(crate) fn clip_row(f: &FileRecord) -> Option<ClipRow> {
    let kind = kind(f)?;
    Some(ClipRow {
        kind,
        duration: f
            .clip
            .duration_ms
            .filter(|ms| (1..=MAX_DURATION_MS).contains(ms))
            .map(|ms| ms as f64 / 1000.0),
        wave: (kind == ClipKind::Audio && !f.clip.wave.is_empty()).then(|| f.clip.wave.clone()),
        poster: (kind == ClipKind::Video).then(|| poster(f)).flatten(),
        size: f.size,
    })
}

/// The video frame, else the largest thumbnail, fit in a [`PREVIEW_MAX`] square and never
/// upscaled. The box takes the video's size, else the picture's, else 16:9.
fn poster(f: &FileRecord) -> Option<ImagePreview> {
    let thumb = f.thumbs.iter().max_by_key(|t| t.size);
    let (url, dims) = match &f.clip.thumb_video {
        Some(url) => (url, f.clip.thumb_video_w.zip(f.clip.thumb_video_h)),
        None => thumb.map(|t| (&t.url, t.w.zip(t.h)))?,
    };
    let (w, h) = [f.original_w.zip(f.original_h), dims]
        .into_iter()
        .flatten()
        .find(|(w, h)| *w > 0 && *h > 0)
        .unwrap_or((PREVIEW_MAX, PREVIEW_MAX * 9 / 16));
    let scale = (f64::from(PREVIEW_MAX) / f64::from(w.max(h))).min(1.0);
    let fit = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    Some(ImagePreview {
        key: MediaKey(url.clone()),
        display_w: fit(w),
        display_h: fit(h),
    })
}

/// What to download to play `f`: Slack's transcode, else the file itself.
// Loading a clip is the next step: only tests call this yet.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn clip_url(kind: ClipKind, f: &FileRecord) -> Option<&str> {
    let transcoded = match kind {
        ClipKind::Video => f.clip.mp4.as_ref().or(f.clip.mp4_low.as_ref()),
        ClipKind::Audio => f.clip.aac.as_ref(),
    };
    transcoded
        .or(f.url_private_download.as_ref())
        .or(f.url_private.as_ref())
        .map(String::as_str)
}

/// A position or length: "0:12", "1:02:03".
pub fn time_label(seconds: f64) -> String {
    // The cast reads NaN and negatives as 0.
    let s = seconds as u64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// `n` bar heights from 0 to 1: each the peak of its share of `samples`, scaled to the loudest.
/// Empty without samples.
pub fn wave_bars(samples: &[u8], n: usize) -> Vec<f32> {
    let len = samples.len();
    if len == 0 {
        return Vec::new();
    }
    let loudest = f32::from(samples.iter().copied().max().unwrap_or(0).max(1));
    (0..n)
        .map(|i| {
            let start = i * len / n;
            let end = ((i + 1) * len / n).max(start + 1);
            let peak = samples[start..end].iter().copied().max().unwrap_or(0);
            f32::from(peak) / loudest
        })
        .collect()
}

/// The speed after `speed`: 1, 1.5, 2, then 1 again.
pub fn next_speed(speed: f64) -> f64 {
    if speed < 1.25 {
        1.5
    } else if speed < 1.75 {
        2.0
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests;
