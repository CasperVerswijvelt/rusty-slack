//! The quiet line above the box of a one-to-one DM: the other person is away, paused their
//! notifications, or has a status that ends (`slack_core::DmNotice`).

use super::{
    State, icons, profile, switcher::fade_through_slot, theme::*, tooltip, window::status_fades,
};
use rune::{El, LiveRegion, TextStyle, Tx, col, icon, row, text};
use slack_core::{DmNotice, NoticeIcon, ViewState};

/// What was announced of the DM on screen, so each notice is said once per opening.
#[derive(Default)]
pub(super) struct Told {
    channel: Option<String>,
    texts: Vec<String>,
}

/// The key of the drawn line: a toast sits above it.
pub(super) fn key(n: &DmNotice) -> String {
    format!("dm-notice-{}", n.text)
}

/// The notice in its slot, which grows from nothing and back; one notice fades to the next.
pub(super) fn slot(s: &State, t: &Theme) -> El {
    let notice = s.view_state().dm_notice.as_ref();
    let line = notice.map(|n| (key(n), col().w_full().child(line(s, n, t))));
    fade_through_slot(line).w_full()
}

fn line(s: &State, n: &DmNotice, t: &Theme) -> El {
    let glyph = match &n.icon {
        NoticeIcon::Status(e) => {
            profile::status_chip(s, e, "", DM_NOTICE_GLYPH, "dm-notice-emoji".into(), t)
        }
        NoticeIcon::Paused => icon(&icons::BELL_OFF_14, DM_NOTICE_GLYPH).color(t.text_secondary),
    };
    let line = row()
        .w_full()
        .h(COMPOSER_NOTE_H)
        .px(COMPOSER_INSET)
        .gap(DM_NOTICE_GAP)
        .center_y()
        .role("note")
        .label(n.text.clone())
        .child(glyph)
        .child(
            text(n.text.clone())
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_secondary)
                .truncate(),
        );
    tooltip::tip(line, n.text.clone(), Vec::new())
}

impl State {
    /// Core's view landed on `before`: says a notice that is new since the DM opened. Whether it
    /// came, went or changed in the open DM, which eases; one that opens with its DM is there.
    pub(super) fn dm_notice_changed(&mut self, before: &ViewState, tx: &mut Tx) -> bool {
        let v = self.view.clone();
        if self.dm_told.channel != v.selected {
            self.dm_told = Told {
                channel: v.selected.clone(),
                texts: Vec::new(),
            };
        }
        if let Some(n) = v.dm_notice.as_ref().filter(|_| self.new_msg.is_none())
            && !self.dm_told.texts.contains(&n.text)
        {
            self.dm_told.texts.push(n.text.clone());
            tx.announce(n.text.clone(), LiveRegion::Polite);
        }
        // One that lands with the window comes in with it.
        status_fades(tx)
            && before.team_id == v.team_id
            && before.selected == v.selected
            && before.dm_notice != v.dm_notice
    }
}
