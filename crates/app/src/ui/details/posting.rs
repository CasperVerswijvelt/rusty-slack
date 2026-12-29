//! The posting permissions dialog, stacked over the settings tab: who can post, who can reply
//! in threads and whether @here and @channel notify. "Save Changes" waits for a change. It is
//! one of the details' confirms ([`Confirm::Posting`]), so it closes with them.

use super::{Confirm, TEXT_FONT, TEXT_LINE, about::card, settings::radio};
use crate::ui::{
    State, checkbox,
    clickable::{roomy, tall},
    icons,
    modal::{self, Kind},
    theme::*,
};
use rune::{Color, El, TextStyle, Tx, col, row, spacer, text};
use slack_core::{ChannelAdminCommand, Command, Posting, PostingWho};

/// Pixels at 100%, not scaled by `z`, as the details modal.
const W: f32 = 520.0;
const BOX: f32 = 16.0;
const EVERYONE_KEY: &str = "posting-post-everyone";
const ADMINS_KEY: &str = "posting-post-admins";

/// Key of the chosen first radio: focused on open.
pub(super) fn focus_key(draft: &Posting) -> &'static str {
    match draft.post {
        PostingWho::Everyone => EVERYONE_KEY,
        PostingWho::Admins => ADMINS_KEY,
    }
}

impl State {
    fn edit_posting(&mut self, edit: impl FnOnce(&mut Posting)) {
        if let Some(Confirm::Posting { draft, .. }) = &mut self.details_confirm {
            edit(draft);
            *draft = draft.normal();
        }
    }

    fn save_posting(&mut self) {
        let Some(Confirm::Posting { draft, .. }) = self.details_confirm.take() else {
            return;
        };
        if let Some(d) = self.view.details.as_ref() {
            let channel = d.conversation.clone();
            self.command(Command::ChannelAdmin(ChannelAdminCommand::SetPosting {
                channel,
                posting: draft,
            }));
        }
    }
}

pub(super) fn dialog(was: Posting, draft: Posting, t: &Theme) -> El {
    let heading = |words: &str| {
        text(words.to_string())
            .font(TextStyle::new(TEXT_FONT, 700.0).lh(TEXT_LINE))
            .color(t.text_strong)
    };
    let choice = |key: &str, label: &str, on: bool, action: Option<fn(&mut Posting)>| {
        let action = action.map(|edit| move |s: &mut State, _: &mut Tx| s.edit_posting(edit));
        radio(key, label, on, t, action)
    };
    let post = card(
        vec![
            choice(
                EVERYONE_KEY,
                "Everyone",
                draft.post == PostingWho::Everyone,
                Some(|p| p.post = PostingWho::Everyone),
            ),
            choice(
                "posting-post-admins",
                "Workspace admins only",
                draft.post == PostingWho::Admins,
                Some(|p| p.post = PostingWho::Admins),
            ),
        ],
        t,
    )
    .role("radiogroup")
    .label("Who can post messages");
    // When everyone may post, everyone may reply: there is nothing to choose.
    let narrowed = draft.post == PostingWho::Admins;
    let threads = card(
        vec![
            choice(
                "posting-threads-everyone",
                "Everyone",
                draft.threads == PostingWho::Everyone,
                Some(|p| p.threads = PostingWho::Everyone),
            ),
            choice(
                "posting-threads-admins",
                "Workspace admins only",
                draft.threads == PostingWho::Admins,
                narrowed.then_some(|p: &mut Posting| p.threads = PostingWho::Admins),
            ),
        ],
        t,
    )
    .role("radiogroup")
    .label("Who can reply in threads");
    let footer = row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .child(spacer())
        .child(modal::button(
            "details-posting-cancel",
            "Cancel",
            Kind::Outline,
            modal::MEDIUM,
            t,
            |s: &mut State, _| s.details_confirm = None,
        ))
        .child(modal::button_opt(
            "details-posting-save",
            "Save Changes",
            Kind::Primary,
            modal::MEDIUM,
            t,
            (draft != was.normal()).then_some(|s: &mut State, _: &mut Tx| s.save_posting()),
        ));
    let title = "Posting permissions";
    let header = row()
        .w_full()
        .center_y()
        .child(
            text(title)
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(modal::glyph_button(
            "posting-close",
            "Close",
            &icons::CLOSE_16,
            t,
            |s| s.details_confirm = None,
        ));
    let body = [
        col()
            .w_full()
            .gap(8.0)
            .child(heading("Who can post"))
            .child(post),
        col()
            .w_full()
            .gap(8.0)
            .child(heading("Who can reply in threads"))
            .child(threads),
        mentions(draft.mentions, t),
    ];
    modal::scrim_pinned(
        modal::Frame {
            key: "details-posting".into(),
            scrim_key: "details-posting-scrim".into(),
            role: "dialog",
            label: title.into(),
            w: W,
            gap: FORM_DIALOG_GAP,
            shadow: true,
        },
        t,
        modal::footed(FORM_DIALOG_GAP, header, body, footer),
        |s| s.details_confirm = None,
    )
    .on_mount(move |_: &mut State, tx: &mut Tx| tx.focus(focus_key(&was), true))
}

fn mentions(on: bool, t: &Theme) -> El {
    let label = "Allow @here and @channel mentions";
    row().w_full().py(4.0).child(roomy(
        row()
            .key("posting-mentions")
            .role("checkbox")
            .label(label)
            .checked(on),
        row()
            .gap(8.0)
            .center_y()
            .child(checkbox::checkbox(on, BOX, t))
            .child(
                text(label)
                    .font(TextStyle::new(TEXT_FONT, 400.0).lh(TEXT_LINE))
                    .color(t.text_strong),
            ),
        tall(),
        Color::TRANSPARENT,
        Some(|s: &mut State| s.edit_posting(|p| p.mentions = !p.mentions)),
    ))
}
