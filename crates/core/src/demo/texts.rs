//! The demo's text files, the newest messages of the DM with Grace: a snippet with a preview,
//! and a log without one, long enough for the large view. Both are generated. Added after
//! `demo::build`, like the clips.

use super::{Data, messages, place};
use slack_store::{FileRecord, MessageRecord};

const DM: &str = "DDEMO2";
const SNIPPET_LINES: u32 = 140;
const LOG_LINES: u32 = 10_000;

fn snippet() -> String {
    let head = concat!(
        "# Rolls a release out rack by rack, waiting after each one so that a bad build shows up ",
        "in the error rate before the next rack takes it. Stop it at any time: a rack that was ",
        "started is always finished, and the rest stay as they were.\n",
        "import time\n\nRACKS = 8\nPAUSE = 30\n"
    );
    let steps = (6..=SNIPPET_LINES).map(|i| format!("rollout(rack={}, step={i})\n", i % 8 + 1));
    head.to_string() + &steps.collect::<String>()
}

fn log() -> String {
    (1..=LOG_LINES)
        .map(|i| {
            let ms = i * 37 % 1000;
            format!("{i:05} INFO worker-{} request done in {ms} ms\n", i % 4)
        })
        .collect()
}

/// The bytes and content type of `demo:text-<name>`.
pub(super) fn bytes(name: &str) -> Option<(Vec<u8>, &'static str)> {
    let text = match name {
        "rollout.py" => snippet(),
        "server-trace.log" => log(),
        _ => return None,
    };
    Some((text.into_bytes(), "text/plain"))
}

fn file(id: &str, name: &str, filetype: &str) -> FileRecord {
    let url = format!("demo:text-{name}");
    let size = bytes(name).map_or(0, |b| b.0.len() as u64);
    FileRecord {
        id: id.into(),
        name: Some(name.into()),
        title: Some(name.into()),
        mimetype: Some("text/plain".into()),
        filetype: Some(filetype.into()),
        size: Some(size),
        url_private: Some(url.clone()),
        url_private_download: Some(url),
        permalink: Some(format!("https://demo.slack.com/files/UDEMO2/{id}/{name}")),
        ..FileRecord::default()
    }
}

fn message(user: &str, text: &str, at: i64, file: FileRecord) -> MessageRecord {
    let mut m = messages(&[text], DM, 1, &[user], 1, at).remove(0);
    m.edited = false;
    m.reply_count = 0;
    m.files = vec![file];
    m
}

/// Adds the two messages a few minutes after the newest one of the DM.
pub(super) fn extend(data: &mut Data) {
    let secs = |m: &MessageRecord| m.ts.split('.').next().unwrap().parse::<i64>().unwrap();
    let end = data.messages.iter().filter(|m| m.channel == DM);
    let end = end.map(secs).max().expect("the DM has messages");
    let rollout = FileRecord {
        mode: Some("snippet".into()),
        preview: Some(crate::text_files::cut_preview(&snippet())),
        lines: Some(SNIPPET_LINES),
        lines_more: Some(SNIPPET_LINES - 5),
        preview_is_truncated: true,
        ..file("FDEMOTEXT1", "rollout.py", "python")
    };
    let top = vec![
        message(
            "UDEMO2",
            "The rollout script as it is now",
            end + 120,
            rollout,
        ),
        message(
            "UDEMO2",
            "And the log of last night's run",
            end + 240,
            file("FDEMOTEXT2", "server-trace.log", "log"),
        ),
    ];
    if let Some(c) = data.convs.iter_mut().find(|c| c.id == DM) {
        place(c, &top, &[], 0, data.profile.self_id());
    }
    data.messages.extend(top);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_texts_fit_the_large_view() {
        let lines = |name| {
            let bytes = bytes(name).unwrap().0;
            assert!(bytes.len() as u64 <= crate::text_files::TEXT_MAX);
            crate::text_files::TextDoc::read(bytes).line_count()
        };
        assert_eq!(lines("rollout.py"), SNIPPET_LINES);
        assert_eq!(lines("server-trace.log"), LOG_LINES);
    }
}
