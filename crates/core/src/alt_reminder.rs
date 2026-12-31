//! The reminder to describe pictures before they go: a choice in Preferences, off at first.

use crate::{PendingFileRow, PendingStrip};

/// The first picture a Send would take without a description, when the reminder is on. No files
/// go with a `files_go` of false (a command that runs beside them), so nothing is asked.
pub fn picture_to_describe(
    remind: bool,
    files_go: bool,
    strip: Option<&PendingStrip>,
) -> Option<u64> {
    let files = &strip.filter(|_| remind && files_go)?.files;
    let lacks = |f: &&PendingFileRow| f.can_describe && f.can_edit && f.alt.is_none();
    files.iter().find(lacks).map(|f| f.local_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FileClass;

    fn file(local_id: u64, can_describe: bool, alt: Option<&str>) -> PendingFileRow {
        PendingFileRow {
            local_id,
            name: "a.png".into(),
            title: "a.png".into(),
            alt: alt.map(str::to_string),
            size_label: String::new(),
            kind_label: String::new(),
            class: FileClass::Image,
            preview: None,
            progress: None,
            failed: None,
            completing: false,
            can_edit: true,
            can_describe,
            can_move: false,
        }
    }

    #[test]
    fn a_send_asks_only_for_a_picture_that_lacks_a_description() {
        let strip = |files| PendingStrip {
            files,
            can_send_files: true,
            ..PendingStrip::default()
        };
        let mixed = strip(vec![
            file(1, false, None),
            file(2, true, Some("a harbour")),
            file(3, true, None),
            file(4, true, None),
        ]);
        assert_eq!(picture_to_describe(true, true, Some(&mixed)), Some(3));
        assert_eq!(picture_to_describe(false, true, Some(&mixed)), None);
        assert_eq!(picture_to_describe(true, false, Some(&mixed)), None);
        let done = strip(vec![file(1, false, None), file(2, true, Some("x"))]);
        assert_eq!(picture_to_describe(true, true, Some(&done)), None);
        let mut sent = file(5, true, None);
        sent.can_edit = false;
        assert_eq!(
            picture_to_describe(true, true, Some(&strip(vec![sent]))),
            None
        );
        assert_eq!(picture_to_describe(true, true, None), None);
    }
}
