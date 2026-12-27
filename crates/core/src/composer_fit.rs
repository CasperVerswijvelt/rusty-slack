//! How tall a composer may be in its pane: its text lines and, when files are pending, the
//! height of their tiles. Past either the box scrolls inside, so that Send, the buttons and
//! the lines above the box stay in the window.

/// Most lines a message box grows to before it scrolls (D17).
pub const COMPOSER_MAX_LINES: usize = 12;
/// Lines the box keeps before the files or the message list give up more than they must.
const MIN_LINES: usize = 3;
/// What the message list keeps in sight above the box, where there is room.
const LIST_KEEP: f32 = 96.0;
/// The least of the file tiles that stays, to be seen and scrolled.
const FILES_FLOOR: f32 = 44.0;

/// What a composer gets of its pane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ComposerFit {
    pub lines: usize,
    /// The most the file tiles may take.
    pub files_h: f32,
}

/// Shares `free` points between the text, lines `line_h` tall, and the files. `free` is what
/// the pane has for both and the message list: everything else is taken off. `files` is what
/// the tiles want (0 without files) and `files_row` one row of them. `None` for a pane that is
/// not measured yet: nothing is capped.
pub fn composer_fit(free: Option<f32>, line_h: f32, files: f32, files_row: f32) -> ComposerFit {
    let Some(free) = free else {
        return ComposerFit {
            lines: COMPOSER_MAX_LINES,
            files_h: files,
        };
    };
    let lines_in = |h: f32| (h / line_h).floor().max(0.0) as usize;
    // One row of files comes before the text's three lines and the list, one line of text
    // before the files.
    let spare = free - MIN_LINES as f32 * line_h - LIST_KEEP;
    let files_h = files
        .min(spare.max(files_row))
        .min((free - line_h).max(FILES_FLOOR.min(files)));
    let rest = free - files_h;
    let lines = lines_in(rest - LIST_KEEP)
        .max(lines_in(rest).min(MIN_LINES))
        .clamp(1, COMPOSER_MAX_LINES);
    ComposerFit { lines, files_h }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_files_by_the_room() {
        // (free, files wanted) to (lines, files).
        let table = [
            // A tall pane: as ever.
            ((500.0, 0.0), (12, 0.0)),
            ((500.0, 84.0), (12, 84.0)),
            // Lower: the list keeps its part.
            ((346.0, 0.0), (10, 0.0)),
            // Three lines come before the list.
            ((150.0, 0.0), (3, 0.0)),
            ((80.0, 0.0), (3, 0.0)),
            // Then what fits, and never none.
            ((60.0, 0.0), (2, 0.0)),
            ((10.0, 0.0), (1, 0.0)),
            ((-40.0, 0.0), (1, 0.0)),
            // Files scroll: a row stays while the text gives way.
            ((500.0, 400.0), (3, 329.0)),
            ((160.0, 250.0), (3, 84.0)),
            ((120.0, 250.0), (1, 84.0)),
            // A line of text stays beside them.
            ((90.0, 250.0), (1, 65.0)),
            ((30.0, 250.0), (1, 44.0)),
        ];
        for ((free, files), (lines, files_h)) in table {
            assert_eq!(
                composer_fit(Some(free), 25.0, files, 84.0),
                ComposerFit { lines, files_h },
                "free {free}, files {files}"
            );
        }
    }

    #[test]
    fn an_unmeasured_pane_caps_nothing() {
        let fit = composer_fit(None, 25.0, 300.0, 84.0);
        assert_eq!((fit.lines, fit.files_h), (12, 300.0));
    }
}
