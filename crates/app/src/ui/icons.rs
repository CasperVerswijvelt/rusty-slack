//! Small line icons for the rail and sidebar. Rune ships no Slack-like set.

use rune::Icon;

macro_rules! line_icon {
    ($name:ident, $id:literal, $body:literal) => {
        pub static $name: Icon = Icon {
            name: $id,
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round">"#,
                $body,
                "</g>"
            ),
        };
    };
}

line_icon!(
    HOME,
    "rs-home",
    r#"<path d="M3 11 12 3l9 8v10h-6v-6H9v6H3z"/>"#
);
line_icon!(DMS, "rs-dms", r#"<path d="M4 4h16v12H9l-5 4z"/>"#);
line_icon!(
    ACTIVITY,
    "rs-activity",
    r#"<path d="M6 17v-6a6 6 0 0 1 12 0v6l2 2H4zM10 21h4"/>"#
);
line_icon!(
    FILES,
    "rs-files",
    r#"<path d="M6 3h8l5 5v13H6zM14 3v5h5"/>"#
);
line_icon!(
    MORE,
    "rs-more",
    r#"<circle cx="5" cy="12" r="1.5"/><circle cx="12" cy="12" r="1.5"/><circle cx="19" cy="12" r="1.5"/>"#
);
line_icon!(
    LOCK,
    "rs-lock",
    r#"<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>"#
);
