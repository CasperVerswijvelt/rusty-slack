//! "Clean up your channel list": the channels you have not read or opened for a while, with
//! check boxes, then "Leave channels" or "Mute channels" after a confirm. What is listed, what a
//! row says and what a confirm sends are `slack_core::CleanupData`'s.

use super::details::LEAVE_BODY;
use super::edit_flow::Return;
use super::{
    State, empty, icons,
    menu::{Anchor, Item, Menu},
    modal::{self, Kind},
    pick_dialog::{self, PickDialog, ROW_INSET},
    switcher::fade_through,
    theme::*,
};
use rune::{El, ScrollSpec, TextStyle, Tx, col, el, icon, row, spacer, text};
use rune_kit::Placement;
use slack_core::{
    CleanupAction, CleanupAge, CleanupCommand, CleanupConfirm, CleanupData, CleanupPicks,
    CleanupProgress, CleanupRow, Command, selected_label,
};
use std::borrow::Cow;
use std::rc::Rc;

const AGE_KEY: &str = "cleanup-age";
const LIST_KEY: &str = "cleanup-list";
const LEAVE_KEY: &str = "cleanup-leave";
const MUTE_KEY: &str = "cleanup-mute";
const OK_KEY: &str = "cleanup-ok";
const ROW_H: f32 = 56.0;
const FONT: f32 = 15.0;
const META_FONT: f32 = 12.5;

const WHY: &str = "Slack does not tell when you last viewed a channel, so this goes by the newest message you read and the visits this app remembers.";
const UNKNOWN: &str = "Slack gives no read date for these";

/// The open dialog.
pub(super) struct Cleanup {
    age: CleanupAge,
    picks: CleanupPicks,
    /// The confirm over it, with the button that asked.
    asking: Option<(CleanupConfirm, &'static str)>,
    /// The field that had the focus: it gets it back on close.
    from: Return,
}

impl State {
    /// "Clean up channels": opens the dialog with nothing picked.
    pub(super) fn open_cleanup(&mut self, tx: &mut Tx) {
        let Some(from) = self.begin_modal() else {
            return;
        };
        self.cleanup = Some(Cleanup {
            age: CleanupAge::default(),
            picks: CleanupPicks::default(),
            asking: None,
            from,
        });
        self.command(Command::Cleanup(CleanupCommand::Open));
        tx.focus(AGE_KEY, true);
    }

    fn close_cleanup(&mut self) {
        if let Some(c) = self.cleanup.take() {
            self.command(Command::Cleanup(CleanupCommand::Close));
            self.restore_focus(c.from);
        }
    }

    /// The workspace is left: its dialog goes, and what it was still sending stops. How far
    /// that got is answered, for the workspace switched to to say.
    pub(super) fn drop_cleanup(&mut self) -> Option<CleanupProgress> {
        if self.cleanup.take().is_some() {
            self.command(Command::Cleanup(CleanupCommand::Close));
        }
        let run = self.view.cleanup_run;
        if run.is_some() {
            self.command(Command::Cleanup(CleanupCommand::Stop));
        }
        run
    }

    /// The open workspace's data, once it is there.
    fn cleanup_data(&self) -> Option<&CleanupData> {
        let data = self.view.cleanup.as_deref();
        data.filter(|d| d.team == self.view.team_id)
    }

    fn cleanup_rows(&self) -> Vec<CleanupRow> {
        match (&self.cleanup, self.cleanup_data()) {
            (Some(c), Some(data)) => data.rows(c.age),
            _ => Vec::new(),
        }
    }

    fn cleanup_age(&mut self, age: CleanupAge) {
        if let Some(c) = &mut self.cleanup {
            c.age = age;
        }
        let rows = self.cleanup_rows();
        if let Some(c) = &mut self.cleanup {
            c.picks.keep_listed(&rows);
        }
    }

    fn cleanup_toggle(&mut self, id: &str, tx: &mut Tx) {
        let rows = self.cleanup_rows();
        if let Some(c) = &mut self.cleanup {
            c.picks.toggle(id);
            let said = selected_label(c.picks.count(&rows));
            self.say_words(said, tx);
        }
    }

    fn open_cleanup_age_menu(&mut self) {
        let Some(c) = &self.cleanup else {
            return;
        };
        let items = CleanupAge::ALL
            .iter()
            .enumerate()
            .map(|(i, &age)| {
                Item::new(format!("cleanup-age-{i}"), age.label())
                    .checked(age == c.age)
                    .on(move |s, _| s.cleanup_age(age))
            })
            .collect();
        let anchor = Anchor::Element {
            key: AGE_KEY.into(),
            placement: Placement::BottomStart,
            gap: 4.0,
        };
        self.open_menu(Menu::new("cleanup-age-menu", anchor, items));
    }

    /// The confirm for `action`, when it has something to do.
    fn cleanup_confirm(&self, action: CleanupAction) -> Option<CleanupConfirm> {
        let picks = &self.cleanup.as_ref()?.picks;
        let data = self.cleanup_data()?;
        data.confirm(&self.cleanup_rows(), picks, action)
    }

    fn ask_cleanup(&mut self, action: CleanupAction, from: &'static str, tx: &mut Tx) {
        let asked = self.cleanup_confirm(action);
        if let (Some(c), Some(asked)) = (&mut self.cleanup, asked) {
            c.asking = Some((asked, from));
            tx.focus(OK_KEY, true);
        }
    }

    /// Back to the dialog, the picks kept.
    fn cancel_cleanup_confirm(&mut self, tx: &mut Tx) {
        if let Some((_, from)) = self.cleanup.as_mut().and_then(|c| c.asking.take()) {
            tx.focus(from, true);
        }
    }

    fn cleanup_confirmed(&mut self) {
        let asked = self.cleanup.as_mut().and_then(|c| c.asking.take());
        if let Some((asked, _)) = asked {
            self.command(asked.command);
            self.close_cleanup();
        }
    }
}

/// The dialog and its confirm, while open.
pub(super) fn view(s: &State, t: &Theme, window_h: f32) -> Vec<El> {
    let Some(c) = &s.cleanup else {
        return Vec::new();
    };
    let rows = s.cleanup_rows();
    let count = c.picks.count(&rows);
    let why = text(WHY)
        .font(TextStyle::new(META_FONT, 400.0))
        .color(t.text_secondary)
        .wrap()
        .w_full()
        .min_w(0.0);
    let age = row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .center_y()
        .child(
            text("No read or visit remembered in")
                .font(TextStyle::new(FONT, 400.0))
                .color(t.text_body)
                .truncate()
                .min_w(0.0),
        )
        .child(modal::button(
            AGE_KEY,
            &format!("{} \u{25be}", c.age.label()),
            Kind::Outline,
            modal::MEDIUM,
            t,
            |s: &mut State, _: &mut Tx| s.open_cleanup_age_menu(),
        ));

    let (list_id, list) = match s.cleanup_data() {
        None => ("loading", note("Loading channels\u{2026}", t)),
        Some(_) if rows.is_empty() => ("empty", note("No channels to clean up", t)),
        Some(_) => ("rows", listed(rows, t)),
    };
    let list = col()
        .key(LIST_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            fade_through(
                list_id,
                col().w_full().px(MODAL_PAD_X - ROW_INSET).child(list),
            )
            .w_full(),
        );

    let button = |key: &'static str, label: &str, kind, action: CleanupAction| {
        let live = s.view.cleanup_run.is_none() && s.cleanup_confirm(action).is_some();
        modal::button_opt(
            key,
            label,
            kind,
            modal::MEDIUM,
            t,
            live.then_some(move |s: &mut State, tx: &mut Tx| s.ask_cleanup(action, key, tx)),
        )
    };
    let footer = row()
        .w_full()
        .px(MODAL_PAD_X)
        .py(z(12.0))
        .gap(MODAL_BUTTON_GAP)
        .center_y()
        .child(
            text(
                s.view
                    .cleanup_run
                    .map_or_else(|| selected_label(count), |run| run.line()),
            )
            .key("cleanup-count")
            .font(TextStyle::new(META_FONT, 400.0))
            .color(t.text_secondary)
            .wrap()
            .min_w(0.0),
        )
        .child(spacer())
        .child(button(
            LEAVE_KEY,
            "Leave channels",
            Kind::Outline,
            CleanupAction::Leave,
        ))
        .child(button(
            MUTE_KEY,
            "Mute channels",
            Kind::Primary,
            CleanupAction::Mute,
        ));
    let dialog = PickDialog {
        key: "cleanup",
        scrim_key: "cleanup-scrim",
        close_key: "cleanup-close",
        title: "Clean up your channel list",
        head: vec![why, age],
        list,
        footer,
    };
    let mut layers = vec![pick_dialog::frame(
        dialog,
        t,
        window_h,
        State::close_cleanup,
    )];
    layers.extend(c.asking.as_ref().map(|(asked, _)| confirm(asked, t)));
    layers
}

fn confirm(c: &CleanupConfirm, t: &Theme) -> El {
    let line = |words: &str| modal::body_line(words, t.text_strong);
    let body = col()
        .w_full()
        .gap(10.0)
        .child(line(&c.names))
        .children(c.private.as_deref().map(line))
        .children(c.private.as_ref().map(|_| line(LEAVE_BODY)));
    modal::dialog_cancel_tx(
        modal::Dialog {
            prefix: "cleanup",
            title: c.title.clone(),
            body,
            ok_key: OK_KEY,
            ok_label: c.ok.clone(),
            cancel_label: "Cancel".into(),
            ok_kind: match c.private {
                Some(_) => Kind::Danger,
                None => Kind::Primary,
            },
        },
        t,
        State::cancel_cleanup_confirm,
        |s: &mut State, _: &mut Tx| s.cleanup_confirmed(),
    )
    .on_mount(|_: &mut State, tx: &mut Tx| tx.focus(OK_KEY, true))
}

/// The rows, with a heading before those without a read date: `None` is the heading.
fn listed(rows: Vec<CleanupRow>, t: &Theme) -> El {
    let t = *t;
    let mut items: Vec<Option<CleanupRow>> = rows.into_iter().map(Some).collect();
    if let Some(at) = items
        .iter()
        .position(|r| r.as_ref().is_some_and(|r| r.unknown))
    {
        items.insert(at, None);
    }
    let items: Rc<[Option<CleanupRow>]> = items.into();
    let keys = items.clone();
    pick_dialog::rows(
        "cleanup-rows",
        items.len(),
        ROW_H,
        move |_: &State, i| match keys.get(i) {
            Some(Some(r)) => Cow::Owned(format!("cleanup-row-{}", r.id)),
            _ => Cow::Borrowed("cleanup-unknown"),
        },
        move |s: &State, i| match items.get(i) {
            Some(Some(r)) => line(s, r, &t),
            Some(None) => heading(&t),
            None => el(),
        },
    )
}

fn heading(t: &Theme) -> El {
    row()
        .key("cleanup-unknown")
        .w_full()
        .h(ROW_H)
        .px(ROW_INSET)
        .center_y()
        .child(
            text(UNKNOWN)
                .role("heading")
                .font(TextStyle::new(META_FONT, 700.0))
                .color(t.text_secondary)
                .wrap()
                .min_w(0.0),
        )
}

fn line(s: &State, r: &CleanupRow, t: &Theme) -> El {
    let on = s.cleanup.as_ref().is_some_and(|c| c.picks.contains(&r.id));
    let glyph = match r.private {
        true => icon(&icons::LOCK_14, 14.0).color(t.text_secondary),
        false => text("#")
            .font(TextStyle::new(FONT, 400.0))
            .color(t.text_secondary),
    };
    let body = col()
        .grow(1.0)
        .min_w(0.0)
        .a11y_hidden()
        .child(
            text(r.name.clone())
                .font(TextStyle::new(FONT, 400.0))
                .color(t.text_strong)
                .truncate()
                .w_full(),
        )
        .child(
            text(r.detail.clone())
                .font(TextStyle::new(META_FONT, 400.0))
                .color(t.text_tertiary)
                .wrap()
                .w_full(),
        );
    let private = if r.private { ", private" } else { "" };
    let id = r.id.clone();
    pick_dialog::check_row(
        format!("cleanup-row-{}", r.id),
        format!("{}{private}, {}", r.name, r.detail),
        on,
        ROW_H,
        (glyph, vec![body]),
        t,
        move |s: &mut State, tx: &mut Tx| s.cleanup_toggle(&id, tx),
    )
}

fn note(words: &'static str, t: &Theme) -> El {
    empty::block("cleanup-empty")
        .grow(0.0)
        .h(ROW_H * 3.0)
        .child(empty::line(
            words,
            TextStyle::new(FONT, 400.0),
            t.text_tertiary,
        ))
}
