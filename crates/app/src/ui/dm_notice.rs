//! The quiet line above the box of a one-to-one DM: the other person is away, paused their
//! notifications, or has a status that ends (`slack_core::DmNotice`).

use super::{
    Pane, State, icons, profile, switcher::fade_through_slot, theme::*, tooltip,
    window::status_fades,
};
use rune::{El, LiveRegion, TextStyle, Tx, col, icon, row, text};
use slack_core::{DmNotice, NoticeIcon, NoticeId, ViewState};

/// What was announced of the DM on screen, so each notice is said once per opening.
#[derive(Default)]
pub(super) struct Told {
    channel: Option<String>,
    notices: Vec<NoticeId>,
}

/// The key of the drawn line: a toast sits above it.
pub(super) fn key(n: &DmNotice) -> String {
    format!("dm-notice-{}", n.text)
}

/// The notice in its slot, which grows from nothing and back; one notice fades to the next.
pub(super) fn slot(s: &State, pane: Pane, t: &Theme) -> El {
    let notice = s.conv(pane).dm_notice.as_ref();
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
        .child(glyph.a11y_hidden())
        .child(
            text(n.text.clone())
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_secondary)
                .truncate()
                .a11y_hidden(),
        );
    tooltip::tip(line, n.text.clone(), Vec::new())
}

impl State {
    /// Core's view landed on `before`: whether the notice came, went or changed in the open DM,
    /// which eases; one that opens with its DM is there.
    pub(super) fn dm_notice_changed(&self, before: &ViewState, tx: &Tx) -> bool {
        let v = &self.view;
        // One that lands with the window comes in with it.
        status_fades(tx)
            && before.team_id == v.team_id
            && before.selected == v.selected
            && before.dm_notice != v.dm_notice
    }

    /// Says a notice that is new since the DM opened, once its DM is drawn. Every frame.
    pub(super) fn say_dm_notice(&mut self, tx: &mut Tx) {
        let v = self.view.clone();
        if self.open.dm_told.channel != v.selected {
            self.open.dm_told = Told {
                channel: v.selected.clone(),
                notices: Vec::new(),
            };
        }
        if let Some(n) = &v.dm_notice
            && !self.open.dm_told.notices.contains(&n.about)
            && self.conversation_drawn()
        {
            self.open.dm_told.notices.push(n.about.clone());
            tx.announce(n.text.clone(), LiveRegion::Polite);
        }
    }
}
