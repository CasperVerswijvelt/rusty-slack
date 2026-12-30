//! The bar in place of a composer in a channel you are not in, or an archived one
//! ([`slack_core::ComposerBar`]), and what that means for the focus. Same place, margins and
//! width as the message box.

use super::views::line_key;
use super::{Pane, Slot, State, details::Confirm, icons, modal, theme::*};
use rune::{El, TextStyle, Tx, col, el, icon, row, text};
use slack_core::{ArchivedBar, ChannelAdminCommand, Command, ComposerBar, JoinBar, ViewState};

/// The key of `pane`'s first button: "Join channel" or "Unarchive".
fn button_key(pane: Pane) -> String {
    format!("{}join-button", bar_prefix(pane))
}

/// Every unjoined card has a bar, so each has keys of its own.
fn bar_prefix(pane: Pane) -> String {
    match pane.slot {
        Slot::Card(id) => format!("{}{id}-", pane.prefix()),
        Slot::Channel | Slot::Thread => pane.prefix().to_string(),
    }
}

/// The channel of a bar with a button.
fn bar_channel(bar: &ComposerBar) -> Option<&str> {
    match bar {
        ComposerBar::Join(bar) => Some(&bar.channel),
        ComposerBar::Archived(bar) => Some(&bar.channel),
        ComposerBar::Pending => None,
    }
}

fn close_key(pane: Pane) -> String {
    format!("{}archived-close", bar_prefix(pane))
}

/// Its button's action runs: the button is disabled.
fn bar_busy(bar: Option<&ComposerBar>) -> bool {
    match bar {
        Some(ComposerBar::Join(bar)) => bar.joining,
        Some(ComposerBar::Archived(bar)) => bar.unarchiving,
        Some(ComposerBar::Pending) | None => false,
    }
}

/// The key of the bar's card, without the pane's prefix.
pub(super) fn card_key(bar: &ComposerBar) -> &'static str {
    match bar {
        ComposerBar::Join(_) => "join-bar",
        ComposerBar::Archived(_) => "archived-bar",
        ComposerBar::Pending => "pending-bar",
    }
}

/// Nothing to see: it mounts anew for each ask of this bar's focus ([`State::ask_bar`]).
fn mark(s: &State, bar: &ComposerBar, pane: Pane) -> Option<El> {
    let (at, channel) = s.conv_ui(pane).bar_ask.as_ref()?;
    let here = *at == pane && bar_channel(bar) == Some(channel.as_str());
    here.then(|| {
        el().key(format!(
            "{}bar-ask-{}",
            pane.prefix(),
            s.conv_ui(pane).bar_asks
        ))
        .on_mount(move |s: &mut State, tx: &mut Tx| s.bar_asked(pane, tx))
    })
}

pub(super) fn card(s: &State, bar: &ComposerBar, pane: Pane, t: &Theme) -> El {
    let key = format!("{}{}", pane.prefix(), card_key(bar));
    let mark = mark(s, bar, pane);
    match bar {
        ComposerBar::Join(bar) => {
            let line = said(viewing(&bar.name, bar.private, None, t), bar.a11y_label());
            let line = line.children(mark);
            frame(key, t).child(line).child(join_button(bar, pane, t))
        }
        ComposerBar::Archived(bar) => {
            let line = viewing(&bar.name, bar.private, Some(", an archived channel"), t);
            let line = said(line, bar.a11y_label()).children(mark);
            let buttons = row()
                .shrink_by(0.0)
                .gap(COMPOSER_INSET)
                .children(bar.can_unarchive.then(|| unarchive_button(bar, pane, t)))
                .child(close_button(bar, pane, t));
            // A narrow pane puts the buttons on a line of their own.
            frame(key, t).flex_wrap().child(line).child(buttons)
        }
        ComposerBar::Pending => unreachable!("drawn by `blank`"),
    }
}

/// The card while Slack has not named the channel: empty, as tall as the resting box, so that
/// the box comes without a jump. `below` is a reply box's checkbox row, for its height.
pub(super) fn blank(s: &State, pane: Pane, t: &Theme, below: Option<El>) -> El {
    let strip = if s.strip_shown() {
        COMPOSER_STRIP_H
    } else {
        0.0
    };
    let h = strip + 2.0 * COMPOSER_INPUT_PAD_Y + BODY_LINE_H + COMPOSER_BOTTOM_H;
    col()
        .key(format!("{}pending-bar", pane.prefix()))
        .w_full()
        .radius(COMPOSER_RADIUS)
        .border(HAIRLINE, t.composer_border)
        .fill(t.composer_fill)
        .child(el().w_full().h(h))
        .children(below.map(|row| row.opacity(0.0).inert()))
}

fn join_button(bar: &JoinBar, pane: Pane, t: &Theme) -> El {
    let channel = bar.channel.clone();
    let join = (!bar.joining).then_some(move |s: &mut State, _: &mut Tx| {
        let channel = channel.clone();
        s.command(Command::JoinShown { channel });
    });
    let key = button_key(pane);
    let kind = modal::Kind::Primary;
    modal::button_opt(&key, "Join channel", kind, modal::MEDIUM, t, join)
        .label(bar.button_label.clone())
        .shrink_by(0.0)
}

fn unarchive_button(bar: &ArchivedBar, pane: Pane, t: &Theme) -> El {
    let (channel, name) = (bar.channel.clone(), bar.name.clone());
    let go = (!bar.unarchiving).then_some(move |s: &mut State, tx: &mut Tx| {
        s.ask_alone(Confirm::Unarchive, &channel, &name, tx)
    });
    let key = button_key(pane);
    let kind = modal::Kind::Primary;
    modal::button_opt(&key, "Unarchive", kind, modal::MEDIUM, t, go)
        .label(bar.unarchive_label())
        .shrink_by(0.0)
}

fn close_button(bar: &ArchivedBar, pane: Pane, t: &Theme) -> El {
    let channel = bar.channel.clone();
    let go = Some(move |s: &mut State, _: &mut Tx| {
        let channel = channel.clone();
        s.command(Command::ChannelAdmin(ChannelAdminCommand::Close {
            channel,
        }));
    });
    let key = close_key(pane);
    let kind = modal::Kind::Outline;
    modal::button_opt(&key, "Close channel", kind, modal::MEDIUM, t, go)
        .label(bar.close_label())
        .shrink_by(0.0)
}

fn frame(key: String, t: &Theme) -> El {
    row()
        .key(key)
        .w_full()
        .px(COMPOSER_INSET)
        .py(COMPOSER_INSET)
        .gap(COMPOSER_INSET)
        .center()
        .radius(COMPOSER_RADIUS)
        .border(HAIRLINE, t.composer_border)
        .fill(t.composer_fill)
}

/// The bar's line, read as one sentence.
fn said(line: El, sentence: String) -> El {
    row()
        .shrink()
        .min_w(0.0)
        .role("note")
        .label(sentence)
        .child(line.a11y_hidden())
}

/// "You are viewing #name", then `after`. A long name is cut, the buttons stay whole.
fn viewing(name: &str, private: bool, after: Option<&str>, t: &Theme) -> El {
    let style = |weight: f32| TextStyle::new(BODY_FONT, weight);
    let plain = |words: &str| {
        text(words.to_string())
            .font(style(400.0))
            .color(t.text_body)
            .shrink_by(0.0)
    };
    let lock = private.then(|| icon(&icons::LOCK_16, BODY_FONT).color(t.text_secondary));
    let name = match private {
        true => name.to_string(),
        false => format!("#{name}"),
    };
    let name = row()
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
        );
    let named = row()
        .shrink()
        .min_w(0.0)
        .center_y()
        .child(name)
        .children(after.map(plain));
    let line = row()
        .shrink()
        .min_w(0.0)
        .gap(z(4.0))
        .center_y()
        .child(plain("You are viewing"))
        .child(named);
    // The longer line of an archived channel breaks before the name gets too short to read.
    match after {
        Some(_) => line.flex_wrap().justify_center(),
        None => line,
    }
}

impl State {
    /// A key that goes from a message of `pane` to its box. A bar in the box's place takes the
    /// keyboard on its first working button, and with none the message keeps it.
    pub(super) fn leave_for_box(&mut self, pane: Pane, tx: &mut Tx) {
        if pane.is_card() {
            return self.leave_card_row(pane, tx);
        }
        if self.composer_bar(pane).is_none() {
            return self.focus_composer(pane);
        }
        if let Some(button) = self.working_button(pane) {
            self.conv_ui_mut(pane).msg_focus = None;
            // A thread that covers the channel is still closing: its bar shows a frame later.
            tx.focus_when_shown(button, true);
        }
    }

    pub(super) fn working_button(&self, pane: Pane) -> Option<String> {
        match self.composer_bar(pane)? {
            ComposerBar::Join(bar) => (!bar.joining).then(|| button_key(pane)),
            ComposerBar::Archived(bar) => (!bar.unarchiving).then(|| match bar.can_unarchive {
                true => button_key(pane),
                false => close_key(pane),
            }),
            ComposerBar::Pending => None,
        }
    }

    /// The box was asked to take the focus and a bar stands in its place. Most who ask have no
    /// `Tx`, so the bar takes it up as it is drawn ([`mark`]). A covered bar is not asked: the
    /// ask would wait for it and take the focus much later.
    pub(super) fn ask_bar(&mut self, pane: Pane) {
        if pane.is_thread() || self.conversation_drawn() {
            self.ask_uncovering_bar(pane);
        }
    }

    /// Also for a bar still under what is closing now, a thread or the search results: core's
    /// answer to the close draws it. Not under a pane view or the files tab, which stay.
    pub(super) fn ask_uncovering_bar(&mut self, pane: Pane) {
        if !pane.is_thread() && (self.view_shown() || self.files_tab(pane)) {
            return;
        }
        if let Some(channel) = self.composer_bar(pane).and_then(bar_channel) {
            let ask = Some((pane, channel.to_string()));
            let ui = self.conv_ui_mut(pane);
            ui.bar_ask = ask;
            ui.bar_asks += 1;
        }
    }

    fn bar_asked(&mut self, pane: Pane, tx: &mut Tx) {
        let ask = &mut self.conv_ui_mut(pane).bar_ask;
        let asked = ask.take_if(|(p, _)| *p == pane).is_some();
        if asked
            && !self.overlay_open()
            && let Some(button) = self.working_button(pane)
        {
            tx.focus_when_shown(button, tx.focus_visible());
        }
    }

    /// The bar that stands in for `pane`'s composer now.
    pub(super) fn composer_bar(&self, pane: Pane) -> Option<&ComposerBar> {
        match pane.slot {
            Slot::Channel if self.new_msg.is_some() => None,
            Slot::Channel => self.conv(pane).composer_bar.as_ref(),
            Slot::Thread => self.thread_shown(pane)?.composer_bar.as_ref(),
            Slot::Card(id) => self
                .card_item(&self.win_ui(pane.win).view, id)?
                .composer_bar
                .as_ref(),
        }
    }

    /// A composer the bar stands in for has no focus: nothing typed or pressed reaches it.
    pub(super) fn unfocus_barred(&mut self) {
        for pane in self.panes() {
            if self.composer_bar(pane).is_none() {
                continue;
            }
            let Some(id) = self.pane_info(pane).map(|p| p.id) else {
                continue;
            };
            if let Some(edit) = self.composers.get_mut(&id) {
                edit.focused = false;
            }
        }
    }

    /// A bar of the open conversation or thread came or went since `before`: the swap animates.
    /// When one went, its box takes the focus if the button or nothing had it: no element and
    /// no message. A focused button that starts its wait lets go of the focus first: disabled,
    /// it would hand it to a neighbour (an author's name). A wait that ends with its bar still
    /// there gives the button the focus back, unless something else took it since.
    pub(super) fn composer_bar_changed(&mut self, before: &ViewState, tx: &mut Tx) -> bool {
        // An ask ends with its bar: another channel, or a join.
        let ask = self.open.bar_ask.take();
        self.open.bar_ask =
            ask.filter(|(p, c)| self.composer_bar(*p).and_then(bar_channel) == Some(c.as_str()));
        let same_channel = before.selected == self.view.selected;
        let root = |v: &ViewState| v.thread.as_ref().map(|t| t.root_ts.clone());
        let same_thread = root(before) == root(&self.view);
        let in_channel = |v: &ViewState| v.composer_bar.as_ref().map(card_key);
        let in_thread = |v: &ViewState| v.thread.as_ref()?.composer_bar.as_ref().map(card_key);
        let channel = (in_channel(before), in_channel(&self.view));
        let thread = (in_thread(before), in_thread(&self.view));
        // The channel's, the thread pane's and every card's.
        let cards = 0..self.cards.borrow().len() as u32;
        let cards = cards.map(|id| self.pane(Slot::Card(id)));
        let bars: Vec<Pane> = self.panes().into_iter().chain(cards).collect();
        let bar_of = |v: &ViewState, pane: Pane| match pane.slot {
            Slot::Channel => v.composer_bar.clone(),
            Slot::Thread => v.thread.as_ref().and_then(|t| t.composer_bar.clone()),
            Slot::Card(id) => self.card_item(v, id).and_then(|i| i.composer_bar.clone()),
        };
        // A card that is still listed and takes replies now: its line stands where the bar was.
        let joined: Vec<Pane> = bars
            .iter()
            .copied()
            .filter(|p| p.is_card() && bar_of(before, *p).as_ref().is_some_and(|b| b != &ComposerBar::Pending))
            .filter(|p| matches!(p.slot, Slot::Card(id) if self.card_item(&self.view, id).is_some_and(|i| i.can_reply)))
            .collect();
        let was_waiting = self.open.bar_wait.as_ref().map(|(p, _)| *p);
        let went = |pane: Pane| match pane.slot {
            Slot::Channel => same_channel && matches!(channel, (Some(_), None)),
            Slot::Thread => same_thread && matches!(thread, (Some(_), None)),
            Slot::Card(_) => joined.contains(&pane),
        };
        let mut held = tx.focused().map(str::to_string);
        let started =
            |p: Pane| !bar_busy(bar_of(before, p).as_ref()) && bar_busy(self.composer_bar(p));
        let waits = bars
            .iter()
            .copied()
            .rev()
            .find(|p| started(*p) && held.as_deref() == Some(button_key(*p).as_str()));
        if let Some(pane) = waits {
            self.open.bar_wait = self
                .composer_bar(pane)
                .and_then(bar_channel)
                .map(|c| (pane, c.to_string()));
            tx.blur();
            held = None;
        }
        if let Some((pane, channel)) = self.open.bar_wait.clone() {
            let bar = self.composer_bar(pane);
            let bar = bar.filter(|b| bar_channel(b) == Some(channel.as_str()));
            if !bar_busy(bar) {
                let failed = bar.is_some();
                self.open.bar_wait = None;
                if failed && held.is_none() && self.focused(self.pane(Slot::Channel)).is_none() {
                    tx.focus(button_key(pane), true);
                }
            }
        }
        let to = bars
            .iter()
            .copied()
            .rev()
            .filter(|p| went(*p))
            .find(|p| match &held {
                // Without "Unarchive", "Close channel" has the focus when someone else unarchives.
                Some(k) => *k == button_key(*p) || *k == close_key(*p),
                // Of the many cards, only the one you joined from.
                None if p.is_card() => was_waiting == Some(*p),
                None => self.focused(self.pane(Slot::Channel)).is_none(),
            });
        match to {
            Some(pane) if pane.is_card() => {
                if let Some((channel, root)) = self.card_thread(pane) {
                    tx.focus_when_shown(line_key(&channel, &root), tx.focus_visible());
                }
            }
            Some(pane) => self.focus_composer(pane),
            None => {}
        }
        // "Close channel" goes with its bar when a Join bar takes the place: its button next.
        let replaced = |(a, b): (Option<&str>, Option<&str>)| {
            a == Some("archived-bar") && b == Some("join-bar")
        };
        let to_join = self.panes().into_iter().rev().find(|p| {
            let here = match p.slot {
                Slot::Channel => same_channel && replaced(channel),
                Slot::Thread => same_thread && replaced(thread),
                Slot::Card(_) => false,
            };
            here && held.as_deref() == Some(close_key(*p).as_str())
        });
        if let Some(button) = to_join.and_then(|p| self.working_button(p)) {
            tx.focus_when_shown(button, tx.focus_visible());
        }
        // The neutral card gives way at once: opening a channel is instant.
        let swapped = |(a, b): (Option<&str>, Option<&str>)| {
            a != b && a != Some("pending-bar") && b != Some("pending-bar")
        };
        (same_channel && swapped(channel)) || (same_thread && swapped(thread))
    }
}
