//! The written end of two Northwind channels: a working conversation with a thread in #general
//! and a photo in #hardware. They follow the generated history, so snaps show talk that reads.

use super::*;
use crate::demo::{join, reaction};

/// (minutes before the newest time of the workspace, author, text, reactions).
type Line = (
    i64,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static [&'static str])],
);

const GENERAL_TALK: [Line; 11] = [
    (
        84,
        "UNWL3",
        "The oscilloscope is back from calibration. It is on the bench by the window.",
        &[],
    ),
    (
        80,
        "UNWL5",
        "Standup is at 10:00 tomorrow, the small room is booked.",
        &[],
    ),
    (75, "UNWL3", "Works for me.", &[]),
    (
        68,
        "UNWL4",
        "The dashboard was slow again this morning, over 8 seconds to load at nine.",
        &[],
    ),
    (
        64,
        "UNWL1",
        "Found it in the traces. The first request of the week rebuilds `weekly_summary` \
         while the page waits.",
        &[],
    ),
    (
        59,
        "UNWL4",
        "Can we build it on Sunday night, before anyone asks for it?",
        &[],
    ),
    (
        50,
        "UNWL2",
        "Support has two tickets about this. I will tell both customers a fix is coming \
         this week.",
        &[("+1", &["UNWL1", "UNWL4"])],
    ),
    (
        44,
        "UNWL6",
        "I started the <https://example.com/docs/notes-2-4|notes for 2.4>. Please add \
         what is missing before noon tomorrow.",
        &[("eyes", &["UNWL0", "UNWL5"])],
    ),
    (
        39,
        "UNWL5",
        "<@UNWL0> can you check the firmware section? You know the sensor changes best.",
        &[],
    ),
    (
        36,
        "UNWL0",
        "Yes, I will go through it this afternoon.",
        &[],
    ),
    (
        31,
        "UNWL4",
        "The change for the Sunday build is ready for review.",
        &[("tada", &["UNWL1"])],
    ),
];
/// The line of [`GENERAL_TALK`] with the thread, and its replies.
const THREAD_ROOT: usize = 5;
const THREAD: [(i64, &str, &str); 4] = [
    (
        57,
        "UNWL1",
        "Yes. The job runner can do that, it is a few lines of config.",
    ),
    (
        56,
        "UNWL5",
        "22:00 is quiet. The backup only starts at midnight.",
    ),
    (
        54,
        "UNWL4",
        "Good. I will have it in review this afternoon.",
    ),
    (53, "UNWL1", "I will compare the load times next Monday."),
];

const HARDWARE_TALK: [Line; 3] = [
    (
        152,
        "UNWL4",
        "Is the roof sensor up? I want to start logging today.",
        &[],
    ),
    (
        146,
        "UNWL3",
        "Mounted and powered. This is the view from where it sits, facing south.",
        &[("+1", &["UNWL0", "UNWL4"])],
    ),
    (
        141,
        "UNWL0",
        "Readings are coming in every 30 seconds.",
        &[],
    ),
];
/// The line of [`HARDWARE_TALK`] with the photo.
const PHOTO: usize = 1;

fn message(channel: &str, secs: i64, seq: usize, user: &str, text: &str) -> MessageRecord {
    MessageRecord {
        root: None,
        channel: channel.into(),
        ts: format!("{secs}.{seq:06}"),
        user: Some(user.into()),
        text: text.into(),
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        bot_id: None,
        app_id: None,
        bot: None,
        thread_ts: None,
        latest_reply: None,
        reply_users: Vec::new(),
        reactions: Vec::new(),
        files: Vec::new(),
        files_deleted: false,
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
    }
}

fn lines(channel: &str, talk: &[Line], end: i64) -> Vec<MessageRecord> {
    talk.iter()
        .map(|&(before, user, text, reactions)| {
            let mut m = message(channel, end - before * 60, 100, user, text);
            m.reactions = reactions.iter().map(|&(n, u)| reaction(n, u)).collect();
            m
        })
        .collect()
}

/// Appends the written lines of `channel`, if it has any, to its history.
pub(super) fn append(
    channel: &str,
    top: &mut Vec<MessageRecord>,
    replies: &mut Vec<MessageRecord>,
    end: i64,
) {
    if channel == GENERAL {
        let mut talk = lines(channel, &GENERAL_TALK, end);
        let root = &mut talk[THREAD_ROOT];
        root.thread_ts = Some(root.ts.clone());
        root.reply_count = THREAD.len() as u32;
        for (k, (before, user, text)) in THREAD.into_iter().enumerate() {
            let mut m = message(channel, end - before * 60, 101 + k, user, text);
            m.thread_ts = root.thread_ts.clone();
            root.latest_reply = Some(m.ts.clone());
            join(&mut root.reply_users, m.user.as_deref());
            replies.push(m);
        }
        top.extend(talk);
    } else if channel == HARDWARE {
        let mut talk = lines(channel, &HARDWARE_TALK, end);
        talk[PHOTO].files.push(FileRecord {
            thumbs: vec![ThumbRecord {
                size: 720,
                url: "demo:image-landscape".into(),
                w: Some(720),
                h: Some(540),
            }],
            original_w: Some(720),
            original_h: Some(540),
            url_private: Some("demo:image-landscape".into()),
            url_private_download: Some("demo:image-landscape".into()),
            ..file("FNWL2I", "roof-view.png", "image/png", "png")
        });
        top.extend(talk);
    }
}
