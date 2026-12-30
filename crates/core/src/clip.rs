//! Video and audio files: which files are clips, what to load for one, and the numbers its
//! controls show. The clip's URL stays out of view data, like other file URLs.

use crate::view::{PREVIEW_MAX, ts_num};
use crate::{ClipKey, ImagePreview, MediaKey, MessageRow, Status, ViewState};
use slack_store::FileRecord;
use std::sync::Arc;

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
    /// A video's own size in px, when Slack gave one.
    pub natural: Option<(u32, u32)>,
}

/// The narrowest box of a video: its control bar with a track, and the can't-play buttons.
pub const VIDEO_MIN_W: u32 = 240;
/// The flattest: the bar under the download button.
pub const VIDEO_MIN_H: u32 = 80;

/// Bars of a voice clip's waveform.
pub const WAVE_BARS: usize = 32;

/// How a clip's controls are laid out.
#[derive(Debug, Clone, PartialEq)]
pub enum ClipLayout {
    Video,
    /// Bar heights from 0 to 1.
    Waveform(Vec<f32>),
    /// A name over a position bar.
    Bar,
}

impl ClipRow {
    pub fn layout(&self) -> ClipLayout {
        match (self.kind, &self.wave) {
            (ClipKind::Video, _) => ClipLayout::Video,
            (ClipKind::Audio, Some(w)) => ClipLayout::Waveform(wave_bars(w, WAVE_BARS)),
            (ClipKind::Audio, None) => ClipLayout::Bar,
        }
    }

    /// The box a video is drawn in: its poster's, else 16:9, and no smaller than the controls.
    pub fn video_box(&self) -> (u32, u32) {
        let (w, h) = self.video_size();
        (w.max(VIDEO_MIN_W), h.max(VIDEO_MIN_H))
    }

    /// The box is larger than the video, which is then fitted inside it.
    pub fn padded(&self) -> bool {
        self.video_box() != self.video_size()
    }

    fn video_size(&self) -> (u32, u32) {
        let none = (PREVIEW_MAX, PREVIEW_MAX * 9 / 16);
        self.poster
            .as_ref()
            .map_or(none, |p| (p.display_w, p.display_h))
    }
}

/// The kind of clip `f` is: from its subtype, then its mimetype, then its filetype.
pub(crate) fn clip_kind(f: &FileRecord) -> Option<ClipKind> {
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
    let kind = clip_kind(f)?;
    Some(ClipRow {
        kind,
        duration: f
            .clip
            .duration_ms
            .filter(|ms| (1..=MAX_DURATION_MS).contains(ms))
            .map(|ms| ms as f64 / 1000.0),
        wave: (kind == ClipKind::Audio && !f.clip.wave.is_empty()).then(|| f.clip.wave.clone()),
        poster: (kind == ClipKind::Video).then(|| poster(f)).flatten(),
        natural: (kind == ClipKind::Video).then(|| natural(f)).flatten(),
    })
}

/// The video frame, else the largest thumbnail, fit in a [`PREVIEW_MAX`] square and never
/// upscaled. The box takes the video's size, else the picture's, else 16:9.
fn poster(f: &FileRecord) -> Option<ImagePreview> {
    let thumb = f.thumbs.iter().max_by_key(|t| t.size);
    let url = match &f.clip.thumb_video {
        Some(url) => url,
        None => &thumb?.url,
    };
    let (w, h) = natural(f).unwrap_or((PREVIEW_MAX, PREVIEW_MAX * 9 / 16));
    let scale = (f64::from(PREVIEW_MAX) / f64::from(w.max(h))).min(1.0);
    let fit = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    Some(ImagePreview {
        key: MediaKey(url.clone()),
        display_w: fit(w),
        display_h: fit(h),
    })
}

/// The video's size, else its still frame's.
fn natural(f: &FileRecord) -> Option<(u32, u32)> {
    let frame = match &f.clip.thumb_video {
        Some(_) => f.clip.thumb_video_w.zip(f.clip.thumb_video_h),
        None => {
            let thumb = f.thumbs.iter().max_by_key(|t| t.size);
            thumb.and_then(|t| t.w.zip(t.h))
        }
    };
    [f.original_w.zip(f.original_h), frame]
        .into_iter()
        .flatten()
        .find(|(w, h)| *w > 0 && *h > 0)
}

/// What to download to play `f`: Slack's transcode, else the file itself.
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

/// How far one Left or Right on a position bar seeks, in seconds.
pub const SEEK_STEP: f64 = 5.0;

/// Clip `file_id` of message `ts` among `rows`.
pub fn clip_of<'a>(rows: &'a [Arc<MessageRow>], ts: &str, file_id: &str) -> Option<&'a ClipRow> {
    let row = rows.iter().find(|m| m.ts == ts)?;
    row.files.iter().find(|f| f.id == file_id)?.clip.as_ref()
}

/// Whether the clip `key`, played in the channel's list or in the thread of `thread_root`, is
/// still wanted: its list is shown and its message is not gone from what is loaded.
pub fn clip_still_shown(v: &ViewState, thread_root: Option<&str>, key: &ClipKey) -> bool {
    in_shown(v, thread_root, key) == Some(true)
}

/// Whether the card of thread `root` in the Threads view still draws the clip `key`.
pub fn card_clip_shown(items: &[crate::ThreadItem], root: &str, key: &ClipKey) -> bool {
    items.iter().any(|i| {
        i.channel == key.channel
            && i.thread_ts == root
            && clip_of(&i.rows, &key.ts, &key.file_id).is_some()
    })
}

/// Whether the message or file of the clip `key` is deleted, going by what is shown; false
/// when its list is merely not shown. For a list not shown, [`crate::ClipLoadState::Gone`]
/// tells.
pub fn clip_gone(v: &ViewState, thread_root: Option<&str>, key: &ClipKey) -> bool {
    v.deleted_files.contains(&key.file_id) || in_shown(v, thread_root, key) == Some(false)
}

/// Whether the clip's message still has it in its list; `None` while that list is not shown.
fn in_shown(v: &ViewState, thread_root: Option<&str>, key: &ClipKey) -> Option<bool> {
    let (rows, older, newer, holes) = match thread_root {
        None if v.selected.as_deref() == Some(key.channel.as_str()) => {
            // After a page that did not arrive, the list still has more beyond that end.
            let older = v.has_older || v.older.failed;
            let newer = v.has_newer || v.newer.failed;
            // Cached rows Slack has not sent yet may have holes anywhere.
            let holes = !v.latest_known && !v.has_newer;
            // Loaded and empty, with nothing beyond: its last message is gone.
            let loaded = v.status == Status::Ready && !older && !newer && !holes;
            if v.messages.is_empty() && loaded {
                return Some(false);
            }
            (&v.messages, older, newer, holes)
        }
        None => return None,
        Some(root) => match &v.thread {
            // Cached replies may have holes too.
            Some(t) if t.channel == key.channel && t.root_ts == root => {
                (&t.rows, false, false, t.latest_ts.is_none())
            }
            _ => return None,
        },
    };
    let has = |ts: &str| clip_of(rows, ts, &key.file_id).is_some();
    let rows = rows
        .iter()
        .map(|m| (m.ts.as_str(), m.ts == key.ts && has(&m.ts)));
    Some(listed(rows, &key.ts, older, newer, holes))
}

/// What a player away from the clip's message shows of it.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipInfo {
    pub sender: String,
    pub title: String,
    /// A video's still frame, shown until the video draws.
    pub poster: Option<ImagePreview>,
}

/// Of clip `file_id` of message `ts` among `rows`: the sender as its row names them
/// ([`MessageRow::author`]) and the title its file is shown under. Take it while the row is
/// loaded.
pub fn clip_info(rows: &[Arc<MessageRow>], ts: &str, file_id: &str) -> Option<ClipInfo> {
    let row = rows.iter().find(|m| m.ts == ts)?;
    let file = row.files.iter().find(|f| f.id == file_id)?;
    let clip = file.clip.as_ref()?;
    Some(ClipInfo {
        sender: row.author.clone(),
        title: file.name.clone(),
        poster: clip.poster.clone(),
    })
}

/// Whether message `ts` still stands, going by the loaded `rows` (ts, has the file), oldest
/// first. In them: it has the file. Not in them: only outside their range, where `older` or
/// `newer` rows are not loaded, or anywhere when the rows may have `holes`. No rows at all say
/// nothing (they are loading).
fn listed<'a>(
    rows: impl Iterator<Item = (&'a str, bool)>,
    ts: &str,
    older: bool,
    newer: bool,
    holes: bool,
) -> bool {
    let mut ends: Option<(&str, &str)> = None;
    for (at, has) in rows {
        if at == ts {
            return has;
        }
        ends = Some((ends.map_or(at, |e| e.0), at));
    }
    holes
        || ends.is_none_or(|(first, last)| {
            (older && ts_num(ts) < ts_num(first)) || (newer && ts_num(ts) > ts_num(last))
        })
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

/// The played part of a clip, 0 to 1; 0 while its length is unknown.
pub fn fraction(position: f64, duration: Option<f64>) -> f32 {
    match duration {
        Some(d) if d > 0.0 => (position / d).clamp(0.0, 1.0) as f32,
        _ => 0.0,
    }
}

/// The position under the pointer at `x` of a bar `width` wide, whose knob is `knob` wide.
pub fn seek_at(x: f32, width: f32, knob: f32, duration: f64) -> f64 {
    let travel = width - knob;
    if travel <= 0.0 {
        return 0.0;
    }
    f64::from(((x - knob / 2.0) / travel).clamp(0.0, 1.0)) * duration
}

/// The time beside a sound's position: its length before it started, then where it is.
pub fn audio_time(layout: &ClipLayout, position: f64, duration: Option<f64>) -> Option<String> {
    if position <= 0.0 {
        return duration.map(time_label);
    }
    let at = time_label(position);
    Some(match duration {
        Some(d) if *layout == ClipLayout::Bar => format!("{at} / {}", time_label(d)),
        _ => at,
    })
}

/// The large view's time: "0:12 / 0:42", or the position alone while the length is unknown.
pub fn time_of(position: f64, duration: Option<f64>) -> String {
    let at = time_label(position);
    match duration {
        Some(d) => format!("{at} / {}", time_label(d)),
        None => at,
    }
}

/// What a position bar is called.
pub fn position_name(position: f64, duration: Option<f64>) -> String {
    let at = time_label(position);
    match duration {
        Some(d) => format!("Position, {at} of {}", time_label(d)),
        None => format!("Position, {at}"),
    }
}

/// What a control of one clip is called: "Speed 1x, chime.mp3".
pub fn control_name(what: &str, file: &str) -> String {
    format!("{what}, {file}")
}

/// "1x", "1.5x", "2x".
pub fn speed_label(speed: f64) -> String {
    format!("{speed}x")
}

/// The speed button. It starts with what the button shows, so saying that presses it.
pub fn speed_name(speed: f64, file: &str) -> String {
    control_name(&format!("{} speed", speed_label(speed)), file)
}

/// The speed a clip plays at until its own button changes it (`Settings::clip_speed`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ClipSpeed {
    #[default]
    #[serde(rename = "1")]
    Normal,
    #[serde(rename = "1.5")]
    Faster,
    #[serde(rename = "2")]
    Double,
}

impl ClipSpeed {
    pub const ALL: [ClipSpeed; 3] = [Self::Normal, Self::Faster, Self::Double];

    pub fn rate(self) -> f64 {
        match self {
            Self::Normal => 1.0,
            Self::Faster => 1.5,
            Self::Double => 2.0,
        }
    }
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
