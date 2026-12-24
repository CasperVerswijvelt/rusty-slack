//! The bar in place of a composer in a channel you are not in ([`slack_core::JoinBar`]), and
//! what that means for the focus. Same place, margins and width as the message box.

use super::{Pane, State, icons, modal, pane_info, theme::*};
use rune::{El, TextStyle, Tx, icon, row, text};
use slack_core::{Command, JoinBar, ViewState};

/// The key of `pane`'s "Join channel" button.
fn button_key(pane: Pane) -> String {
    format!("{}join-button", pane.prefix())
}

/// The card: "You are viewing #name" and the button. A long name is cut, the button stays whole.
pub(super) fn card(bar: &JoinBar, pane: Pane, t: &Theme) -> El {
    let style = |weight: f32| TextStyle::new(BODY_FONT, weight);
    let lock = bar
        .private
        .then(|| icon(&icons::LOCK_16, BODY_FONT).color(t.text_secondary));
    let name = match bar.private {
        true => bar.name.clone(),
        false => format!("#{}", bar.name),
    };
    let channel = bar.channel.clone();
    let join = (!bar.joining).then_some(move |s: &mut State, _: &mut Tx| {
        let channel = channel.clone();
        s.command(Command::JoinShown { channel });
    });
    let button = modal::button_opt(
        &button_key(pane),
        "Join channel",
        modal::Kind::Primary,
        modal::MEDIUM,
        t,
        join,
    )
    .label(bar.button_label.clone())
    .shrink_by(0.0);
    row()
        .key(format!("{}join-bar", pane.prefix()))
        .w_full()
        .px(COMPOSER_INSET)
        .py(COMPOSER_INSET)
        .gap(COMPOSER_INSET)
        .center()
        .radius(COMPOSER_RADIUS)
        .border(HAIRLINE, t.composer_border)
        .fill(t.composer_fill)
        .child(
            row()
                .shrink()
                .min_w(0.0)
                .gap(z(4.0))
                .center_y()
                .child(
                    text("You are viewing")
                        .font(style(400.0))
                        .color(t.text_body)
                        .shrink_by(0.0),
                )
                .child(
                    row()
                        .shrink()
                        .min_w(0.0)
                        .gap(z(2.0))
                        .center_y()
                        .children(lock)
                        .child(
                            text(name)
                                .font(style(700.0))
                                .color(t.text_strong)
                                .truncate()
                                .shrink()
                                .min_w(0.0),
                        ),
                ),
        )
        .child(button)
}

impl State {
    /// The bar that stands in for `pane`'s composer now.
    pub(super) fn join_bar(&self, pane: Pane) -> Option<&JoinBar> {
        match pane {
            Pane::Channel if self.new_msg.is_some() => None,
            Pane::Channel => self.view.join_bar.as_ref(),
            Pane::Thread => self.thread_shown()?.join_bar.as_ref(),
        }
    }

    /// A composer the bar stands in for has no focus: nothing typed or pressed reaches it.
    pub(super) fn unfocus_barred(&mut self) {
        for pane in [Pane::Channel, Pane::Thread] {
            if self.join_bar(pane).is_none() {
                continue;
            }
            let Some(id) = pane_info(&self.view, pane).map(|p| p.id) else {
                continue;
            };
            if let Some(edit) = self.composers.get_mut(&id) {
                edit.focused = false;
            }
        }
    }

    /// A bar of the open conversation or thread came or went since `before`: the swap animates.
    /// When one went, its box takes the focus if the button or nothing had it: no element and
    /// no message.
    pub(super) fn join_bar_changed(&mut self, before: &ViewState, tx: &mut Tx) -> bool {
        let same_channel = before.selected == self.view.selected;
        let root = |v: &ViewState| v.thread.as_ref().map(|t| t.root_ts.clone());
        let same_thread = root(before) == root(&self.view);
        let thread_bar = |v: &ViewState| v.thread.as_ref().is_some_and(|t| t.join_bar.is_some());
        let channel = (before.join_bar.is_some(), self.view.join_bar.is_some());
        let thread = (thread_bar(before), thread_bar(&self.view));
        let went = |pane: Pane| match pane {
            Pane::Channel => same_channel && channel == (true, false),
            Pane::Thread => same_thread && thread == (true, false),
        };
        let held = tx.focused().map(str::to_string);
        let to = [Pane::Thread, Pane::Channel]
            .into_iter()
            .filter(|p| went(*p))
            .find(|p| match &held {
                Some(k) => *k == button_key(*p),
                None => self.focused().is_none(),
            });
        if let Some(pane) = to {
            self.focus_composer(pane);
        }
        (same_channel && channel.0 != channel.1) || (same_thread && thread.0 != thread.1)
    }
}
