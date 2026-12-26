//! The demo's clips, the newest messages of #help-desk: a portrait video, a video (with a voice
//! reply in its thread), a voice clip, an mp3 and a video that cannot play. The videos, their
//! still frames and the voice clip are made by `clips/make-clips.swift`. Added after `demo::build`, so the pinned
//! main demo stays as it is. Also the temporary folder the demo plays clips from.

use super::{Data, messages};
use slack_store::{ClipRecord, FileRecord, MessageRecord};
use std::fs;
use std::path::PathBuf;

const HELP_DESK: &str = "CDEMOHLP";
const VIDEO: &[u8] = include_bytes!("clips/bench-run.mp4");
const POSTER: &[u8] = include_bytes!("clips/bench-run.jpg");
const PORTRAIT: &[u8] = include_bytes!("clips/reseat.mp4");
const PORTRAIT_POSTER: &[u8] = include_bytes!("clips/reseat.jpg");
const VOICE: &[u8] = include_bytes!("clips/voice.m4a");
/// Under a video's name: no platform plays it.
const BROKEN: &[u8] = b"not a video";
/// 24 ms each.
const MP3_FRAMES: usize = 500;
/// The voice clip's waveform, printed by the script.
const WAVE: [u8; 100] = [
    0, 0, 71, 66, 29, 48, 89, 92, 77, 25, 59, 89, 89, 64, 14, 54, 69, 68, 42, 14, 43, 51, 50, 27,
    16, 43, 50, 47, 24, 0, 0, 0, 0, 0, 36, 64, 66, 54, 16, 38, 55, 55, 37, 7, 26, 31, 30, 16, 4,
    12, 13, 13, 7, 5, 15, 20, 19, 11, 17, 41, 47, 45, 20, 11, 0, 0, 0, 0, 58, 89, 89, 65, 14, 62,
    80, 79, 48, 18, 52, 61, 58, 31, 19, 47, 52, 49, 23, 26, 55, 59, 53, 21, 38, 69, 70, 58, 17, 39,
    0, 0,
];

/// Silence as MPEG-2 layer III: 24 kHz mono, 8 kbit/s, 24 bytes a frame, all zero after the
/// header.
fn mp3() -> Vec<u8> {
    let mut frame = [0; 24];
    frame[..4].copy_from_slice(&[0xff, 0xf3, 0x14, 0xc0]);
    frame.repeat(MP3_FRAMES)
}

/// The bytes and content type of `demo:clip-<name>`.
pub(super) fn bytes(name: &str) -> Option<(Vec<u8>, &'static str)> {
    Some(match name {
        "bench-run.mp4" => (VIDEO.to_vec(), "video/mp4"),
        "bench-run.jpg" => (POSTER.to_vec(), "image/jpeg"),
        "reseat.mp4" => (PORTRAIT.to_vec(), "video/mp4"),
        "reseat.jpg" => (PORTRAIT_POSTER.to_vec(), "image/jpeg"),
        "voice.m4a" => (VOICE.to_vec(), "audio/mp4"),
        "door-chime.mp3" => (mp3(), "audio/mpeg"),
        "rack-camera.mp4" => (BROKEN.to_vec(), "video/mp4"),
        _ => return None,
    })
}

/// File `id` named `name`, whose bytes are `demo:clip-<key>`.
fn file(id: &str, name: &str, key: &str, mime: &str, clip: ClipRecord) -> FileRecord {
    let url = format!("demo:clip-{key}");
    FileRecord {
        id: id.into(),
        name: Some(name.into()),
        title: Some(name.into()),
        mimetype: Some(mime.into()),
        filetype: name.rsplit_once('.').map(|(_, ext)| ext.into()),
        size: bytes(key).map(|(b, _)| b.len() as u64),
        url_private: Some(url.clone()),
        url_private_download: Some(url),
        clip,
        ..FileRecord::default()
    }
}

fn voice(id: &str) -> FileRecord {
    let clip = ClipRecord {
        subtype: Some("slack_audio".into()),
        aac: Some("demo:clip-voice.m4a".into()),
        duration_ms: Some(9_000),
        wave: WAVE.to_vec(),
        ..ClipRecord::default()
    };
    file(id, "audio_message.m4a", "voice.m4a", "audio/mp4", clip)
}

fn message(user: &str, text: &str, at: i64, file: FileRecord) -> MessageRecord {
    let mut m = messages(&[text], HELP_DESK, 1, &[user], 1, at).remove(0);
    m.edited = false;
    m.reply_count = 0;
    m.files = vec![file];
    m
}

/// Adds the clip messages after the newest one of #help-desk, a few minutes apart.
pub(super) fn extend(data: &mut Data) {
    let secs = |m: &MessageRecord| m.ts.split('.').next().unwrap().parse::<i64>().unwrap();
    let end = data.messages.iter().filter(|m| m.channel == HELP_DESK);
    let end = end.map(secs).max().expect("#help-desk has messages");
    let video = ClipRecord {
        mp4: Some("demo:clip-bench-run.mp4".into()),
        duration_ms: Some(10_000),
        thumb_video: Some("demo:clip-bench-run.jpg".into()),
        thumb_video_w: Some(640),
        thumb_video_h: Some(360),
        ..ClipRecord::default()
    };
    let portrait = ClipRecord {
        mp4: Some("demo:clip-reseat.mp4".into()),
        duration_ms: Some(4_000),
        thumb_video: Some("demo:clip-reseat.jpg".into()),
        thumb_video_w: Some(270),
        thumb_video_h: Some(480),
        ..ClipRecord::default()
    };
    let mp3 = ClipRecord {
        duration_ms: Some(MP3_FRAMES as u64 * 24),
        ..ClipRecord::default()
    };
    let mut top = vec![
        message(
            "UDEMO1",
            "The bench run, start to finish",
            end + 300,
            FileRecord {
                original_w: Some(640),
                original_h: Some(360),
                ..file(
                    "FDEMOCLIP1",
                    "bench-run.mp4",
                    "bench-run.mp4",
                    "video/mp4",
                    video,
                )
            },
        ),
        message(
            "UDEMO2",
            "Quicker to say than to type",
            end + 600,
            voice("FDEMOCLIP2"),
        ),
        message(
            "UDEMO5",
            "The new door chime",
            end + 900,
            file(
                "FDEMOCLIP3",
                "door-chime.mp3",
                "door-chime.mp3",
                "audio/mpeg",
                mp3,
            ),
        ),
        message(
            "UDEMO4",
            "This came off the old rack camera",
            end + 1200,
            file(
                "FDEMOCLIP4",
                "rack-camera.mp4",
                "rack-camera.mp4",
                "video/mp4",
                ClipRecord::default(),
            ),
        ),
    ];
    // Older than the rest: the video's thread and the newest rows stay as they are.
    let reseat = file(
        "FDEMOCLIP6",
        "reseat.mp4",
        "reseat.mp4",
        "video/mp4",
        portrait,
    );
    let reseat = message("UDEMO3", "Reseating it, from my phone", end + 150, reseat);
    let mut reply = message("UDEMO3", "My notes on it", end + 400, voice("FDEMOCLIP5"));
    reply.thread_ts = Some(top[0].ts.clone());
    top[0].thread_ts = Some(top[0].ts.clone());
    top[0].latest_reply = Some(reply.ts.clone());
    top[0].reply_count = 1;
    top[0].reply_users = reply.user.iter().cloned().collect();
    let c = data.convs.iter_mut().find(|c| c.id == HELP_DESK);
    c.expect("#help-desk").latest_ts = top.last().map(|m| m.ts.clone());
    data.messages.push(reseat);
    data.messages.extend(top);
    data.messages.push(reply);
}

/// The bytes of a playable video, for the demo's camera.
pub fn video() -> &'static [u8] {
    VIDEO
}

const DIR_PREFIX: &str = "rusty-slack-demo-";

/// This process's folder for demo clips, made when the first one loads; a subfolder per
/// workspace.
pub fn media_dir() -> PathBuf {
    std::env::temp_dir().join(format!("{DIR_PREFIX}{}", std::process::id()))
}

/// Deletes the clips the demo played (at quit). Nothing to do when it played none.
pub fn remove_media() {
    let _ = fs::remove_dir_all(media_dir());
}

/// Deletes the folders of demo processes that were killed. macOS only: its temp folder is the
/// user's own.
pub(crate) fn remove_dead_media() {
    #[cfg(target_os = "macos")]
    for e in fs::read_dir(std::env::temp_dir())
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = e.file_name();
        let pid = name.to_str().and_then(|n| n.strip_prefix(DIR_PREFIX));
        let Some(pid) = pid.and_then(|p| p.parse::<i32>().ok()).filter(|p| *p > 0) else {
            continue;
        };
        // SAFETY: signal 0 only asks whether the process exists.
        let gone = unsafe { libc::kill(pid, 0) } == -1
            && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
        if gone {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}
