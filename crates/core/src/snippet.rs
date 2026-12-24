//! Text snippets (D14 to D17): their types, the name and size rules, and what the core knows
//! of each send. The tasks are `sync/snippet.rs`.

use std::collections::HashMap;
use std::sync::Arc;
use tokio::task::AbortHandle;

/// The largest snippet Slack takes, in bytes of UTF-8.
pub const SNIPPET_MAX_BYTES: usize = 1024 * 1024;

/// A type a snippet can have.
#[derive(Debug, PartialEq, Eq)]
pub struct SnippetType {
    /// A `filetype` value Slack documents
    /// (<https://docs.slack.dev/reference/objects/file-object#types>).
    pub id: &'static str,
    pub label: &'static str,
    /// Without the dot.
    pub extension: &'static str,
}

const fn kind(id: &'static str, label: &'static str, extension: &'static str) -> SnippetType {
    SnippetType {
        id,
        label,
        extension,
    }
}

/// The types offered, as listed: plain text (the default), then by label.
pub static SNIPPET_TYPES: [SnippetType; 32] = [
    kind("text", "Plain text", "txt"),
    kind("c", "C", "c"),
    kind("csharp", "C#", "cs"),
    kind("cpp", "C++", "cpp"),
    kind("css", "CSS", "css"),
    kind("csv", "CSV", "csv"),
    kind("dart", "Dart", "dart"),
    kind("diff", "Diff", "diff"),
    kind("go", "Go", "go"),
    kind("html", "HTML", "html"),
    kind("java", "Java", "java"),
    kind("javascript", "JavaScript", "js"),
    kind("json", "JSON", "json"),
    kind("kotlin", "Kotlin", "kt"),
    kind("latex", "LaTeX", "tex"),
    kind("lua", "Lua", "lua"),
    kind("markdown", "Markdown", "md"),
    kind("objc", "Objective-C", "m"),
    kind("perl", "Perl", "pl"),
    kind("php", "PHP", "php"),
    kind("powershell", "PowerShell", "ps1"),
    kind("python", "Python", "py"),
    kind("r", "R", "r"),
    kind("ruby", "Ruby", "rb"),
    kind("rust", "Rust", "rs"),
    kind("sass", "Sass", "sass"),
    kind("scala", "Scala", "scala"),
    kind("shell", "Shell", "sh"),
    kind("sql", "SQL", "sql"),
    kind("swift", "Swift", "swift"),
    kind("xml", "XML", "xml"),
    kind("yaml", "YAML", "yaml"),
];

/// A snippet as filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetDraft {
    /// May be empty.
    pub title: String,
    /// One of [`SNIPPET_TYPES`].
    pub kind: &'static SnippetType,
    /// Sent as it is.
    pub text: String,
}

/// Why a snippet cannot be created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnippetProblem {
    /// Nothing but white space.
    Empty,
    TooLarge,
}

impl SnippetProblem {
    pub fn text(self) -> &'static str {
        match self {
            Self::Empty => "The snippet is empty.",
            Self::TooLarge => "The snippet is over 1 MB.",
        }
    }
}

/// What keeps content `text` from being created; `None` when nothing does.
pub fn snippet_problem(text: &str) -> Option<SnippetProblem> {
    if text.len() > SNIPPET_MAX_BYTES {
        Some(SnippetProblem::TooLarge)
    } else if text.trim().is_empty() {
        Some(SnippetProblem::Empty)
    } else {
        None
    }
}

/// The file name of a snippet (D15): its title, with the type's extension unless it has it.
pub fn snippet_file_name(title: &str, kind: &SnippetType) -> String {
    let title = match title.trim() {
        "" => "Untitled",
        title => title,
    };
    let has = title
        .rsplit_once('.')
        .is_some_and(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case(kind.extension));
    if has {
        title.to_string()
    } else {
        format!("{title}.{}", kind.extension)
    }
}

/// The last snippet sent from a composer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetSend {
    /// Larger than every earlier send's.
    pub seq: u64,
    pub phase: SnippetPhase,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnippetPhase {
    Sending {
        /// False once Slack is asked to post it.
        can_cancel: bool,
    },
    /// Nothing was posted: why, in plain words.
    Failed(String),
    /// Slack did not answer and the message was not found: it may still have been posted.
    Unknown,
    /// Its message is on Slack.
    Sent,
}

impl SnippetPhase {
    /// What to show as the error.
    pub fn error(&self) -> Option<&str> {
        match self {
            Self::Failed(why) => Some(why),
            Self::Unknown => {
                Some("Slack did not answer. Check the conversation before you try again.")
            }
            Self::Sending { .. } | Self::Sent => None,
        }
    }

    /// The same for a toast, when no dialog is there to show it.
    pub fn toast(&self) -> Option<String> {
        let why = self.error()?;
        Some(match self {
            Self::Failed(_) => format!("Couldn't create the snippet. {why}"),
            _ => why.to_string(),
        })
    }
}

/// An uploaded snippet.
#[derive(Clone)]
pub(crate) struct Uploaded {
    pub file_id: String,
    pub draft: Arc<SnippetDraft>,
}

/// What is known of one composer's snippets.
#[derive(Default)]
pub(crate) struct Slot {
    pub send: Option<SnippetSend>,
    /// The running send, for a cancel.
    pub task: Option<AbortHandle>,
    /// Uploaded and not posted for certain: the same snippet goes out as the same file, which
    /// Slack can post only once.
    pub uploaded: Option<Uploaded>,
    /// Posts whose answer was lost and whose message was not found.
    pub lost: Vec<Uploaded>,
    /// No message of `lost` is older than this ts.
    pub since: String,
}

/// By composer key.
#[derive(Default)]
pub(crate) struct Snippets {
    slots: HashMap<String, Slot>,
    seq: u64,
    view: Arc<HashMap<String, SnippetSend>>,
}

impl Snippets {
    /// Starts a send from `key` and returns its `seq`; `None` while one runs, or ended sent
    /// and the app has not looked yet: a second one would post twice.
    pub fn start(&mut self, key: &str) -> Option<u64> {
        let slot = self.slots.entry(key.to_string()).or_default();
        if let Some(SnippetPhase::Sending { .. } | SnippetPhase::Sent) =
            slot.send.as_ref().map(|s| &s.phase)
        {
            return None;
        }
        self.seq += 1;
        slot.send = Some(SnippetSend {
            seq: self.seq,
            phase: SnippetPhase::Sending { can_cancel: true },
        });
        Some(self.seq)
    }

    /// The slot of send `seq` while it runs.
    pub fn running(&mut self, key: &str, seq: u64) -> Option<&mut Slot> {
        let slot = self.slots.get_mut(key)?;
        let send = slot.send.as_ref()?;
        (send.seq == seq && matches!(send.phase, SnippetPhase::Sending { .. })).then_some(slot)
    }

    /// Ends send `seq` with `phase`; false when it does not run any more.
    pub fn end(&mut self, key: &str, seq: u64, phase: SnippetPhase) -> bool {
        let Some(slot) = self.running(key, seq) else {
            return false;
        };
        slot.task = None;
        if phase == SnippetPhase::Sent {
            slot.uploaded = None;
            slot.lost.clear();
        }
        slot.send = Some(SnippetSend { seq, phase });
        true
    }

    /// Stops the send from `key` unless Slack is already asked to post it.
    pub fn cancel(&mut self, key: &str) -> bool {
        let Some(slot) = self.slots.get_mut(key) else {
            return false;
        };
        let can = SnippetPhase::Sending { can_cancel: true };
        if slot.send.as_ref().is_none_or(|s| s.phase != can) {
            return false;
        }
        slot.send = None;
        if let Some(task) = slot.task.take() {
            task.abort();
        }
        self.tidy(key);
        true
    }

    /// The app has shown how send `seq` ended.
    pub fn seen(&mut self, key: &str, seq: u64) -> bool {
        let Some(slot) = self.slots.get_mut(key) else {
            return false;
        };
        let ended =
            |s: &SnippetSend| s.seq == seq && !matches!(s.phase, SnippetPhase::Sending { .. });
        if !slot.send.as_ref().is_some_and(ended) {
            return false;
        }
        slot.send = None;
        self.tidy(key);
        true
    }

    /// Ends every running send with `why`, or in doubt when Slack is asked to post it.
    pub fn end_all(&mut self, why: &str) {
        for slot in self.slots.values_mut() {
            if let Some(task) = slot.task.take() {
                task.abort();
            }
            if let Some(send) = &mut slot.send
                && let SnippetPhase::Sending { can_cancel } = send.phase
            {
                send.phase = match can_cancel {
                    true => SnippetPhase::Failed(why.into()),
                    false => SnippetPhase::Unknown,
                };
            }
        }
    }

    /// Drops the slot of `key` once nothing is known of it.
    fn tidy(&mut self, key: &str) {
        let empty = |s: &Slot| s.send.is_none() && s.uploaded.is_none() && s.lost.is_empty();
        if self.slots.get(key).is_some_and(empty) {
            self.slots.remove(key);
        }
    }

    /// The same `Arc` while no send changed.
    pub fn view(&mut self) -> Arc<HashMap<String, SnippetSend>> {
        let sends = self.slots.iter();
        let now: HashMap<String, SnippetSend> = sends
            .filter_map(|(key, slot)| Some((key.clone(), slot.send.clone()?)))
            .collect();
        if *self.view != now {
            self.view = Arc::new(now);
        }
        self.view.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(id: &str) -> &'static SnippetType {
        SNIPPET_TYPES.iter().find(|t| t.id == id).unwrap()
    }

    #[test]
    fn a_file_is_named_by_title_and_type() {
        for (title, id, name) in [
            ("", "text", "Untitled.txt"),
            ("  ", "python", "Untitled.py"),
            (" deploy ", "shell", "deploy.sh"),
            ("deploy.sh", "shell", "deploy.sh"),
            ("Deploy.SH", "shell", "Deploy.SH"),
            ("deploy.sh", "python", "deploy.sh.py"),
            ("v1.2 notes", "text", "v1.2 notes.txt"),
            (".sh", "shell", ".sh.sh"),
            ("c", "c", "c.c"),
        ] {
            assert_eq!(snippet_file_name(title, named(id)), name);
        }
    }

    #[test]
    fn content_has_text_and_at_most_a_megabyte() {
        assert_eq!(snippet_problem(""), Some(SnippetProblem::Empty));
        assert_eq!(snippet_problem(" \n\t"), Some(SnippetProblem::Empty));
        assert_eq!(snippet_problem(" x"), None);
        let full = "x".repeat(1_048_576);
        assert_eq!(snippet_problem(&full), None);
        assert_eq!(
            snippet_problem(&format!("{full}x")),
            Some(SnippetProblem::TooLarge)
        );
        // Bytes, not characters.
        let wide = "\u{e9}".repeat(600_000);
        assert_eq!(snippet_problem(&wide), Some(SnippetProblem::TooLarge));
    }

    #[test]
    fn plain_text_comes_first_then_by_label() {
        assert_eq!(SNIPPET_TYPES[0].id, "text");
        let labels: Vec<String> = SNIPPET_TYPES[1..]
            .iter()
            .map(|t| t.label.to_lowercase())
            .collect();
        assert!(labels.is_sorted());
    }
}
