//! The rail's glyphs: an outline for every item and a filled one for the selected item, drawn in
//! one style (round joins, one stroke, a 3.5 to 20.5 box on a 24 grid). Measured against Slack's
//! rail in `docs/reference/slack-ui.md` ("Rail glyphs"). Our own paths, not Slack's files.

use rune::Icon;

// Stroke 1.45 on the 24 grid: at the 22 pt icon box that is 1.33 pt.

/// One rail item's pair of glyphs. `fill` shapes are outlined at rest and solid when selected;
/// `line` strokes stay strokes in both.
pub struct Glyph {
    pub outline: &'static Icon,
    pub filled: &'static Icon,
}

macro_rules! glyph {
    ($name:ident, $id:literal, fill: $fill:literal, line: $line:literal) => {
        pub static $name: Glyph = Glyph {
            outline: &Icon {
                name: concat!($id, "-outline"),
                view: 24.0,
                body: concat!(
                    r#"<g fill="none" stroke="currentColor" stroke-width="1.45" stroke-linejoin="round" stroke-linecap="round">"#,
                    $fill,
                    $line,
                    "</g>"
                ),
            },
            filled: &Icon {
                name: concat!($id, "-filled"),
                view: 24.0,
                body: concat!(
                    r#"<g fill="currentColor" stroke="currentColor" stroke-width="1.45" stroke-linejoin="round" stroke-linecap="round">"#,
                    $fill,
                    r#"</g><g fill="none" stroke="currentColor" stroke-width="1.45" stroke-linejoin="round" stroke-linecap="round">"#,
                    $line,
                    "</g>"
                ),
            },
        };
    };
}

// A house with a round door; the door is a hole when solid.
glyph!(
    HOME,
    "rs-rail-home",
    fill: r#"<path fill-rule="evenodd" d="M3.5 11.2 12 3.8l8.5 7.4V19a1.7 1.7 0 0 1-1.7 1.7H5.2A1.7 1.7 0 0 1 3.5 19zM14.2 14.6a2.2 2.2 0 1 0-4.4 0 2.2 2.2 0 0 0 4.4 0z"/>"#,
    line: ""
);
// Two bubbles: the front one fills, the one behind stays an arc with its tail.
glyph!(
    DMS,
    "rs-rail-dms",
    fill: r#"<path d="M3.5 20.5 4.3 17A6 6 0 1 1 8.5 19.9z"/>"#,
    line: r#"<path d="M9.8 8A6 6 0 1 1 18.4 15.4L20.6 19.8 15.4 16.2"/>"#
);
// A bell with its clapper.
glyph!(
    ACTIVITY,
    "rs-rail-activity",
    fill: r#"<path d="M12 3.5A6.5 6.5 0 0 0 5.5 10v3c0 1.8-.7 3.3-2 4.5h17c-1.3-1.2-2-2.7-2-4.5v-3A6.5 6.5 0 0 0 12 3.5z"/>"#,
    line: r#"<path d="M9.8 20.6a2.4 2.4 0 0 0 4.4 0"/>"#
);
// A rounded bookmark.
glyph!(
    LATER,
    "rs-rail-later",
    fill: r#"<path d="M6.5 3.5h11A1.5 1.5 0 0 1 19 5v15.5l-7-4-7 4V5a1.5 1.5 0 0 1 1.5-1.5z"/>"#,
    line: ""
);
// Stacked sheets: the front sheet fills, the one behind stays an edge.
glyph!(
    FILES,
    "rs-rail-files",
    fill: r#"<path d="M9.5 7.5h9a2 2 0 0 1 2 2V15L15 20.5H9.5a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2z"/>"#,
    line: r#"<path d="M7.5 15.5H5.5a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v2M15 20.5v-3.5a2 2 0 0 1 2-2h3.5"/>"#
);

/// The same dots at rest and selected: there is no filled variant of an ellipsis.
pub static MORE: Glyph = Glyph {
    outline: &DOTS,
    filled: &DOTS,
};
static DOTS: Icon = Icon {
    name: "rs-rail-more",
    view: 24.0,
    body: r#"<g fill="currentColor"><circle cx="5" cy="12" r="1.9"/><circle cx="12" cy="12" r="1.9"/><circle cx="19" cy="12" r="1.9"/></g>"#,
};
