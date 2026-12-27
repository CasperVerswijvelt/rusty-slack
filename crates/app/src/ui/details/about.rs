//! The About tab: field cards (Channel name, Topic, Description, Created by), Leave channel and
//! the channel id; a DM shows the other person's local time. Edit opens a stacked form
//! (`form_modal`); what each person may edit is core's `can_*`.

use super::{CARD_RADIUS, SMALL_FONT, SMALL_LINE, TEXT_FONT, TEXT_LINE, link};
use crate::ui::{
    State,
    clickable::{clickable, roomy_inner, tall_above},
    form_modal, icons, modal,
    theme::*,
};
use rune::{El, TextStyle, Tx, col, el, icon, row, spacer, text};
use slack_core::{Command, DetailsView, FormKey, FormText, normalize_rename_name};
use std::sync::Arc;

const ROW_PAD_X: f32 = 20.0;
const ROW_PAD_Y: f32 = 16.0;
const LEAVE_H: f32 = 55.0;
/// Slack's cap on a topic and a description.
const NOTE_MAX: usize = 250;

pub(super) fn body(s: &State, d: &DetailsView, t: &Theme) -> El {
    if d.is_dm {
        return dm(d, t);
    }
    let name = d.title.clone();
    let edit = |can: bool, ask: fn(&mut State, &mut Tx)| can.then_some(ask);
    let mut rows = vec![
        field(
            "name",
            "Channel name",
            &name,
            "",
            edit(d.can_rename, |s, tx| s.ask_rename(tx)),
            t,
        ),
        field(
            "topic",
            "Topic",
            &d.topic,
            placeholder(d, "Add a topic"),
            edit(d.can_edit_topic, |s, tx| s.ask_note(false, tx)),
            t,
        ),
        field(
            "description",
            "Description",
            &d.description,
            placeholder(d, "Add a description"),
            edit(d.can_edit_topic, |s, tx| s.ask_note(true, tx)),
            t,
        ),
    ];
    if let Some((who, when)) = &d.created_by {
        rows.push(field(
            "created",
            "Created by",
            &format!("{who} on {when}"),
            "",
            None::<fn(&mut State, &mut Tx)>,
            t,
        ));
    }
    let mut out = col().w_full().gap(16.0);
    if d.is_archived {
        out = out.child(
            text("This channel is archived.")
                .key("details-archived")
                .font(TextStyle::new(SMALL_FONT, 400.0).lh(SMALL_LINE))
                .color(t.text_secondary),
        );
    }
    out.child(card(rows, t))
        .child(card(vec![leave_row(s, d, t)], t))
        .child(channel_id(d, t))
}

/// The placeholder of an empty value: not before the facts are read.
fn placeholder(d: &DetailsView, text: &'static str) -> &'static str {
    if d.loaded { text } else { "" }
}

/// A direct message: the other person's local time.
fn dm(d: &DetailsView, t: &Theme) -> El {
    let label = d
        .peer
        .as_ref()
        .map(|p| p.local_time_label.clone())
        .filter(|l| !l.is_empty());
    let full = d.peer.as_ref().map(|p| {
        let user = p.user.clone();
        row().w_full().child(modal::button(
            "details-full-profile",
            "View full profile",
            modal::Kind::Outline,
            modal::MEDIUM,
            t,
            move |s: &mut State, tx: &mut Tx| s.open_full_profile(&user, tx),
        ))
    });
    let time = match label {
        Some(label) => card(
            vec![
                row()
                    .key("details-local-time")
                    .w_full()
                    .px(ROW_PAD_X)
                    .py(ROW_PAD_Y)
                    .gap(10.0)
                    .center_y()
                    .child(icon(&icons::CLOCK, 18.0).color(t.text_secondary))
                    .child(
                        text(label)
                            .font(TextStyle::new(TEXT_FONT, 400.0).lh(TEXT_LINE))
                            .color(t.text_strong),
                    ),
            ],
            t,
        ),
        None => col(),
    };
    col().w_full().gap(16.0).child(time).children(full)
}

/// A bordered card of rows with a hairline between them.
pub(super) fn card(rows: Vec<El>, t: &Theme) -> El {
    let last = rows.len().saturating_sub(1);
    col()
        .w_full()
        .radius(CARD_RADIUS)
        .border(1.0, t.popup_ring)
        .children(rows.into_iter().enumerate().flat_map(move |(i, r)| {
            let rule = (i != last).then(|| el().w_full().h(1.0).fill(t.popup_ring));
            [Some(r), rule].into_iter().flatten()
        }))
}

/// A card row: the label, an Edit link when `edit` is given, and the value (or its
/// placeholder in grey) under it.
pub(super) fn field(
    name: &str,
    label: &str,
    value: &str,
    placeholder: &'static str,
    edit: Option<impl Fn(&mut State, &mut Tx) + 'static>,
    t: &Theme,
) -> El {
    let edit = edit.map(|action| edit_link(name, label, Some(action), t));
    field_with(name, label, value, placeholder, edit, t)
}

/// A card row's Edit link; with no action it is drawn disabled.
pub(super) fn edit_link(
    name: &str,
    label: &str,
    action: Option<impl Fn(&mut State, &mut Tx) + 'static>,
    t: &Theme,
) -> El {
    roomy_inner(
        row()
            .key(format!("details-edit-{name}"))
            .role("button")
            .label(format!("Edit {}", label.to_lowercase())),
        row().child(link("Edit", t)),
        tall_above(),
        0.0,
        rune::Color::TRANSPARENT,
        action,
    )
}

/// As [`field`], with the link at the end of the label's line given whole.
pub(super) fn field_with(
    name: &str,
    label: &str,
    value: &str,
    placeholder: &'static str,
    edit: Option<El>,
    t: &Theme,
) -> El {
    let head = row()
        .w_full()
        .center_y()
        .child(
            text(label.to_string())
                .font(TextStyle::new(TEXT_FONT, 700.0).lh(TEXT_LINE))
                .color(t.text_strong),
        )
        .child(spacer())
        .children(edit);
    let (shown, color) = if value.is_empty() {
        (placeholder, t.text_tertiary)
    } else {
        (value, t.text_body)
    };
    col()
        .key(format!("details-field-{name}"))
        .w_full()
        .px(ROW_PAD_X)
        .py(ROW_PAD_Y)
        .child(head)
        .children((!shown.is_empty()).then(|| {
            text(shown.to_string())
                .key(format!("details-value-{name}"))
                .font(TextStyle::new(TEXT_FONT, 400.0).lh(TEXT_LINE))
                .color(color)
                .wrap_anywhere()
        }))
}

/// "Leave channel" in red; disabled where Slack refuses it (#general). A private channel asks
/// first, a public one leaves at once.
pub(super) fn leave_row(_: &State, d: &DetailsView, t: &Theme) -> El {
    let (conversation, private) = (d.conversation.clone(), d.is_private);
    let action = d.can_leave.then_some({
        move |s: &mut State, tx: &mut Tx| {
            if private {
                s.ask_details_confirm(super::Confirm::Leave, tx);
            } else {
                s.command(Command::Leave {
                    channel: conversation.clone(),
                });
            }
        }
    });
    clickable(
        row()
            .key("details-leave")
            .role("button")
            .label("Leave channel")
            .w_full()
            .h(LEAVE_H)
            .px(ROW_PAD_X)
            .center_y()
            .radius(CARD_RADIUS)
            .child(
                text("Leave channel")
                    .font(TextStyle::new(TEXT_FONT, 700.0).lh(TEXT_LINE))
                    .color(t.danger),
            ),
        t.hover_pane,
        action,
    )
}

/// "Channel ID: C123" and a copy button.
fn channel_id(d: &DetailsView, t: &Theme) -> El {
    let id = d.conversation.clone();
    row()
        .key("details-channel-id")
        .w_full()
        .px(ROW_PAD_X)
        .gap(6.0)
        .center_y()
        .child(
            text(format!("Channel ID: {id}"))
                .font(TextStyle::new(SMALL_FONT, 400.0).lh(SMALL_LINE))
                .color(t.text_tertiary),
        )
        .child(clickable(
            row()
                .key("details-copy-id")
                .role("button")
                .label("Copy channel ID")
                .help("Copy channel ID")
                .size(24.0, 24.0)
                .radius(4.0)
                .center()
                .child(icon(&icons::COPY_14, 14.0).color(t.text_tertiary)),
            t.hover_pane,
            Some(move |s: &mut State, tx: &mut Tx| {
                s.copy_text(id.clone(), tx);
                s.command(Command::ShowToast {
                    text: "Channel ID copied".into(),
                });
            }),
        ))
}

/// The topic hint up to the channel name, which is bold.
const PREFIX: &str = "Let people know what ";

impl State {
    /// Edit topic (`purpose` false) or Edit description: a stacked form with the current text.
    pub(in crate::ui) fn ask_note(&mut self, purpose: bool, tx: &mut Tx) {
        let Some(d) = self.view.details.clone() else {
            return;
        };
        let (title, label, current, hint, bold) = if purpose {
            (
                "Edit description",
                "Description",
                d.description.clone(),
                "Let people know what this channel is for.".to_string(),
                None,
            )
        } else {
            (
                "Edit topic",
                "Topic",
                d.topic.clone(),
                format!(
                    "{PREFIX}{} is focused on right now (ex. a project milestone). Topics are always visible in the header.",
                    d.title
                ),
                Some(PREFIX.len()..PREFIX.len() + d.title.len()),
            )
        };
        let key = match purpose {
            true => FormKey::Description(d.conversation.clone()),
            false => FormKey::Topic(d.conversation.clone()),
        };
        let current = match self.take_refused(key) {
            Some(FormText::Text(typed)) => typed,
            _ => current,
        };
        let spec = form_modal::Spec {
            title: title.into(),
            label: label.into(),
            placeholder: format!("Add a {}", label.to_lowercase()),
            primary: "Save".into(),
            initial: current,
            hint: Some(hint),
            hint_bold: bold,
            max_chars: Some(NOTE_MAX),
            allow_empty: true,
            ..form_modal::Spec::default()
        };
        let conversation = d.conversation;
        let submit: form_modal::Submit = Arc::new(move |s, _, text, _| {
            let conversation = conversation.clone();
            s.command(if purpose {
                Command::SetPurpose {
                    conversation,
                    purpose: text,
                }
            } else {
                Command::SetTopic {
                    conversation,
                    topic: text,
                }
            });
            s.close_form();
        });
        self.open_form(spec, submit, tx);
    }

    /// "Rename this channel": `#` before the field, the name normalised as it is typed, Save
    /// Changes once it differs. Core checks it and shows its refusal under the field.
    pub(in crate::ui) fn ask_rename(&mut self, tx: &mut Tx) {
        let Some(d) = self.view.details.clone() else {
            return;
        };
        let spec = form_modal::Spec {
            title: "Rename this channel".into(),
            label: "Channel name".into(),
            placeholder: "e.g. marketing".into(),
            primary: "Save Changes".into(),
            initial: normalize_rename_name(&d.title),
            hint: Some(
                "Names must be lowercase, without spaces or periods, and can’t be longer than 80 characters."
                    .into(),
            ),
            live: Some(normalize_rename_name),
            hash: true,
            require_change: true,
            ..form_modal::Spec::default()
        };
        let (conversation, title) = (d.conversation, d.title);
        let submit: form_modal::Submit = Arc::new(move |s, _, name, _| {
            s.rename_wait = Some(title.clone());
            s.command(Command::Rename {
                conversation: conversation.clone(),
                name,
            });
        });
        self.open_form(spec, submit, tx);
    }
}
