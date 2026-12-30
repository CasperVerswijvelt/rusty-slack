//! Over the search results: what of them comes (or may come) from channels left out, with
//! "Show" or "Hide" for the counted ones, and the "Load more" a page that showed nothing waits for.

use super::{State, modal, switcher::fade_through_slot, theme::*};
use rune::{El, TextStyle, Tx, row, text};
use slack_core::{Command, LeftOutCommand, SearchView};

const LINE_KEY: &str = "search-left-out";

/// The line; empty without such results.
pub(super) fn line(v: &SearchView, t: &Theme) -> El {
    let shown = v.left_out.shown;
    let found = v.left_out_line().map(|words| {
        let (label, said) = match shown {
            true => ("Hide", "Hide results from channels you left out"),
            false => ("Show", "Show results from channels you left out"),
        };
        let press = move |s: &mut State, _: &mut Tx| {
            s.command(Command::LeftOut(LeftOutCommand::Show(!shown)))
        };
        let button = modal::button(
            LINE_KEY,
            label,
            modal::Kind::Outline,
            modal::SMALL,
            t,
            press,
        );
        let words = text(words)
            .font(TextStyle::new(SECONDARY_FONT, 400.0))
            .color(t.text_tertiary)
            .wrap()
            .min_w(0.0);
        // Without a counted result there is nothing to show.
        let button = (v.hidden().count > 0).then(|| button.label(said).shrink_by(0.0));
        let line = row()
            .w_full()
            .px(GUTTER)
            .py(z(8.0))
            .gap(z(12.0))
            .center_y()
            .child(row().grow(1.0).min_w(0.0).child(words))
            .children(button);
        ("left-out".to_string(), line)
    });
    fade_through_slot(found).w_full()
}

/// From the keyboard the focus goes to the line, as this button goes by its own press.
pub(super) fn load_more(t: &Theme) -> El {
    let press = |s: &mut State, tx: &mut Tx| {
        s.search_next();
        if tx.focus_visible() {
            tx.focus(LINE_KEY, true);
        }
    };
    modal::button(
        "search-load-more",
        "Load more",
        modal::Kind::Outline,
        modal::SMALL,
        t,
        press,
    )
}
