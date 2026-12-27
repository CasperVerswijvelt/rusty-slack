use chrono::{TimeZone, Utc};
use slack_core::*;
use slack_store::{
    ConversationKind, ConversationRecord, FileRecord, MessageRecord, ReactionRecord, ThumbRecord,
};

struct Names;
impl NameLookup for Names {
    fn user(&self, id: &str) -> Option<String> {
        match id {
            "U1" => Some("ann".into()),
            "U2" => Some("Bob B".into()),
            _ => None,
        }
    }
    fn channel(&self, id: &str) -> Option<String> {
        (id == "C1").then(|| "general".into())
    }
    fn avatar(&self, id: &str) -> Option<String> {
        (id == "U2").then(|| "https://avatars.slack-edge.com/bob_72.png".into())
    }
}

fn t(s: &str) -> Span {
    Span::Text {
        text: s.into(),
        style: TextStyle::default(),
    }
}
fn styled(s: &str, bold: bool, italic: bool, strike: bool, code: bool) -> Span {
    Span::Text {
        text: s.into(),
        style: TextStyle {
            bold,
            italic,
            strike,
            code,
            underline: false,
        },
    }
}
fn p(s: &str) -> Vec<Span> {
    parse_mrkdwn(s, &Names)
}

fn msg(ts: i64, user: Option<&str>, text: &str) -> MessageRecord {
    MessageRecord {
        root: None,
        channel: "C1".into(),
        ts: format!("{ts}.000100"),
        user: user.map(Into::into),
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
        reactions: vec![],
        files: vec![],
        files_deleted: false,
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
    }
}
fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
    Utc.with_ymd_and_hms(y, mo, d, h, mi, 0)
        .unwrap()
        .timestamp()
}

fn rows_for(msgs: &[MessageRecord], cursor: Option<&str>) -> Vec<MessageRow> {
    let ctx = RowContext {
        self_id: Some("U0"),
        read_cursor: cursor,
        saved: None,
        uses: None,
        texts: None,
        hidden_files: None,
    };
    message_rows(msgs, &Names, chrono_tz::Europe::Brussels, ctx)
}

fn dividers(rows: &[MessageRow]) -> Vec<bool> {
    rows.iter().map(|r| r.new_divider).collect()
}

fn conv(id: &str, name: &str, kind: ConversationKind, latest: Option<&str>) -> ConversationRecord {
    ConversationRecord {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: false,
        unread: false,
        mentions: 0,
        latest_ts: latest.map(Into::into),
        dm_peer: None,
        mpim_members: vec![],
        last_read: None,
    }
}

/// An image file of `w` x `h` px with Slack's thumbnails up to `largest` px.
fn image(id: &str, w: u32, h: u32, largest: u32) -> FileRecord {
    let thumbs = [360, 480, 720]
        .into_iter()
        .filter(|&s| s <= largest)
        .map(|s| {
            // A thumbnail fits an `s` square and is never larger than the image.
            let scale = (s as f64 / w.max(h) as f64).min(1.0);
            ThumbRecord {
                size: s,
                url: format!("https://files.slack.com/{id}_{s}.png"),
                w: Some((w as f64 * scale).round() as u32),
                h: Some((h as f64 * scale).round() as u32),
            }
        })
        .collect();
    FileRecord {
        id: id.into(),
        name: Some(format!("{id}.png")),
        title: Some(format!("{id}.png")),
        mimetype: Some("image/png".into()),
        filetype: Some("png".into()),
        size: Some(345_678),
        url_private: Some(format!("https://files.slack.com/{id}.png")),
        url_private_download: Some(format!("https://files.slack.com/download/{id}.png")),
        thumbs,
        original_w: Some(w),
        original_h: Some(h),
        permalink: None,
        ..FileRecord::default()
    }
}

fn file_rows(files: Vec<FileRecord>) -> Vec<FileRow> {
    let m = MessageRecord {
        files,
        ..msg(1000, Some("U1"), "")
    };
    rows_for(&[m], None).remove(0).files
}

fn preview(f: &FileRow) -> (String, u32, u32) {
    let p = f.preview.as_ref().expect("a preview");
    (p.key.0.clone(), p.display_w, p.display_h)
}

struct Custom(CustomEmoji);
impl NameLookup for Custom {
    fn user(&self, _: &str) -> Option<String> {
        None
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
    fn custom_emoji(&self, name: &str) -> Option<CustomTarget> {
        self.0.resolve(name)
    }
}

fn custom(pairs: &[(&str, &str)]) -> CustomEmoji {
    CustomEmoji::from_pairs(pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())))
}

fn emoji_of(names: &Custom, text: &str) -> Option<EmojiRef> {
    parse_mrkdwn(text, names).into_iter().find_map(|s| match s {
        Span::Emoji(e) => Some(e),
        _ => None,
    })
}

struct Me;
impl NameLookup for Me {
    fn user(&self, _: &str) -> Option<String> {
        None
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
    fn me(&self) -> Option<&str> {
        Some("U1")
    }
}

mod a11y;
mod day_chip;
mod editing;
mod emoji;
mod files;
mod mentions;
mod mrkdwn;
mod rows;
mod sidebar;
mod steps;
