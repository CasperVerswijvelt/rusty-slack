//! Small line icons for the rail and sidebar. Rune ships no Slack-like set.

use rune::Icon;

macro_rules! line_icon {
    ($name:ident, $id:literal, $body:literal) => {
        line_icon!($name, $id, $body, "1.8");
    };
    ($name:ident, $id:literal, $body:literal, $stroke:literal) => {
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

/// A formatting strip icon: the strip draws these at 21.25 px, where stroke 2.25 is the 2 px stem
/// of Slack's glyphs (slack-ui.md "Composer (channel)").
macro_rules! strip_icon {
    ($name:ident, $id:literal, $body:literal) => {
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
    HOME,
    "rs-home",
    r#"<path d="M3 11 12 3l9 8v10h-6v-6H9v6H3z"/>"#
);
line_icon!(DMS, "rs-dms", r#"<path d="M4 4h16v12H9l-5 4z"/>"#);
line_icon!(
    FILES,
    "rs-files",
    r#"<path d="M6 3h8l5 5v13H6zM14 3v5h5"/>"#
);
line_icon!(
    GIF,
    "rs-gif",
    r#"<rect x="2.5" y="5" width="19" height="14" rx="3"/><path d="M9.6 10.2A1.9 1.9 0 0 0 6.2 11.4v1.2a1.9 1.9 0 0 0 3.6.7v-1.1H8.6M12.6 9.6v4.8M18 9.6h-2.6v4.8M15.4 12.2h2.1"/>"#,
    "1.5"
);
line_icon!(
    SEARCH,
    "rs-search",
    r#"<circle cx="11" cy="11" r="6.5"/><path d="m16 16 4.5 4.5"/>"#
);
line_icon!(
    MORE,
    "rs-more",
    r#"<circle cx="5" cy="12" r="1.5"/><circle cx="12" cy="12" r="1.5"/><circle cx="19" cy="12" r="1.5"/>"#
);
line_icon!(
    BELL,
    "rs-bell",
    r#"<path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/>"#
);
// The header bell per level: mentions get an "@" ring in the body, muted a slash.
line_icon!(
    BELL_AT,
    "rs-bell-at",
    r#"<path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/><circle cx="12" cy="10.5" r="2"/><path d="M14 9v2.2a1 1 0 0 0 2 0V10.5"/>"#
);
line_icon!(
    BELL_OFF,
    "rs-bell-off",
    r#"<path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/><path d="M3 3l18 18"/>"#
);
line_icon!(
    ZZZ,
    "rs-zzz",
    r#"<path d="M3 5h8l-8 8h8M13 12h7l-7 7h7"/>"#,
    "2.4"
);
line_icon!(
    COPY,
    "rs-copy",
    r#"<rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>"#
);
line_icon!(
    LOCK,
    "rs-lock",
    r#"<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>"#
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
strip_icon!(
    LINK,
    "rs-link",
    r#"<path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"/>"#
);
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
strip_icon!(CODE, "rs-code", r#"<path d="m9 7-5 5 5 5M15 7l5 5-5 5"/>"#);
strip_icon!(
    CODE_BLOCK,
    "rs-code-block",
    r#"<path d="M9 7V4.5h6V7"/><rect x="4.5" y="7" width="15" height="12.5" rx="2"/><path d="m9.5 10.5-2 2.5 2 2.5M12.8 10l-1.6 6M14.5 10.5l2 2.5-2 2.5"/>"#
);
strip_icon!(
    PARAGRAPH,
    "rs-paragraph",
    r#"<path d="M13 4v16M17 4v16M17 4H9.5a4.5 4.5 0 0 0 0 9H13"/>"#
);
strip_icon!(
    DIVIDER,
    "rs-divider",
    r#"<path d="M4 12h16M8 6h8M8 18h8"/>"#
);
line_icon!(
    ARROW_LEFT,
    "rs-arrow-left",
    r#"<path d="M20 12H5M11 6l-6 6 6 6"/>"#
);
line_icon!(
    ARROW_RIGHT,
    "rs-arrow-right",
    r#"<path d="M4 12h15M13 6l6 6-6 6"/>"#
);
line_icon!(PLUS, "rs-plus", r#"<path d="M12 5v14M5 12h14"/>"#);
line_icon!(MINUS, "rs-minus", r#"<path d="M5 12h14"/>"#);
line_icon!(
    ROTATE,
    "rs-rotate",
    r#"<path d="M20 12a8 8 0 1 1-2.6-5.9"/><path d="M20 4v5h-5"/>"#
);
line_icon!(
    EMOJI,
    "rs-emoji",
    r#"<circle cx="12" cy="12" r="9"/><path d="M8 14a4.5 4.5 0 0 0 8 0M9 9.5v.5M15 9.5v.5"/>"#
);
line_icon!(
    MENTION,
    "rs-mention",
    r#"<circle cx="12" cy="12" r="4"/><path d="M16 8v5a3 3 0 0 0 6 0v-1a10 10 0 1 0-4 8"/>"#
);
line_icon!(
    VIDEO,
    "rs-video",
    r#"<rect x="3" y="6" width="12" height="12" rx="2"/><path d="m15 11 6-3v8l-6-3"/>"#
);
line_icon!(
    MIC,
    "rs-mic",
    r#"<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3"/>"#
);
line_icon!(
    SLASH,
    "rs-slash",
    r#"<rect x="3" y="3" width="18" height="18" rx="3"/><path d="M14.5 7 9.5 17"/>"#
);
line_icon!(SEND, "rs-send", r#"<path d="M3 4l18 8-18 8 3-8zM6 12h8"/>"#);
line_icon!(
    CHEVRON_DOWN,
    "rs-chevron-down",
    r#"<path d="m6 9 6 6 6-6"/>"#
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
line_icon!(CLOSE, "rs-close", r#"<path d="m6 6 12 12M18 6 6 18"/>"#);

// Message hover toolbar and menu.
line_icon!(REPLY, "rs-reply", r#"<path d="M4 5h16v11H11l-5 4v-4H4z"/>"#);
line_icon!(
    FORWARD,
    "rs-forward",
    r#"<path d="M14 5l7 6.5-7 6.5v-4c-5.5 0-8.5 1.2-11 5 .8-6.5 4.5-9.5 11-10z"/>"#
);
line_icon!(
    EMOJI_ADD,
    "rs-emoji-add",
    r#"<circle cx="11" cy="12" r="8"/><path d="M7.5 14a4 4 0 0 0 7 0M8.5 10v.5M13.5 10v.5M19 3v5M16.5 5.5h5"/>"#
);

line_icon!(
    PENCIL,
    "rs-pencil",
    r#"<g transform="translate(4 0)"><path d="M4 20h4L19 9l-4-4L4 16z"/><path d="m13.5 6.5 4 4"/></g>"#
);

// Sidebar header and top group.
line_icon!(
    COMPOSE,
    "rs-compose",
    r#"<path d="M5 20h4L20 9l-4-4L5 16zM14 7l3 3M12 20h8"/>"#
);
line_icon!(
    UNREADS,
    "rs-unreads",
    r#"<path d="M4 4h16v12H9l-5 4z"/><path d="M8 8.5h8M8 12h5"/>"#
);
line_icon!(
    THREADS,
    "rs-threads",
    r#"<path d="M3 5h12v8H8l-3 3v-3H3zM18 9h3v8h-2v3l-3-3H9v-2"/>"#
);
// Section headers at rest (Starred, Channels, custom); Direct messages uses `DMS`.
line_icon!(
    STAR,
    "rs-star",
    r#"<path d="m12 3.5 2.6 5.5 6 .8-4.4 4.2 1.1 6-5.3-2.9-5.3 2.9 1.1-6L3.4 9.8l6-.8z"/>"#
);
line_icon!(
    CHANNELS,
    "rs-channels",
    r#"<rect x="3.5" y="3.5" width="17" height="17" rx="3"/><path d="M10 7.5 8.5 16.5M15.5 7.5 14 16.5M7 10.5h10M6.5 13.5h10"/>"#
);
line_icon!(
    FOLDER,
    "rs-folder",
    r#"<path d="M3.5 6.5a1.5 1.5 0 0 1 1.5-1.5h4.5l2 2.5H19a1.5 1.5 0 0 1 1.5 1.5v9A1.5 1.5 0 0 1 19 19.5H5A1.5 1.5 0 0 1 3.5 18z"/>"#
);
line_icon!(
    BOOKMARK,
    "rs-bookmark",
    r#"<path d="M6 3h12v18l-6-4.5L6 21z"/>"#
);
line_icon!(
    PIN,
    "rs-pin",
    r#"<path d="M9 4h6l-1 6 3 3v1.5H7V13l3-3zM12 14.5V21"/>"#
);
line_icon!(
    CLOCK,
    "rs-clock",
    r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>"#
);
line_icon!(
    TRASH,
    "rs-trash",
    r#"<path d="M4.5 7h15M9.5 7V4.5h5V7M6.5 7l1 13h9l1-13M10 11v6M14 11v6"/>"#
);
// File type tiles of the Files view.
line_icon!(
    FILE_IMAGE,
    "rs-file-image",
    r#"<rect x="3.5" y="4.5" width="17" height="15" rx="2.5"/><circle cx="9" cy="10" r="1.6"/><path d="m4 17 5-4.5 3.5 3 3-2.5 4.5 4"/>"#
);
line_icon!(
    FILE_ARCHIVE,
    "rs-file-archive",
    r#"<rect x="3.5" y="4.5" width="17" height="4.5" rx="1"/><path d="M5 9v9.5A1.5 1.5 0 0 0 6.5 20h11a1.5 1.5 0 0 0 1.5-1.5V9M10 13h4"/>"#
);
line_icon!(
    EYE,
    "rs-eye",
    r#"<path d="M2 12s3.5-6.5 10-6.5S22 12 22 12s-3.5 6.5-10 6.5S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#
);
// Channel header.
line_icon!(
    KEBAB,
    "rs-kebab",
    r#"<circle cx="12" cy="5" r="1.5"/><circle cx="12" cy="12" r="1.5"/><circle cx="12" cy="19" r="1.5"/>"#
);
line_icon!(
    HEADSET,
    "rs-headset",
    r#"<path d="M4 15v-3a8 8 0 0 1 16 0v3"/><rect x="3.5" y="14" width="4" height="6" rx="1.5"/><rect x="16.5" y="14" width="4" height="6" rx="1.5"/>"#
);
line_icon!(
    PEOPLE,
    "rs-people",
    r#"<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20a6.5 6.5 0 0 1 13 0zM16 4.8a3.5 3.5 0 0 1 0 6.4M18 14a6.5 6.5 0 0 1 3.5 6"/>"#
);
/// The star of a starred conversation: solid.
pub static STAR_FILLED: Icon = Icon {
    name: "rs-star-filled",
    view: 24.0,
    body: r#"<path d="m12 3.5 2.6 5.5 6 .8-4.4 4.2 1.1 6-5.3-2.9-5.3 2.9 1.1-6L3.4 9.8l6-.8z" fill="currentColor" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/>"#,
};
/// The small solid triangle after a picture's title: the fold caret, pointing down.
pub static CARET_DOWN: Icon = Icon {
    name: "rs-caret-down",
    view: 24.0,
    body: r#"<path d="M4 8h16l-8 9z" fill="currentColor" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/>"#,
};
/// The bookmark of a saved message: solid.
pub static BOOKMARK_FILLED: Icon = Icon {
    name: "rs-bookmark-filled",
    view: 24.0,
    body: r#"<path d="M6 3h12v18l-6-4.5L6 21z" fill="currentColor" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/>"#,
};
