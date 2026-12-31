use super::*;
use crate::{ConvView, Status};
use slack_store::{ClipRecord, FileRecord, ThumbRecord};

fn record(mime: &str, filetype: &str) -> FileRecord {
    let text = |s: &str| Some(s.to_string()).filter(|s| !s.is_empty());
    FileRecord {
        id: "F1".into(),
        mimetype: text(mime),
        filetype: text(filetype),
        url_private: Some("https://files/plain".into()),
        url_private_download: Some("https://files/download".into()),
        ..FileRecord::default()
    }
}

fn row(f: &FileRecord) -> Option<ClipRow> {
    crate::view::file_row(f).clip
}

#[test]
fn video_url_falls_back() {
    let mut f = record("video/quicktime", "mov");
    f.clip.mp4 = Some("https://files/a.mp4".into());
    f.clip.mp4_low = Some("https://files/low.mp4".into());
    f.clip.aac = Some("https://files/a.aac".into());
    let url = |f: &FileRecord| clip_url(ClipKind::Video, f).map(str::to_owned);
    assert_eq!(url(&f).as_deref(), Some("https://files/a.mp4"));
    f.clip.mp4 = None;
    assert_eq!(url(&f).as_deref(), Some("https://files/low.mp4"));
    f.clip.mp4_low = None;
    assert_eq!(url(&f).as_deref(), Some("https://files/download"));
    f.url_private_download = None;
    assert_eq!(url(&f).as_deref(), Some("https://files/plain"));
    f.url_private = None;
    assert_eq!(url(&f), None);
}

#[test]
fn audio_url_falls_back() {
    let mut f = record("audio/mp4", "m4a");
    f.clip.mp4 = Some("https://files/a.mp4".into());
    f.clip.aac = Some("https://files/a.aac".into());
    assert_eq!(clip_url(ClipKind::Audio, &f), Some("https://files/a.aac"));
    f.clip.aac = None;
    assert_eq!(
        clip_url(ClipKind::Audio, &f),
        Some("https://files/download")
    );
}

#[test]
fn clip_kind_from_subtype_then_mimetype() {
    let kind = |subtype: Option<&str>, mime: &str, filetype: &str| {
        let mut f = record(mime, filetype);
        f.clip.subtype = subtype.map(Into::into);
        row(&f).map(|c| c.kind)
    };
    let (video, audio) = (Some(ClipKind::Video), Some(ClipKind::Audio));
    assert_eq!(kind(Some("slack_audio"), "video/quicktime", "mov"), audio);
    assert_eq!(kind(Some("slack_video"), "audio/webm", "webm"), video);
    assert_eq!(kind(Some("other"), "video/mp4", "mp3"), video);
    assert_eq!(kind(None, "audio/mpeg", "mp4"), audio);
    assert_eq!(kind(None, "", "mov"), video);
    assert_eq!(kind(None, "application/octet-stream", "mp3"), audio);
    assert_eq!(kind(None, "", "zip"), None);
}

#[test]
fn an_image_or_pdf_is_no_clip() {
    let mut gif = record("image/gif", "gif");
    gif.clip.mp4 = Some("https://files/a.mp4".into());
    assert_eq!(row(&gif), None);
    assert_eq!(row(&record("image/png", "png")), None);
    assert_eq!(row(&record("application/pdf", "pdf")), None);
}

#[test]
fn a_clip_row_has_its_length_and_wave() {
    let mut f = record("audio/mp4", "m4a");
    f.clip.duration_ms = Some(12_500);
    f.clip.wave = vec![1, 2, 3];
    let c = row(&f).unwrap();
    assert_eq!(c.duration, Some(12.5));
    assert_eq!(c.wave, Some(vec![1, 2, 3]));
    assert_eq!(c.poster, None);
    for odd in [0, u64::MAX, 25 * 3600 * 1000] {
        f.clip.duration_ms = Some(odd);
        assert_eq!(row(&f).unwrap().duration, None, "{odd}");
    }
    f.clip.wave = Vec::new();
    assert_eq!(row(&f).unwrap().wave, None);
}

#[test]
fn a_video_poster_is_its_frame_else_a_thumbnail() {
    let mut f = record("video/mp4", "mp4");
    f.thumbs = [360, 720]
        .map(|size| ThumbRecord {
            size,
            url: format!("https://files/t{size}"),
            w: None,
            h: None,
        })
        .into();
    f.clip = ClipRecord {
        thumb_video: Some("https://files/frame".into()),
        thumb_video_w: Some(1280),
        thumb_video_h: Some(720),
        ..ClipRecord::default()
    };
    let poster = |f: &FileRecord| {
        let p = row(f).unwrap().poster.unwrap();
        (p.key.0, p.display_w, p.display_h)
    };
    assert_eq!(poster(&f), ("https://files/frame".into(), 288, 162));
    // The video's own size wins over the frame's.
    (f.original_w, f.original_h) = (Some(100), Some(200));
    assert_eq!(poster(&f), ("https://files/frame".into(), 100, 200));
    f.clip.thumb_video = None;
    (f.original_w, f.original_h) = (None, None);
    (f.clip.thumb_video_w, f.clip.thumb_video_h) = (None, None);
    assert_eq!(poster(&f), ("https://files/t720".into(), 288, 162));
    f.thumbs = Vec::new();
    assert_eq!(row(&f).unwrap().poster, None);
    let file = crate::view::file_row(&f);
    assert!(file.preview.is_none() && file.full.is_none());
}

#[test]
fn wave_bars_keep_peaks_and_handle_none_or_empty() {
    assert_eq!(wave_bars(&[0, 100, 10, 50], 2), vec![1.0, 0.5]);
    assert_eq!(wave_bars(&[25, 50], 4), vec![0.5, 0.5, 1.0, 1.0]);
    assert_eq!(wave_bars(&[0, 0, 0], 2), vec![0.0, 0.0]);
    assert!(wave_bars(&[], 4).is_empty());
    assert!(wave_bars(&[1, 2], 0).is_empty());
}

#[test]
fn time_label_formats() {
    assert_eq!(time_label(0.0), "0:00");
    assert_eq!(time_label(12.9), "0:12");
    assert_eq!(time_label(64.0), "1:04");
    assert_eq!(time_label(3723.0), "1:02:03");
    assert_eq!(time_label(-3.0), "0:00");
    assert_eq!(time_label(f64::NAN), "0:00");
}

#[test]
fn speed_cycles() {
    assert_eq!(next_speed(1.0), 1.5);
    assert_eq!(next_speed(1.5), 2.0);
    assert_eq!(next_speed(2.0), 1.0);
}

/// [`listed`] for a clip of message "5.0" among rows `rows` (ts, has the file).
fn still(rows: &[(&str, bool)], older: bool, newer: bool) -> bool {
    listed(rows.iter().copied(), "5.0", older, newer, false)
}

#[test]
fn a_clip_stays_while_its_message_has_the_file() {
    assert!(still(&[("4.0", false), ("5.0", true)], false, false));
    assert!(
        !still(&[("5.0", false)], false, false),
        "the file is removed"
    );
}

#[test]
fn a_clip_stops_when_its_message_is_gone_from_what_is_loaded() {
    assert!(
        !still(&[("4.0", true), ("6.0", true)], true, true),
        "deleted"
    );
    assert!(
        !still(&[("4.0", true)], false, false),
        "the newest, deleted"
    );
    assert!(
        !still(&[("6.0", true)], false, false),
        "the oldest, deleted"
    );
}

#[test]
fn a_clip_outlives_rows_that_are_not_loaded() {
    assert!(still(&[], false, false), "rows still loading");
    assert!(
        still(&[("6.0", true)], true, false),
        "older rows not loaded"
    );
    assert!(
        still(&[("4.0", true)], false, true),
        "newer rows not loaded"
    );
}

fn of_kind(kind: ClipKind, wave: Option<Vec<u8>>) -> ClipRow {
    ClipRow {
        kind,
        duration: None,
        wave,
        poster: None,
        natural: None,
    }
}

#[test]
fn the_layout_follows_the_kind_and_the_waveform() {
    assert_eq!(of_kind(ClipKind::Video, None).layout(), ClipLayout::Video);
    assert_eq!(of_kind(ClipKind::Audio, None).layout(), ClipLayout::Bar);
    let ClipLayout::Waveform(bars) = of_kind(ClipKind::Audio, Some(vec![4, 8])).layout() else {
        panic!("a waveform");
    };
    assert_eq!(bars.len(), WAVE_BARS);
    assert_eq!((bars[0], bars[WAVE_BARS - 1]), (0.5, 1.0));
}

/// The control bar and the can't-play buttons need room.
#[test]
fn a_portrait_or_flat_videos_box_holds_the_controls() {
    let boxed = |w, h| {
        let mut c = of_kind(ClipKind::Video, None);
        c.poster = Some(ImagePreview {
            key: MediaKey("p".into()),
            display_w: w,
            display_h: h,
        });
        (c.video_box(), c.padded())
    };
    assert_eq!(boxed(162, 288), ((VIDEO_MIN_W, 288), true));
    assert_eq!(boxed(288, 30), ((288, VIDEO_MIN_H), true));
    assert_eq!(boxed(288, 162), ((288, 162), false));
}

#[test]
fn position_and_pointer_map_to_each_other() {
    assert_eq!(fraction(3.0, Some(12.0)), 0.25);
    assert_eq!(fraction(20.0, Some(12.0)), 1.0);
    assert_eq!(fraction(3.0, None), 0.0);
    // The knob's centre runs from half a knob to half a knob before the end.
    assert_eq!(seek_at(5.0, 110.0, 10.0, 8.0), 0.0);
    assert_eq!(seek_at(55.0, 110.0, 10.0, 8.0), 4.0);
    assert_eq!(seek_at(200.0, 110.0, 10.0, 8.0), 8.0);
    assert_eq!(seek_at(-3.0, 100.0, 0.0, 8.0), 0.0);
    assert_eq!(seek_at(5.0, 0.0, 0.0, 8.0), 0.0);
}

#[test]
fn the_texts_of_the_controls() {
    let wave = ClipLayout::Waveform(Vec::new());
    let time = |l: &ClipLayout, at, d| audio_time(l, at, d);
    assert_eq!(time(&wave, 0.0, Some(64.0)).as_deref(), Some("1:04"));
    assert_eq!(time(&wave, 12.0, Some(64.0)).as_deref(), Some("0:12"));
    assert_eq!(time(&wave, 0.0, None), None);
    let bar = ClipLayout::Bar;
    assert_eq!(time(&bar, 0.0, Some(64.0)).as_deref(), Some("1:04"));
    assert_eq!(time(&bar, 12.0, Some(64.0)).as_deref(), Some("0:12 / 1:04"));
    assert_eq!(time(&bar, 12.0, None).as_deref(), Some("0:12"));
    assert_eq!(position_name(12.0, Some(64.0)), "Position, 0:12 of 1:04");
    assert_eq!(control_name("Speed 1x", "chime.mp3"), "Speed 1x, chime.mp3");
    assert_eq!(position_name(0.0, None), "Position, 0:00");
    assert_eq!(speed_name(1.5, "chime.mp3"), "1.5x speed, chime.mp3");
    assert_eq!(speed_label(1.0), "1x");
    assert_eq!(speed_label(1.5), "1.5x");
}

/// A channel view with no rows left, as after its only message was deleted.
#[test]
fn an_emptied_channel_is_not_a_loading_one() {
    let key = ClipKey {
        channel: "C1".into(),
        ts: "5.0".into(),
        file_id: "F1".into(),
    };
    let mut v = ViewState {
        status: Status::Ready,
        open: ConvView {
            selected: Some("C1".into()),
            latest_known: true,
            ..Default::default()
        },
        ..ViewState::default()
    };
    assert!(!clip_still_shown(&v, None, &key));
    v.has_newer = true;
    assert!(
        clip_still_shown(&v, None, &key),
        "a jump's rows are loading"
    );
    v.has_newer = false;
    v.status = Status::Loading;
    assert!(clip_still_shown(&v, None, &key));
}

/// A page that did not arrive leaves `has_older` false with more on Slack.
#[test]
fn a_list_with_a_failed_page_is_not_complete() {
    let key = ClipKey {
        channel: "C1".into(),
        ts: "5.0".into(),
        file_id: "F1".into(),
    };
    let failed = || crate::PageState {
        failed: true,
        ..Default::default()
    };
    let view = |ts: &[&str]| {
        let mut m = crate::model::Model::default();
        m.open.selected = Some("C1".into());
        let message =
            |ts: &&str| serde_json::from_value(serde_json::json!({"ts": ts, "text": "x"})).unwrap();
        let messages = ts.iter().map(message).collect();
        m.open.messages.set(crate::sync::records("C1", messages));
        m.open.window.latest_known = true;
        let mut v = m.view(chrono_tz::UTC);
        v.status = Status::Ready;
        v
    };
    for (row, older_end) in [("9.0", true), ("1.0", false)] {
        let mut v = view(&[row]);
        assert!(clip_gone(&v, None, &key), "nothing failed");
        if older_end {
            v.older = failed();
        } else {
            v.newer = failed();
            v.has_newer = false;
        }
        assert!(!clip_gone(&v, None, &key), "older end: {older_end}");
    }
    let mut v = view(&[]);
    v.older = failed();
    assert!(!clip_gone(&v, None, &key), "no rows, and a failed page");
}

/// Cached rows shown while Slack is asked may end before the clip, have a hole where it is,
/// or be none at all.
#[test]
fn cached_rows_are_not_the_newest_until_slack_sent_them() {
    let key = ClipKey {
        channel: "C1".into(),
        ts: "5.0".into(),
        file_id: "F1".into(),
    };
    let message =
        |ts: &str| serde_json::from_value(serde_json::json!({"ts": ts, "text": "x"})).unwrap();
    for cached in [&["1.0"][..], &["1.0", "9.0"], &[]] {
        let mut m = crate::model::Model::default();
        let rows = cached.iter().map(|ts| message(ts)).collect();
        m.open("C1".into(), crate::sync::records("C1", rows), false);
        let mut v = m.view(chrono_tz::UTC);
        v.status = Status::Ready;
        assert!(!clip_gone(&v, None, &key), "cached: {cached:?}");
        v.latest_known = true;
        v.has_older = false;
        assert!(clip_gone(&v, None, &key), "Slack's rows: {cached:?}");
    }
}

/// The same for a thread: its cached replies show while the replies are fetched.
#[test]
fn a_cached_thread_is_not_complete() {
    let key = ClipKey {
        channel: "C1".into(),
        ts: "5.0".into(),
        file_id: "F1".into(),
    };
    let reply = |ts| serde_json::from_value(serde_json::json!({"ts": ts, "text": "x"})).unwrap();
    let replies = vec![reply("4.0"), reply("9.0")];
    let mut m = crate::model::Model::default();
    m.open.thread = Some(crate::model::Thread {
        channel: "C1".into(),
        root_ts: "4.0".into(),
        messages: crate::sync::records("C1", replies).into(),
        complete: false,
        counted: Default::default(),
    });
    let v = m.view(chrono_tz::UTC);
    assert!(!clip_gone(&v, Some("4.0"), &key));
    m.open.thread.as_mut().unwrap().complete = true;
    let v = m.view(chrono_tz::UTC);
    assert!(clip_gone(&v, Some("4.0"), &key));
}

#[test]
fn not_shown_is_not_gone() {
    let key = ClipKey {
        channel: "C1".into(),
        ts: "5.0".into(),
        file_id: "F1".into(),
    };
    let mut v = ViewState {
        status: Status::Ready,
        open: ConvView {
            selected: Some("C2".into()),
            latest_known: true,
            ..Default::default()
        },
        ..ViewState::default()
    };
    assert!(!clip_still_shown(&v, None, &key));
    assert!(!clip_gone(&v, None, &key), "another conversation");
    assert!(!clip_gone(&v, Some("4.0"), &key), "another thread");
    v.open.selected = Some("C1".into());
    assert!(clip_gone(&v, None, &key), "shown, and not in its rows");
    v.open.selected = None;
    v.deleted_files = Arc::new(["F1".to_string()].into());
    assert!(clip_gone(&v, None, &key), "its file, wherever you are");
}

#[test]
fn a_clip_row_keeps_the_videos_own_size() {
    let mut f = record("video/mp4", "mp4");
    assert_eq!(row(&f).unwrap().natural, None);
    f.clip.thumb_video = Some("https://files/poster".into());
    f.clip.thumb_video_w = Some(1280);
    f.clip.thumb_video_h = Some(720);
    assert_eq!(row(&f).unwrap().natural, Some((1280, 720)));
    (f.original_w, f.original_h) = (Some(1920), Some(1080));
    assert_eq!(row(&f).unwrap().natural, Some((1920, 1080)));
}

#[test]
fn the_large_views_time_has_both() {
    assert_eq!(time_of(0.0, Some(42.0)), "0:00 / 0:42");
    assert_eq!(time_of(12.4, Some(42.0)), "0:12 / 0:42");
    assert_eq!(time_of(12.0, None), "0:12");
}
