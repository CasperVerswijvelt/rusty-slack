//! The rail's glyphs: an outline for every item and a filled one for the selected item, drawn in
//! one style (round joins, one stroke, a 3.5 to 20.5 box on a 24 grid). Measured against Slack's
//! rail in `docs/reference/slack-ui.md` ("Rail glyphs"). Our own paths, not Slack's files.

use rune::Icon;

use super::icon_shapes::*;

// Stroke 1.45 on the 24 grid: at the 22 pt icon box that is 1.33 pt.

/// One rail item's pair of glyphs. `fill` shapes are outlined at rest and solid when selected;
/// `line` strokes stay strokes in both.
pub struct Glyph {
    pub outline: &'static Icon,
    pub filled: &'static Icon,
}

macro_rules! glyph {
    ($name:ident, $id:literal, fill: $fill:expr, line: $line:expr) => {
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
    fill: home!(),
    line: ""
);
// Two bubbles: the front one fills, the one behind stays an arc with its tail.
glyph!(
    DMS,
    "rs-rail-dms",
    fill: dms_front!(),
    line: dms_back!()
);
// A bell with its clapper.
glyph!(
    ACTIVITY,
    "rs-rail-activity",
    fill: bell_body!(),
    line: bell_clapper!()
);
// A rounded bookmark.
glyph!(
    LATER,
    "rs-rail-later",
    fill: bookmark!(),
    line: ""
);
// Stacked sheets: the front sheet fills, the one behind stays an edge.
glyph!(
    FILES,
    "rs-rail-files",
    fill: sheet_front!(),
    line: sheet_back!()
);

/// The same dots at rest and selected: there is no filled variant of an ellipsis.
pub static MORE: Glyph = Glyph {
    outline: &DOTS,
    filled: &DOTS,
};
pub static DOTS: Icon = Icon {
    name: "rs-rail-more",
    view: 24.0,
    body: r#"<g fill="currentColor"><circle cx="5" cy="12" r="1.9"/><circle cx="12" cy="12" r="1.9"/><circle cx="19" cy="12" r="1.9"/></g>"#,
};
