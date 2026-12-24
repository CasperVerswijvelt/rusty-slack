//! Shapes drawn by more than one glyph (in the rail and elsewhere, outline and solid, or under two
//! names): one source each. Our own drawings.

// A house with a round door; the door is a hole when solid.
macro_rules! home {
    () => {
        r#"<path fill-rule="evenodd" d="M3.5 11.2 12 3.8l8.5 7.4V19a1.7 1.7 0 0 1-1.7 1.7H5.2A1.7 1.7 0 0 1 3.5 19zM14.2 14.6a2.2 2.2 0 1 0-4.4 0 2.2 2.2 0 0 0 4.4 0z"/>"#
    };
}
// The front of two bubbles.
macro_rules! dms_front {
    () => {
        r#"<path d="M3.5 20.5 4.3 17A6 6 0 1 1 8.5 19.9z"/>"#
    };
}
// The bubble behind: an arc with its tail.
macro_rules! dms_back {
    () => {
        r#"<path d="M9.8 8A6 6 0 1 1 18.4 15.4L20.6 19.8 15.4 16.2"/>"#
    };
}
// A bell.
macro_rules! bell_body {
    () => {
        r#"<path d="M12 3.5A6.5 6.5 0 0 0 5.5 10v3c0 1.8-.7 3.3-2 4.5h17c-1.3-1.2-2-2.7-2-4.5v-3A6.5 6.5 0 0 0 12 3.5z"/>"#
    };
}
// Its clapper.
macro_rules! bell_clapper {
    () => {
        r#"<path d="M9.8 20.6a2.4 2.4 0 0 0 4.4 0"/>"#
    };
}
// A rounded bookmark.
macro_rules! bookmark {
    () => {
        r#"<path d="M6.5 3.5h11A1.5 1.5 0 0 1 19 5v15.5l-7-4-7 4V5a1.5 1.5 0 0 1 1.5-1.5z"/>"#
    };
}
// The front of two stacked sheets.
macro_rules! sheet_front {
    () => {
        r#"<path d="M9.5 7.5h9a2 2 0 0 1 2 2V15L15 20.5H9.5a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2z"/>"#
    };
}
// The sheet behind, with the front one's folded corner.
macro_rules! sheet_back {
    () => {
        r#"<path d="M7.5 15.5H5.5a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v2M15 20.5v-3.5a2 2 0 0 1 2-2h3.5"/>"#
    };
}
// A star with rounded tips.
macro_rules! star {
    () => {
        r#"<path d="M11.6 4.4Q12.0 3.5 12.4 4.4L14.7 9.2L19.9 9.9Q20.9 10.0 20.2 10.7L16.4 14.3L17.3 19.5Q17.5 20.5 16.6 20.0L12.0 17.5L7.4 20.0Q6.5 20.5 6.7 19.5L7.6 14.3L3.8 10.7Q3.1 10.0 4.1 9.9L9.3 9.2z"/>"#
    };
}
// Two links of a chain.
macro_rules! chain {
    () => {
        r#"<path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"/>"#
    };
}
// Angle brackets.
macro_rules! code {
    () => {
        r#"<path d="m9 7-5 5 5 5M15 7l5 5-5 5"/>"#
    };
}
// A speech bubble with a square tail.
macro_rules! bubble {
    () => {
        r#"<path d="M5.5 4h13a2 2 0 0 1 2 2v8.5a2 2 0 0 1-2 2H11l-4.2 3.6v-3.6H5.5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z"/>"#
    };
}
macro_rules! bell {
    () => {
        concat!(bell_body!(), bell_clapper!())
    };
}

pub(in crate::ui) use {
    bell, bell_body, bell_clapper, bookmark, bubble, chain, code, dms_back, dms_front, home,
    sheet_back, sheet_front, star,
};
