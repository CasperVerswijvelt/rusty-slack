//! The Settings tab: Channel name (rename) and posting permissions, Notifications (the level as
//! radio rows, Mute and hide), Leave channel and, where allowed, "Change to a private channel"
//! and "Archive channel for everyone" in red, or "Unarchive this channel".

use super::about::{card, edit_link, field, field_with, leave_row};
use super::{CARD_RADIUS, Confirm, TEXT_FONT, TEXT_LINE};
use crate::ui::{State, clickable::clickable, theme::*};
use rune::{Color, El, TextStyle, Tx, col, el, row, text};
use slack_core::{BellChoice, DetailsView, SettingRight};

const RADIO: f32 = 18.0;
const RADIO_ROW_H: f32 = 48.0;
const ROW_PAD_X: f32 = 20.0;
const ACTION_H: f32 = 55.0;

pub(super) fn body(s: &State, d: &DetailsView, t: &Theme) -> El {
    let name = field(
        "name",
        "Channel name",
        &d.title,
        "",
        d.can_rename
            .then_some(|s: &mut State, tx: &mut Tx| s.ask_rename(tx)),
        t,
    );
    let mut about = vec![name];
    about.extend(posting_row(d, t));
    let mut out = col()
        .w_full()
        .gap(16.0)
        .child(card(about, t))
        .child(heading("Notify you about\u{2026}", t))
        .child(notifications(d, t))
        .child(card(vec![leave_row(s, d, t)], t));
    let mut admin = Vec::new();
    admin.extend(private_row(d, t));
    if d.can_archive {
        admin.push(archive_row(t));
    }
    if d.is_archived && d.can_unarchive {
        admin.push(unarchive_row(d.unarchiving, t));
    }
    if !admin.is_empty() {
        out = out.child(card(admin, t));
    }
    out
}

/// "Posting permissions" with what they are now; Edit waits for them to be read.
fn posting_row(d: &DetailsView, t: &Theme) -> Option<El> {
    if d.edit_posting == SettingRight::No {
        return None;
    }
    let now = d.posting.filter(|_| d.edit_posting == SettingRight::Yes);
    let edit = now.map(|was| {
        move |s: &mut State, tx: &mut Tx| {
            let draft = was.normal();
            s.ask_details_confirm(Confirm::Posting { was, draft }, tx)
        }
    });
    let label = "Posting permissions";
    let edit = Some(edit_link("posting", label, edit, t));
    let summary = d.posting.map_or("", |p| p.summary());
    Some(field_with("posting", label, summary, "", edit, t))
}

fn heading(label: &str, t: &Theme) -> El {
    text(label.to_string())
        .font(TextStyle::new(TEXT_FONT, 700.0).lh(TEXT_LINE))
        .color(t.text_strong)
}

/// The bell menu's three rows: one is checked, as core says (`ChannelBell::choice`).
fn notifications(d: &DetailsView, t: &Theme) -> El {
    let current = d.notify.choice();
    card(
        BellChoice::ALL
            .into_iter()
            .map(|choice| {
                let (conversation, bell) = (d.conversation.clone(), d.notify.clone());
                radio(
                    match choice {
                        BellChoice::AllNewPosts => "details-level-all",
                        BellChoice::JustMentions => "details-level-mentions",
                        BellChoice::MuteAndHide => "details-level-mute",
                    },
                    choice.label(),
                    choice == current,
                    t,
                    Some(move |s: &mut State, _: &mut Tx| {
                        for c in choice.commands(&bell, &conversation) {
                            s.command(c);
                        }
                    }),
                )
            })
            .collect(),
        t,
    )
    .role("radiogroup")
    .label("Notifications")
}

/// A radio row: a ring with a dot when checked, and the label.
pub(super) fn radio(
    key: &str,
    label: &str,
    checked: bool,
    t: &Theme,
    action: Option<impl Fn(&mut State, &mut Tx) + 'static>,
) -> El {
    let ring = if checked {
        t.accent_blue
    } else {
        t.checkbox_border
    };
    let dot = el()
        .size(RADIO / 2.0, RADIO / 2.0)
        .radius(RADIO / 4.0)
        .fill(if checked {
            t.accent_blue
        } else {
            Color::TRANSPARENT
        });
    clickable(
        row()
            .key(key.to_string())
            .role("radio")
            .label(label.to_string())
            .checked(checked)
            .w_full()
            .h(RADIO_ROW_H)
            .px(ROW_PAD_X)
            .gap(12.0)
            .center_y()
            .radius(CARD_RADIUS)
            .child(
                row()
                    .size(RADIO, RADIO)
                    .radius(RADIO / 2.0)
                    .border(1.5, ring)
                    .center()
                    .child(dot),
            )
            .child(
                text(label.to_string())
                    .font(TextStyle::new(TEXT_FONT, 400.0).lh(TEXT_LINE))
                    .color(t.text_strong),
            ),
        t.hover_pane,
        action,
    )
}

fn archive_row(t: &Theme) -> El {
    action_row(
        "details-archive",
        "Archive channel for everyone",
        t.danger,
        Some(|s: &mut State, tx: &mut Tx| s.ask_details_confirm(Confirm::Archive, tx)),
        t,
    )
}

fn unarchive_row(unarchiving: bool, t: &Theme) -> El {
    let ask = |s: &mut State, tx: &mut Tx| s.ask_details_confirm(Confirm::Unarchive, tx);
    action_row(
        "details-unarchive",
        "Unarchive this channel",
        t.text_strong,
        (!unarchiving).then_some(ask),
        t,
    )
}

fn private_row(d: &DetailsView, t: &Theme) -> Option<El> {
    if d.make_private == SettingRight::No {
        return None;
    }
    let ask = |s: &mut State, tx: &mut Tx| s.ask_details_confirm(Confirm::MakePrivate, tx);
    Some(action_row(
        "details-make-private",
        "Change to a private channel",
        t.text_strong,
        (d.make_private == SettingRight::Yes).then_some(ask),
        t,
    ))
}

/// A card row that is one button.
fn action_row(
    key: &str,
    label: &'static str,
    ink: Color,
    action: Option<impl Fn(&mut State, &mut Tx) + 'static>,
    t: &Theme,
) -> El {
    clickable(
        row()
            .key(key.to_string())
            .role("button")
            .label(label)
            .w_full()
            .h(ACTION_H)
            .px(ROW_PAD_X)
            .center_y()
            .radius(CARD_RADIUS)
            .child(
                text(label)
                    .font(TextStyle::new(TEXT_FONT, 700.0).lh(TEXT_LINE))
                    .color(ink),
            ),
        t.hover_pane,
        action,
    )
}
