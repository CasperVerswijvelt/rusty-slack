//! The user group dialog a group mention opens: name, handle, description and members. Core
//! owns what is open (`ViewState.group`).

use super::{State, details::person_row, empty, icons, modal, switcher::fade_through, theme::*};
use rune::{El, TextStyle, Tx, col, row, spacer, text};
use slack_core::{Command, GroupView, Loadable};

const LIST_H: f32 = 360.0;

impl State {
    pub(super) fn open_group(&mut self, id: String, tx: &mut Tx) {
        if !self.in_main() {
            return self.hand_to_main(move |s, tx| s.open_group(id, tx));
        }
        self.dialog_opens();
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
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong)
                .wrap_anywhere()
                .min_w(0.0)
                // It opens while loading: here, not on the X, where Enter would close it.
                .key("group-title")
                .focusable(true)
                .tab_index(-1)
                .autofocus()
                .no_focus_ring(),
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
            head = head.child(modal::body_line(words, t.text_secondary));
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

fn body(s: &State, g: &GroupView, t: &Theme) -> El {
    if g.gone {
        return modal::body_line(
            "This user group doesn't exist or was deleted.",
            t.text_secondary,
        );
    }
    let rows = match &g.members {
        Loadable::Loading => return modal::body_line("Loading members\u{2026}", t.text_secondary),
        Loadable::Failed(e) => {
            return failed(g, e, t);
        }
        Loadable::Ready(rows) => rows,
    };
    let mut out = col()
        .key("group-list")
        .w_full()
        .max_h(z(LIST_H))
        .scroll(rune::ScrollSpec::default())
        .children(rows.iter().map(|m| person_row(s, m, t, State::open_person)));
    if let Some(error) = &g.error {
        out = out.child(failed(g, error, t));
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
fn failed(g: &GroupView, error: &str, t: &Theme) -> El {
    let id = g.id.clone();
    let again = move |s: &mut State| s.command(Command::OpenGroup { id: id.clone() });
    empty::failed("group-error", "group-retry", error, false, Some(again), t).py(8.0)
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
