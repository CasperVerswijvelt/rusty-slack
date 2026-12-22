//! The Integrations tab: the apps in the channel, read-only (slack-ui.md "Integrations"). An app
//! row is its icon, bold name with an APP badge, and its tagline. Adding an app is not built, so
//! the "Add an App" button renders disabled.

use super::{SMALL_FONT, SMALL_LINE, TEXT_FONT, TEXT_LINE, link};
use crate::ui::{State, avatar, clickable::clickable, fit, modal, theme::*};
use rune::{El, TextStyle, col, el, row, text};
use slack_core::{AppRow, Command, DetailsTab, DetailsView, Loadable, initial};

const INTRO: &str = "Bring the tools you need into this channel to pull reports, start calls, file tickets and more.";
const ICON: f32 = 36.0;
const ICON_RADIUS: f32 = 8.0;
const ROW_PAD: f32 = 12.0;
const BADGE_FONT: f32 = 10.0;
const BADGE_LINE: f32 = 12.5;

pub(super) fn body(s: &State, d: &DetailsView, t: &Theme) -> El {
    let intro = col()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(
            text("Apps")
                .font(TextStyle::new(TEXT_FONT, 700.0).lh(TEXT_LINE))
                .color(t.text_strong),
        )
        .child(
            text(INTRO)
                .w_full()
                .font(TextStyle::new(SMALL_FONT, 400.0).lh(SMALL_LINE))
                .color(t.text_secondary)
                .wrap(),
        )
        .child(modal::button_opt(
            "details-add-app",
            "Add an App",
            modal::Kind::Outline,
            modal::SMALL,
            t,
            None::<fn(&mut State, &mut rune::Tx)>,
        ));
    let list = match &d.integrations {
        Loadable::Loading => note("details-apps-note", "Loading apps\u{2026}", t),
        Loadable::Failed(e) => failed(e, t),
        Loadable::Ready(apps) if apps.is_empty() => {
            note("details-apps-note", "No apps in this channel.", t)
        }
        Loadable::Ready(apps) => col()
            .key("details-apps")
            .w_full()
            .children(apps.iter().enumerate().map(|(i, a)| app(s, i, a, t))),
    };
    col().w_full().gap(16.0).child(intro).child(list)
}

fn note(key: &str, label: &str, t: &Theme) -> El {
    text(label.to_string())
        .key(key.to_string())
        .font(TextStyle::new(TEXT_FONT, 400.0).lh(TEXT_LINE))
        .color(t.text_secondary)
}

fn failed(error: &str, t: &Theme) -> El {
    row()
        .key("details-apps-error")
        .w_full()
        .gap(8.0)
        .child(
            text(error.to_string())
                .font(TextStyle::new(SMALL_FONT, 400.0).lh(SMALL_LINE))
                .color(t.danger)
                .wrap(),
        )
        .child(clickable(
            row()
                .key("details-apps-retry")
                .role("button")
                .child(link("Try again", t)),
            rune::Color::TRANSPARENT,
            Some(|s: &mut State| s.command(Command::SetDetailsTab(DetailsTab::Integrations))),
        ))
}

fn app(s: &State, at: usize, a: &AppRow, t: &Theme) -> El {
    let icon = avatar::tile(
        s,
        a.icon.as_ref(),
        initial(&a.name),
        ICON,
        ICON_RADIUS,
        SECONDARY_FONT,
        (t.badge_text, t.badge_bg),
    );
    let badge = row().px(4.0).py(1.0).radius(2.0).fill(t.tile_bg).child(
        text("APP")
            .font(TextStyle::new(BADGE_FONT, 700.0).lh(BADGE_LINE))
            .color(t.text_secondary),
    );
    let name = fit::fit(row().gap(6.0).center_y())
        .child(
            text(a.name.clone())
                .font(TextStyle::new(TEXT_FONT, 700.0).lh(TEXT_LINE))
                .color(t.text_strong)
                .truncate(),
        )
        .child(badge);
    let mut lines = fit::fit(col().gap(0.0)).child(name);
    if !a.tagline.is_empty() {
        lines = lines.child(
            text(a.tagline.clone())
                .font(TextStyle::new(SMALL_FONT, 400.0).lh(SMALL_LINE))
                .color(t.text_secondary)
                .truncate(),
        );
    }
    row()
        .key(format!("app-{at}"))
        .role("listitem")
        .label(a.name.clone())
        .w_full()
        .padding(ROW_PAD)
        .gap(12.0)
        .center_y()
        .child(icon)
        .child(lines)
        .child(el().grow(1.0))
}
