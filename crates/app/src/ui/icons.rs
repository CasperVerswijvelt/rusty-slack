//! The app's small line icons. One family with the rail (`rail_icons.rs`): drawn on a 24 grid in a
//! 3.5 to 20.5 box, round caps and joins, outer corners about 2. Every path is our own drawing,
//! nothing traced or copied from Slack or an icon set.
//!
//! The rendered stroke is 1.33 pt as in the rail (accepted: 1.2 to 1.45), so the stroke on the
//! grid follows the drawn size: a glyph has one static per size it is drawn at, from one shape.
//! The plain name is the 18 pt one; `_11`, `_14`, `_16`, `_20` and `_22` go with the nearest size.

use rune::Icon;

use super::icon_shapes::*;

macro_rules! line_icon {
    ($name:ident, $id:literal, $body:literal) => {
        line_icon!($name, $id, $body, "1.8");
    };
    ($name:ident, $id:expr, $body:expr, $stroke:expr) => {
        pub static $name: Icon = Icon {
            name: $id,
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width=""#,
                $stroke,
                r#"" stroke-linejoin="round" stroke-linecap="round">"#,
                $body,
                "</g>"
            ),
        };
    };
}

/// The stroke on the 24 grid for a drawn size in pt.
macro_rules! stroke {
    (11) => {
        "2.9" // 10 to 12 pt
    };
    (14) => {
        "2.35" // 12.5 to 14.5 pt
    };
    (16) => {
        "1.95" // 15 to 17 pt
    };
    (18) => {
        "1.8" // 17.5 to 19.3 pt
    };
    (20) => {
        "1.6"
    };
    (22) => {
        "1.45" // the rail's
    };
}

/// One shape as a static per drawn size.
macro_rules! icon {
    ($id:literal, $body:expr; $($name:ident = $size:tt),+) => {
        $(line_icon!($name, concat!($id, "-", $size), $body, stroke!($size));)+
    };
}

/// A formatting strip icon: the strip draws these at 21.25 px, where stroke 2.25 is the 2 px stem
/// of Slack's glyphs (slack-ui.md "Composer (channel)").
macro_rules! strip_icon {
    ($name:ident, $id:literal, $body:expr) => {
        line_icon!($name, $id, $body, "2.25");
    };
}

line_icon!(
    PLAY,
    "rs-play",
    r#"<path d="M8 5v14l11-7z" fill="currentColor"/>"#
);
line_icon!(PAUSE, "rs-pause", r#"<path d="M8 5v14M16 5v14"/>"#, "3.6");
line_icon!(
    SOUND,
    "rs-sound",
    r#"<path d="M4 9v6h4l5 4V5L8 9zM16.5 8.5a5 5 0 0 1 0 7M19 6a9 9 0 0 1 0 12"/>"#
);
line_icon!(
    SOUND_OFF,
    "rs-sound-off",
    r#"<path d="M4 9v6h4l5 4V5L8 9zM16 9.5l5 5M21 9.5l-5 5"/>"#
);
line_icon!(
    EXPAND,
    "rs-expand",
    r#"<path d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5"/>"#
);
line_icon!(
    SPINNER,
    "rs-spinner",
    r#"<path d="M12 3a9 9 0 1 1-9 9"/>"#,
    "2.6"
);
line_icon!(
    ZZZ,
    "rs-zzz",
    r#"<path d="M3 5h8l-8 8h8M13 12h7l-7 7h7"/>"#,
    "2.4"
);

// Composer: formatting strip and bottom row (drawn disabled except Send and emoji).
strip_icon!(
    BOLD,
    "rs-bold",
    r#"<path d="M5.5 4h6.5a3.25 3.25 0 0 1 0 6.5H5.5zM5.5 10.5h7a3.75 3.75 0 0 1 0 7.5H5.5z"/>"#
);
strip_icon!(
    ITALIC,
    "rs-italic",
    r#"<path d="M10 4h8M6 20h8M15 4 9 20"/>"#
);
strip_icon!(
    UNDERLINE,
    "rs-underline",
    r#"<path d="M7 4v7a5 5 0 0 0 10 0V4M5 21h14"/>"#
);
strip_icon!(
    STRIKE,
    "rs-strike",
    r#"<path d="M4 12h16M16 7a4 3 0 0 0-4-2c-3 0-4.5 1.3-4.5 3 0 1.5 1 2.5 4.5 4s4.5 2.5 4.5 4-1.5 3-4.5 3a5 3.5 0 0 1-5-2"/>"#
);
strip_icon!(LINK, "rs-link", chain!());
strip_icon!(
    LIST_ORDERED,
    "rs-list-ordered",
    r#"<path d="M11 6h9M11 12h9M11 18h9M4 5l1.5-1v5M4 14h3l-3 4h3"/>"#
);
strip_icon!(
    LIST_BULLET,
    "rs-list-bullet",
    r#"<path d="M9 6h11M9 12h11M9 18h11"/><circle cx="4.5" cy="6" r="1"/><circle cx="4.5" cy="12" r="1"/><circle cx="4.5" cy="18" r="1"/>"#
);
strip_icon!(QUOTE, "rs-quote", r#"<path d="M4 4v16M9 8h11M9 16h8"/>"#);
strip_icon!(CODE, "rs-code", code!());
strip_icon!(
    CODE_BLOCK,
    "rs-code-block",
    r#"<path d="M9 7V4.5h6V7"/><rect x="4.5" y="7" width="15" height="12.5" rx="2"/><path d="m9.5 10.5-2 2.5 2 2.5M12.8 10l-1.6 6M14.5 10.5l2 2.5-2 2.5"/>"#
);
line_icon!(
    CHEVRON_RIGHT,
    "rs-chevron-right",
    r#"<path d="m9 6 6 6-6 6"/>"#
);

line_icon!(
    CHECK,
    "rs-check",
    r#"<path d="m5 12.5 4.5 4.5L19 7.5"/>"#,
    "3"
);
line_icon!(
    DOWNLOAD,
    "rs-download",
    r#"<path d="M12 4v11M7 10.5l5 5 5-5M5 20h14"/>"#
);
line_icon!(
    OPEN,
    "rs-open",
    r#"<path d="M14 4h6v6M20 4l-9 9M18 14v6H4V6h6"/>"#
);

line_icon!(
    FORWARD,
    "rs-forward",
    r#"<path d="M14 5l7 6.5-7 6.5v-4c-5.5 0-8.5 1.2-11 5 .8-6.5 4.5-9.5 11-10z"/>"#
);

line_icon!(
    EYE,
    "rs-eye",
    r#"<path d="M2 12s3.5-6.5 10-6.5S22 12 22 12s-3.5 6.5-10 6.5S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#
);
line_icon!(
    EYE_OFF,
    "rs-eye-off",
    r#"<path d="M2 12s3.5-6.5 10-6.5S22 12 22 12s-3.5 6.5-10 6.5S2 12 2 12z"/><circle cx="12" cy="12" r="3"/><path d="M4 4l16 16"/>"#
);
/// The small solid triangle after a picture's title: the fold caret, pointing down.
pub static CARET_DOWN: Icon = Icon {
    name: "rs-caret-down",
    view: 24.0,
    body: r#"<path d="M4 8h16l-8 9z" fill="currentColor" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/>"#,
};

/// The same dots as the rail's "More".
pub use super::rail_icons::DOTS as MORE;
/// The dots upright.
pub static KEBAB: Icon = Icon {
    name: "rs-kebab",
    view: 24.0,
    body: r#"<g fill="currentColor"><circle cx="12" cy="5" r="1.9"/><circle cx="12" cy="12" r="1.9"/><circle cx="12" cy="19" r="1.9"/></g>"#,
};

icon!("rs-home", home!(); HOME_16 = 16);
icon!("rs-dms", concat!(dms_front!(), dms_back!()); DMS_16 = 16);
icon!("rs-bell", bell!(); BELL_14 = 14, BELL_20 = 20);
// The header bell per level: mentions get an "@" in the body, muted a slash.
icon!("rs-bell-at", concat!(bell!(), r#"<circle cx="11.6" cy="11" r="1.9"/><path d="M13.5 9.1v2.3a1.2 1.2 0 0 0 1.9 1"/>"#); BELL_AT_14 = 14, BELL_AT_20 = 20);
icon!("rs-bell-off", concat!(bell!(), r#"<path d="M3.5 3.5l17 17"/>"#); BELL_OFF_14 = 14, BELL_OFF_20 = 20);
icon!("rs-bookmark", bookmark!(); BOOKMARK_16 = 16, BOOKMARK = 18);
// The bookmark of a saved message: solid.
icon!("rs-bookmark-filled", concat!(r#"<g fill="currentColor">"#, bookmark!(), "</g>"); BOOKMARK_FILLED = 18);
// The Files tab: the rail's stacked sheets. A single file is `FILE`.
icon!("rs-files", concat!(sheet_front!(), sheet_back!()); FILES_16 = 16);
icon!("rs-file", r#"<path d="M7 3.5h6.7L19 8.8v9.7a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2zM13.5 3.5V7a2 2 0 0 0 2 2H19"/>"#; FILE_14 = 14, FILE = 18, FILE_22 = 22);
icon!("rs-star", star!(); STAR_14 = 14, STAR_16 = 16);
// The star of a starred conversation: solid.
icon!("rs-star-filled", concat!(r#"<g fill="currentColor">"#, star!(), "</g>"); STAR_FILLED_14 = 14, STAR_FILLED_16 = 16);
icon!("rs-channels", r#"<rect x="3.5" y="3.5" width="17" height="17" rx="3"/><path d="M10.7 7.6 9.5 16.4M14.7 7.6l-1.2 8.8M7.8 10.2h8.8M7.4 13.8h8.8"/>"#; CHANNELS_16 = 16, CHANNELS = 18);
icon!("rs-sidebar", r#"<rect x="3.5" y="4.5" width="17" height="15" rx="3"/><path d="M9.5 4.5v15M6 8.5h1.2M6 12h1.2"/>"#; SIDEBAR_16 = 16);
icon!("rs-folder", r#"<path d="M5.5 4.8h3.7a2 2 0 0 1 1.5.7l1.6 1.9h6.2a2 2 0 0 1 2 2v7.8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2V6.8a2 2 0 0 1 2-2z"/>"#; FOLDER_16 = 16);
icon!("rs-unreads", concat!(bubble!(), r#"<path d="M7.5 8.4h9M7.5 12.2h5.5"/>"#); UNREADS_16 = 16, UNREADS = 18);
icon!("rs-reply", bubble!(); REPLY_16 = 16, REPLY = 18);
icon!("rs-threads", r#"<path d="M5.5 3.5h8a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2H9.2l-3.2 2.8v-2.8h-.5a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2z"/><path d="M18.6 8.8a2 2 0 0 1 1.9 2v5a2 2 0 0 1-2 2H18v2.7l-3.2-2.7H13"/>"#; THREADS_16 = 16, THREADS = 18);
icon!("rs-clock", r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 7.2V12l3.2 2"/>"#; CLOCK_16 = 16, CLOCK = 18, CLOCK_20 = 20);
icon!("rs-lock", r#"<rect x="4.8" y="10.3" width="14.4" height="10.2" rx="2"/><path d="M8 10.3V7.5a4 4 0 0 1 8 0v2.8"/>"#; LOCK_14 = 14, LOCK_16 = 16, LOCK = 18, LOCK_20 = 20);
icon!("rs-filter", r#"<path d="M3.5 6.8h17M6.8 12h10.4M10 17.2h4"/>"#; FILTER_16 = 16, FILTER_20 = 20);
icon!("rs-compose", r#"<path d="M12 4.5H5.9a2.4 2.4 0 0 0-2.4 2.4v11.2a2.4 2.4 0 0 0 2.4 2.4h11.2a2.4 2.4 0 0 0 2.4-2.4V12"/><path d="M9 15l.7-3.5 7.4-7.4a1.98 1.98 0 0 1 2.8 2.8l-7.4 7.4z"/>"#; COMPOSE = 18, COMPOSE_20 = 20);
icon!("rs-pencil", r#"<path d="M3.6 20.4l1-4.8L15.8 4.4a2.2 2.2 0 0 1 3.1 0l.7.7a2.2 2.2 0 0 1 0 3.1L8.4 19.4zM13.4 6.8l3.8 3.8"/>"#; PENCIL_16 = 16, PENCIL = 18);
icon!("rs-search", r#"<circle cx="10.6" cy="10.6" r="7.1"/><path d="m15.7 15.7 4.8 4.8"/>"#; SEARCH_16 = 16, SEARCH = 18, SEARCH_20 = 20);
icon!("rs-headset", r#"<path d="M3.5 15.5V12a8.5 8.5 0 0 1 17 0v3.5"/><rect x="3.5" y="13.2" width="4.4" height="7.3" rx="1.8"/><rect x="16.1" y="13.2" width="4.4" height="7.3" rx="1.8"/>"#; HEADSET_20 = 20);
icon!("rs-people", r#"<circle cx="9" cy="7.9" r="3.7"/><path d="M3.5 18.2a5.5 5.5 0 0 1 11 0 1.6 1.6 0 0 1-1.6 1.6H5.1a1.6 1.6 0 0 1-1.6-1.6zM15.4 4.4a3.7 3.7 0 0 1 0 7M17.4 13.4a5.5 5.5 0 0 1 3.1 4.8 1.6 1.6 0 0 1-1.6 1.6h-1"/>"#; PEOPLE_16 = 16, PEOPLE = 18, PEOPLE_20 = 20);
icon!("rs-pin", r#"<path d="M8.2 3.5h7.6M9.4 3.5v5.7l-2.8 2.6a1.5 1.5 0 0 0-.5 1.1v1.3h11.8v-1.3a1.5 1.5 0 0 0-.5-1.1l-2.8-2.6V3.5M12 14.2v6.3"/>"#; PIN_14 = 14, PIN_16 = 16, PIN = 18);
icon!("rs-link-line", chain!(); LINK_LINE_14 = 14, LINK_LINE_16 = 16, LINK_LINE = 18);
icon!("rs-arrow-down", r#"<path d="M12 4v16M5.5 13.5 12 20l6.5-6.5"/>"#; ARROW_DOWN_14 = 14);
icon!("rs-arrow-left", r#"<path d="M20 12H4M10.5 5.5 4 12l6.5 6.5"/>"#; ARROW_LEFT_16 = 16, ARROW_LEFT_20 = 20);
icon!("rs-arrow-right", r#"<path d="M4 12h16M13.5 5.5 20 12l-6.5 6.5"/>"#; ARROW_RIGHT_16 = 16, ARROW_RIGHT_20 = 20);
icon!("rs-plus", r#"<path d="M12 4.5v15M4.5 12h15"/>"#; PLUS_14 = 14, PLUS = 18);
icon!("rs-minus", r#"<path d="M4.5 12h15"/>"#; MINUS_14 = 14, MINUS = 18);
icon!("rs-close", r#"<path d="m5.5 5.5 13 13M18.5 5.5l-13 13"/>"#; CLOSE_11 = 11, CLOSE_14 = 14, CLOSE_16 = 16, CLOSE = 18, CLOSE_20 = 20);
icon!("rs-rotate", r#"<path d="M20.5 12a8.5 8.5 0 1 1-2.6-6.1L20 8"/><path d="M20.3 3.6V8h-4.4"/>"#; ROTATE_16 = 16, ROTATE = 18);
icon!("rs-send", r#"<path d="M5 4 19.6 11.1a1 1 0 0 1 0 1.8L5 20a1 1 0 0 1-1.4-1.2L5.8 12 3.6 5.2A1 1 0 0 1 5 4zM5.8 12h6.7"/>"#; SEND_14 = 14, SEND_16 = 16, SEND = 18);
icon!("rs-trash", r#"<path d="M3.8 6.7h16.4M9 6.7V5.3a1.8 1.8 0 0 1 1.8-1.8h2.4A1.8 1.8 0 0 1 15 5.3v1.4M5.7 6.7l.8 12a2 2 0 0 0 2 1.8h7a2 2 0 0 0 2-1.8l.8-12M10 10.8v5.6M14 10.8v5.6"/>"#; TRASH_16 = 16, TRASH = 18, TRASH_20 = 20);
icon!("rs-video", r#"<rect x="3" y="6" width="12" height="12" rx="2"/><path d="M15 10.7l4.7-2.6a.9.9 0 0 1 1.3.8v6.2a.9.9 0 0 1-1.3.8L15 13.3"/>"#; VIDEO = 18, VIDEO_22 = 22);
icon!("rs-mic", r#"<rect x="8.8" y="3.5" width="6.4" height="10.6" rx="3.2"/><path d="M5.2 11.2a6.8 6.8 0 0 0 13.6 0M12 18v2.5"/>"#; MIC_16 = 16, MIC = 18, MIC_22 = 22);
icon!("rs-emoji", r#"<circle cx="12" cy="12" r="8.5"/><path d="M8.2 14a4.3 4.3 0 0 0 7.6 0M9.2 9.4v.4M14.8 9.4v.4"/>"#; EMOJI = 18, EMOJI_20 = 20);
icon!("rs-emoji-add", r#"<circle cx="11" cy="12.9" r="7.6"/><path d="M7.6 14.7a3.9 3.9 0 0 0 6.8 0M8.6 10.8v.4M13.4 10.8v.4M18.7 3.2v5M16.2 5.7h5"/>"#; EMOJI_ADD = 18, EMOJI_ADD_20 = 20);
icon!("rs-mention", r#"<circle cx="12" cy="12" r="3.6"/><path d="M15.6 8.4v4.7a2.45 2.45 0 0 0 4.9 0V12a8.5 8.5 0 1 0-3.4 6.8"/>"#; MENTION_16 = 16, MENTION = 18);
icon!("rs-megaphone", r#"<path d="M4 10v4a1 1 0 0 0 1 1h3l9 4.5v-15L8 9H5a1 1 0 0 0-1 1zM8 15l1.5 5M20.5 10v4"/>"#; MEGAPHONE_16 = 16);
icon!("rs-slash", r#"<rect x="3.5" y="3.5" width="17" height="17" rx="3"/><path d="M14.3 7.5 9.7 16.5"/>"#; SLASH = 18);
icon!("rs-chevron-up", r#"<path d="m6 15 6-6 6 6"/>"#; CHEVRON_UP_16 = 16);
icon!("rs-chevron-down", r#"<path d="m6 9 6 6 6-6"/>"#; CHEVRON_DOWN_11 = 11, CHEVRON_DOWN_14 = 14, CHEVRON_DOWN_16 = 16, CHEVRON_DOWN = 18);
// File type tiles of the Files view.
icon!("rs-file-image", r#"<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><circle cx="9" cy="9.8" r="1.6"/><path d="m4 17 5-4.5 3.5 3 3-2.5 4.8 4.2"/>"#; FILE_IMAGE = 18, FILE_IMAGE_22 = 22);
icon!("rs-file-archive", r#"<rect x="3.5" y="4" width="17" height="4.8" rx="1.5"/><path d="M5 8.8V18a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8.8M10 12.8h4"/>"#; FILE_ARCHIVE = 18, FILE_ARCHIVE_22 = 22);
icon!("rs-code-line", code!(); CODE_LINE_22 = 22);
icon!("rs-copy", r#"<rect x="8.5" y="8.5" width="12" height="12" rx="2"/><path d="M5.5 15.5a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2"/>"#; COPY_14 = 14, COPY_16 = 16);
// "Complete" of a Later item: the check at the weight of the glyphs beside it.
icon!("rs-done", r#"<path d="m4.5 12.5 5 5L19.5 7"/>"#; DONE_16 = 16);
icon!("rs-gif", r#"<rect x="3.5" y="5" width="17" height="14" rx="3"/><path d="M9.9 10.4a1.8 1.8 0 0 0-3.2 1.1v1a1.8 1.8 0 0 0 3.4.7v-1H9.1M12.6 9.6v4.8M17.6 9.6h-2.4v4.8M15.2 12.2h2"/>"#; GIF = 18, GIF_20 = 20);
