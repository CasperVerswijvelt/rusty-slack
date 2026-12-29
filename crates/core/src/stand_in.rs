//! What a list of messages or a notification says of a message without text.

use crate::clip::ClipKind;
use crate::mrkdwn::NameLookup;
use crate::notify::plain;
use crate::said::{NOTHING, blocks_text};
use crate::said::{attributed, is_me, sender};
use slack_store::{AttachmentRecord, BlockRecord, FileRecord, MessageRecord};
use std::collections::HashSet;

/// What stands in for the text of a message that has none.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StandIn {
    /// What was done, as after a name: "sent a picture: name.png".
    Did(String),
    /// What an attachment or a picture says.
    Title(String),
}

impl StandIn {
    /// As the whole line: "Sent a picture: name.png".
    pub fn line(self) -> String {
        match self {
            StandIn::Did(did) => {
                let mut chars = did.chars();
                chars
                    .next()
                    .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
            }
            StandIn::Title(title) => title,
        }
    }

    /// As your own in a list of last messages.
    pub fn yours(self) -> String {
        match self {
            StandIn::Did(did) => format!("You {did}"),
            StandIn::Title(title) => format!("You: {title}"),
        }
    }
}

/// The stand-in of `msg`: its files, else the message it shares, else what an attachment says,
/// else its picture.
/// `None` when it has none of those. A deleted file (`deleted`: by id) is not named.
pub(crate) fn stand_in(
    msg: &MessageRecord,
    names: &impl NameLookup,
    deleted: &HashSet<String>,
) -> Option<StandIn> {
    let files: Vec<&FileRecord> = (msg.files.iter())
        .filter(|f| !deleted.contains(&f.id))
        .collect();
    if !files.is_empty() {
        return Some(StandIn::Did(sent(&files)));
    }
    if msg.files_deleted || !msg.files.is_empty() {
        return Some(StandIn::Did("sent a file".into()));
    }
    if msg
        .attachments
        .iter()
        .any(|a| a.is_share || a.is_msg_unfurl)
    {
        return Some(StandIn::Did("shared a message".into()));
    }
    let title = (msg.attachments.iter())
        .map(|a| plain(&attachment(a), names))
        .find(|t| !t.is_empty());
    let picture = |b: &BlockRecord| match b {
        BlockRecord::Image { alt, .. } => Some(match alt.as_deref().and_then(file_name) {
            Some(alt) => StandIn::Title(alt),
            None => StandIn::Did("sent a picture".into()),
        }),
        _ => None,
    };
    title
        .map(StandIn::Title)
        .or_else(|| msg.blocks.iter().find_map(picture))
}

/// The first thing an attachment says, as mrkdwn.
fn attachment(a: &AttachmentRecord) -> String {
    let blocks = blocks_text(&a.blocks);
    let own = [&a.title, &a.fallback, &a.pretext, &a.text];
    let mut words = own.into_iter().flatten().chain([&blocks]);
    let said = words.find(|w| !w.trim().is_empty());
    said.cloned().unwrap_or_default()
}

fn is_picture(f: &FileRecord) -> bool {
    (f.mimetype.as_deref()).is_some_and(|m| m.starts_with("image/"))
}

/// A file's name as a files-only line says it: on one line. `None` for an empty one.
pub(crate) fn file_name(name: &str) -> Option<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
}

/// "sent a picture: name.png", "sent 3 files"; `files` is not empty.
fn sent(files: &[&FileRecord]) -> String {
    let [f] = files else {
        let what = match files.iter().all(|f| is_picture(f)) {
            true => "pictures",
            false => "files",
        };
        return format!("sent {} {what}", files.len());
    };
    // A recorded voice clip has a made up name.
    if f.clip.subtype.as_deref() == Some("slack_audio") {
        return "sent a voice message".into();
    }
    let what = if crate::clip::clip_kind(f) == Some(ClipKind::Video) {
        "video"
    } else if is_picture(f) {
        "picture"
    } else {
        "file"
    };
    let name = [&f.name, &f.title]
        .into_iter()
        .flatten()
        .find_map(|n| file_name(n));
    match name {
        Some(name) => format!("sent a {what}: {name}"),
        None => format!("sent a {what}"),
    }
}

/// `msg` on one line: its text ([`plain`]), else its [`stand_in`], else that there is nothing.
pub(crate) fn line(
    msg: &MessageRecord,
    names: &impl NameLookup,
    deleted: &HashSet<String>,
) -> String {
    let text = plain(&msg.text, names);
    match text.is_empty() {
        true => stand_in(msg, names, deleted).map_or_else(|| NOTHING.into(), StandIn::line),
        false => text,
    }
}

/// [`line`] as a preview that names nobody shows it: a `/me` message with its sender.
pub(crate) fn named_line(
    msg: &MessageRecord,
    names: &impl NameLookup,
    deleted: &HashSet<String>,
) -> String {
    let text = line(msg, names, deleted);
    let subtype = msg.subtype.as_deref();
    match is_me(subtype) {
        true => attributed(&sender(msg, names), &text, subtype),
        false => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::custom_emoji::CustomEmoji;
    use crate::display::{Display, NameForm};
    use crate::model::{Names, Users};

    fn file(name: &str, mimetype: &str) -> FileRecord {
        serde_json::from_value(serde_json::json!({
            "id": name, "name": name, "mimetype": mimetype,
        }))
        .unwrap()
    }

    fn said(m: &MessageRecord, deleted: &[&str]) -> (String, Option<String>) {
        let users = Users::default();
        let emoji = CustomEmoji::default();
        let form = Display {
            names: NameForm::Display,
            ..Default::default()
        };
        let names = Names::new(&users, &[], &[], &emoji, None, form);
        let deleted = deleted.iter().map(|d| d.to_string()).collect();
        let yours = stand_in(m, &names, &deleted).map(StandIn::yours);
        (line(m, &names, &deleted), yours)
    }

    fn msg() -> MessageRecord {
        MessageRecord {
            root: None,
            channel: "D1".into(),
            ts: "10.000100".into(),
            user: Some("U1".into()),
            text: String::new(),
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

    fn with_files(files: Vec<FileRecord>) -> MessageRecord {
        let mut m = msg();
        m.files = files;
        m
    }

    #[test]
    fn a_message_without_text_says_what_it_sent() {
        let png = || file("a.png", "image/png");
        let pdf = file("b.pdf", "application/pdf");
        let mp4 = file("c.mp4", "video/mp4");
        let mut voice = file("audio_message.m4a", "audio/mp4");
        voice.clip.subtype = Some("slack_audio".into());
        let song = file("d.mp3", "audio/mpeg");
        for (files, want) in [
            (vec![png()], "Sent a picture: a.png"),
            (vec![mp4], "Sent a video: c.mp4"),
            (vec![voice], "Sent a voice message"),
            (vec![song], "Sent a file: d.mp3"),
            (vec![png(), file("e.gif", "image/gif")], "Sent 2 pictures"),
            (vec![png(), pdf.clone(), png()], "Sent 3 files"),
        ] {
            assert_eq!(said(&with_files(files), &[]).0, want);
        }
        let (line, yours) = said(&with_files(vec![png()]), &[]);
        assert_eq!(line, "Sent a picture: a.png");
        assert_eq!(yours.as_deref(), Some("You sent a picture: a.png"));
        // A deleted file is not named.
        let both = with_files(vec![png(), pdf]);
        assert_eq!(said(&both, &["a.png"]).0, "Sent a file: b.pdf");
        assert_eq!(said(&both, &["a.png", "b.pdf"]).0, "Sent a file");
        let mut text = with_files(vec![png()]);
        text.text = "look".into();
        assert_eq!(said(&text, &[]).0, "look");
        assert_eq!(said(&msg(), &[]), (NOTHING.to_string(), None));
    }

    #[test]
    fn a_quote_reads_without_its_marks() {
        let mut m = msg();
        m.text = "&gt; quoted\nreply".into();
        assert_eq!(said(&m, &[]).0, "quoted reply");
    }

    #[test]
    fn a_message_without_text_names_what_it_attaches() {
        let attached = |a: slack_store::AttachmentRecord| {
            let mut m = msg();
            m.attachments = vec![a];
            said(&m, &[])
        };
        let titled = slack_store::AttachmentRecord {
            title: Some("Build failed".into()),
            ..Default::default()
        };
        assert_eq!(attached(titled.clone()).0, "Build failed");
        assert_eq!(attached(titled).1.as_deref(), Some("You: Build failed"));
        let shared = slack_store::AttachmentRecord {
            is_share: true,
            ..Default::default()
        };
        assert_eq!(attached(shared).0, "Shared a message");
    }
}
