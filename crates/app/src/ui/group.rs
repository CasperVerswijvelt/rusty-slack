//! The user group dialog a group mention opens: name, handle, description and members. Core
//! owns what is open (`ViewState.group`).

use super::{
    State, clickable::clickable, details::member_row, icons, modal, switcher::fade_through,
    theme::*,
};
use rune::{El, TextStyle, Tx, col, row, spacer, text};
use slack_core::{Command, GroupView, Loadable};

const LIST_H: f32 = 360.0;

impl State {
    pub(super) fn open_group(&mut self, id: String, tx: &mut Tx) {
        self.list_opened = tx.clock();
        self.command(Command::OpenGroup { id });
    }

    fn close_group(&mut self) {
        self.command(Command::CloseGroup);
    }

    /// A click on a person in a dialog.
    pub(super) fn open_person(&mut self, user_id: &str, tx: &mut Tx) {
        self.close_group();
        self.open_full_profile(user_id, tx);
    }

    /// What the dialog's body shows: another id fades through.
    pub(super) fn group_list_id(&self) -> Option<&'static str> {
        self.view.group.as_ref().map(body_id)
    }
}

fn body_id(g: &GroupView) -> &'static str {
    match &g.members {
        _ if g.gone => "group-gone",
        Loadable::Loading => "group-loading",
        Loadable::Failed(_) => "group-failed",
        Loadable::Ready(_) => "group-members",
    }
}

/// The dialog and its scrim, while core has a group open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let g = s.view.group.as_ref()?;
    let name = match g.name.as_str() {
        "" => "User group",
        name => name,
    };
    let title = row()
        .w_full()
        .gap(8.0)
        .child(
            text(name.to_string())
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong)
                .wrap_anywhere()
                .min_w(0.0),
        )
        .child(spacer())
        .child(modal::glyph_button(
            "group-close",
            "Close",
            &icons::CLOSE,
            t,
            State::close_group,
        ));
    let mut head = col().w_full().gap(4.0);
    for words in [&g.line, &g.description] {
        if !words.is_empty() {
            head = head.child(line(words, t.text_secondary));
        }
    }
    Some(modal::scrim(
        modal::Frame {
            key: "group-dialog".into(),
            scrim_key: "group-dialog-scrim".into(),
            role: "dialog",
            label: name.to_string(),
            w: MODAL_W,
            gap: z(8.0),
            shadow: true,
        },
        t,
        [title, head, fade_through(body_id(g), body(s, g, t))],
        State::close_group,
    ))
}

fn line(words: &str, color: rune::Color) -> El {
    text(words.to_string())
        .font(TextStyle::new(MODAL_BODY_FONT, 400.0).lh(MODAL_BODY_LINE_H))
        .color(color)
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn body(s: &State, g: &GroupView, t: &Theme) -> El {
    if g.gone {
        return line(
            "This user group doesn't exist or was deleted.",
            t.text_secondary,
        );
    }
    let rows = match &g.members {
        Loadable::Loading => return line("Loading members\u{2026}", t.text_secondary),
        Loadable::Failed(e) => return col().w_full().child(line(e, t.danger)).child(retry(g, t)),
        Loadable::Ready(rows) => rows,
    };
    let mut out = col()
        .key("group-list")
        .w_full()
        .max_h(z(LIST_H))
        .scroll(rune::ScrollSpec::default())
        .children(rows.iter().map(|m| {
            let user = m.user.clone();
            clickable(
                member_row(s, m, t).role("button").label(m.name.clone()),
                t.hover_pane,
                Some(move |s: &mut State, tx: &mut Tx| s.open_person(&user, tx)),
            )
        }));
    if let Some(error) = &g.error {
        out = out.child(line(error, t.danger)).child(retry(g, t));
    }
    if g.more > 0 {
        out = out.child(button(
            "group-more",
            &format!("Show more ({})", g.more),
            t,
            |s: &mut State| s.command(Command::MoreGroupMembers),
        ));
    }
    out
}

/// Asks again: opening the group reads its list.
fn retry(g: &GroupView, t: &Theme) -> El {
    let id = g.id.clone();
    button("group-retry", "Try again", t, move |s: &mut State| {
        s.command(Command::OpenGroup { id: id.clone() })
    })
}

fn button(key: &str, label: &str, t: &Theme, action: impl Fn(&mut State) + 'static) -> El {
    row().w_full().py(8.0).child(modal::button(
        key,
        label,
        modal::Kind::Outline,
        modal::MEDIUM,
        t,
        move |s: &mut State, _| action(s),
    ))
}
