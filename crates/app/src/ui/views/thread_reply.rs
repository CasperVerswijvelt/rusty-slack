//! The reply line of a card of the Threads view, and the box it turns into: the thread's own
//! composer, one at a time. Its text and files are those of the thread pane's box, so when the
//! pane or a conversation window shows the thread, only that one has a box.

use super::THREADS_SCOPE;
use super::thread_cards::{card_key, item_key};
use crate::ui::{
    Pane, Slot, State, WinId, clickable::clickable, composer, join_bar, pending_files,
    richtext_edit::edit_from_doc, switcher, theme::*,
};
use rune::{El, TextStyle, Tx, col, row, text};
use slack_core::{
    Command, ComposerBar, Doc, ThreadItem, ThreadsCommand, ViewKind, ViewState, composer_key,
};

pub(in crate::ui) fn line_key(channel: &str, root: &str) -> String {
    format!("card-reply-line-{channel}-{root}")
}

pub(super) fn area_key(channel: &str, root: &str) -> String {
    format!("card-reply-{channel}-{root}")
}

impl State {
    /// The thread (channel, root) of card `pane`.
    pub(in crate::ui) fn card_thread(&self, pane: Pane) -> Option<(String, String)> {
        let p = self.pane_info(pane)?;
        Some((p.channel.to_string(), p.thread_ts?.to_string()))
    }

    /// The pane of the card with the reply box, in the window of `pane`.
    pub(in crate::ui) fn boxed_card(&self, pane: Pane) -> Option<Pane> {
        let (channel, root) = self.conv_ui(pane).card_box.as_ref()?;
        Some(self.card_pane(channel, root))
    }

    /// Whether `pane` is the card with the reply box.
    pub(in crate::ui) fn has_box(&self, pane: Pane) -> bool {
        pane.is_card() && self.boxed_card(pane) == Some(pane)
    }

    /// The focus is in the box of a card: its field or one of its controls.
    pub(in crate::ui) fn in_card_box(&self) -> Option<Pane> {
        let pane = self.boxed_card(self.pane(Slot::Channel))?;
        let typing = self.composer_of(pane).is_some_and(|c| c.focused);
        let within = self.conv_ui(pane).composer_within == Some(pane);
        (typing || within).then_some(pane)
    }

    /// The thread pane, if it shows the thread of card `pane`.
    fn pane_showing(&self, channel: &str, root: &str) -> Option<Pane> {
        let t = self.view.thread.as_ref()?;
        (t.channel == channel && t.root_ts == root).then(|| self.pane(Slot::Thread))
    }

    /// The extra window that shows the thread.
    fn window_showing(&self, channel: &str, root: &str) -> Option<WinId> {
        let shown = self.view.extra.get(channel)?.thread.as_ref()?;
        if shown.root_ts != root {
            return None;
        }
        let mut all = self.others.iter();
        let own = all.find(|w| w.channel.as_deref() == Some(channel) && w.native.is_open());
        own.map(|w| w.id)
    }

    /// "Reply...", "Reply in thread" and the key for it, of card `pane`: its box opens and takes
    /// the focus. A thread the pane or a window shows is answered there.
    pub(in crate::ui) fn open_card_box(&mut self, pane: Pane, tx: &mut Tx) {
        let Some((channel, root)) = self.card_thread(pane) else {
            return;
        };
        if let Some(thread) = self.pane_showing(&channel, &root) {
            return self.focus_composer(thread);
        }
        if let Some(id) = self.window_showing(&channel, &root) {
            tx.focus_window(id.key());
            return self.in_turn_of(id, |s| s.focus_composer(s.pane(Slot::Thread)));
        }
        let item = self.view.view.as_ref().and_then(|d| d.threads());
        let can = item.is_some_and(|l| {
            let mut items = l.items.iter();
            items.any(|i| i.channel == channel && i.thread_ts == root && i.can_reply)
        });
        if !can {
            // A bar stands where the box would: into sight, and onto its button.
            self.reveal_card_box(pane, tx);
            if let Some(button) = self.working_button(pane) {
                self.conv_ui_mut(pane).msg_focus = None;
                tx.focus_when_shown(button, true);
            }
            return;
        }
        self.conv_ui_mut(pane).msg_focus = None;
        if !self.has_box(pane) {
            self.close_card_box(pane);
            let ui = self.conv_ui_mut(pane);
            ui.card_box = Some((channel.clone(), root.clone()));
            ui.card_broadcast = false;
            self.command(Command::Threads(ThreadsCommand::BoxOpened {
                channel: channel.clone(),
                thread_ts: root.clone(),
            }));
        }
        self.focus_composer(pane);
        self.check_members(&composer_key(&channel, Some(&root)));
        self.reveal_card_box(pane, tx);
    }

    /// Brings the box of card `pane`, or what stands for it, into sight. With a card's room
    /// below, it opens where the line was. Else the list glides it to the middle as it grows:
    /// an instant reveal would jump by the height it does not have yet.
    pub(in crate::ui) fn reveal_card_box(&self, pane: Pane, tx: &mut Tx) {
        let Some((channel, root)) = self.card_thread(pane) else {
            return;
        };
        let row = item_key(&channel, &root);
        let area = format!("{row}/{}", area_key(&channel, &root));
        let list = self.view.view.as_ref().and_then(|d| d.threads());
        let at = list.and_then(|l| {
            let mut items = l.items.iter();
            items.position(|i| i.channel == channel && i.thread_ts == root)
        });
        let below = at.and_then(|n| list?.items.get(n + 2));
        let shown = &self.conv_ui(pane).shown_cards;
        if below.is_some_and(|i| shown.contains(&item_key(&i.channel, &i.thread_ts))) {
            tx.keep_on_screen(area);
        } else {
            tx.scroll_center_in(THREADS_SCOPE, area);
        }
    }

    /// Closes the card box of the window of `pane`. The text is kept.
    pub(in crate::ui) fn close_card_box(&mut self, pane: Pane) {
        let Some((channel, root)) = self.conv_ui_mut(pane).card_box.take() else {
            return;
        };
        // The thread pane's box has the same text and may have the focus by now.
        if self.pane_showing(&channel, &root).is_none()
            && let Some(e) = self.composers.get_mut(&composer_key(&channel, Some(&root)))
        {
            e.focused = false;
        }
        let ui = self.conv_ui_mut(pane);
        ui.composer_within = None;
        self.ac.remove(&composer_key(&channel, Some(&root)));
        self.command(Command::Threads(ThreadsCommand::BoxClosed {
            channel,
            thread_ts: root,
        }));
    }

    /// Esc in the box of card `pane`: the line is back and has the focus.
    pub(in crate::ui) fn leave_card_box(&mut self, pane: Pane, tx: &mut Tx) {
        let Some((channel, root)) = self.card_thread(pane) else {
            return;
        };
        self.close_card_box(pane);
        tx.focus(line_key(&channel, &root), true);
    }

    /// A published view: the box goes when its card, its thread's right to reply or the view
    /// does, and when the thread pane or a window takes the thread.
    pub(in crate::ui) fn card_box_view_taken(&mut self, next: &ViewState) {
        let Some((channel, root)) = self.open.card_box.clone() else {
            return;
        };
        let items = next.view.as_ref().filter(|d| d.kind == ViewKind::Threads);
        let held = items.and_then(|d| d.threads()).is_some_and(|l| {
            let mut items = l.items.iter();
            items.any(|i| i.channel == channel && i.thread_ts == root && i.can_reply)
        });
        let in_pane = next
            .thread
            .as_ref()
            .is_some_and(|t| t.channel == channel && t.root_ts == root);
        let beside = next.extra.get(&channel).and_then(|c| c.thread.as_ref());
        let in_window = beside.is_some_and(|t| t.root_ts == root);
        if !held || in_pane || in_window || next.search.is_some() {
            let pane = self.card_pane(&channel, &root);
            if in_pane {
                // The pane's box takes over, with the focus it gets as it opens.
                self.open.card_box = None;
                self.open.composer_within = None;
                self.command(Command::Threads(ThreadsCommand::BoxClosed {
                    channel,
                    thread_ts: root,
                }));
            } else {
                // With the focus in it, that goes on ([`State::card_box_gone`]).
                if self.in_card_box() == Some(pane) {
                    let after = self.card_after(&channel, &root, next);
                    self.open.box_lost = Some((pane, after));
                }
                self.close_card_box(pane);
            }
        }
    }

    /// The key of the first card below that of thread `root` which `next` still lists.
    fn card_after(&self, channel: &str, root: &str, next: &ViewState) -> Option<String> {
        let list = |v: &'_ ViewState| v.view.as_ref()?.threads().map(|l| l.items.clone());
        let (old, new) = (list(&self.view)?, list(next)?);
        let same = |i: &ThreadItem, c: &str, r: &str| i.channel == c && i.thread_ts == r;
        let mut below = old.iter().skip_while(|i| !same(i, channel, root)).skip(1);
        let found = below.find(|i| new.iter().any(|n| same(n, &i.channel, &i.thread_ts)));
        found.map(|i| card_key(&i.channel, &i.thread_ts))
    }

    /// An update took the box that had the focus: to the button of the bar in its place, else
    /// to the card. A card that left the list hands on to the one after it, else to the list's
    /// first control.
    pub(in crate::ui) fn card_box_gone(&mut self, tx: &mut Tx) {
        let Some((pane, after)) = self.open.box_lost.take() else {
            return;
        };
        let Some((channel, root)) = self.card_thread(pane) else {
            return;
        };
        let list = self.view.view.as_ref().and_then(|d| d.threads());
        let left = list.is_some_and(|l| {
            let mut items = l.items.iter();
            !items.any(|i| i.channel == channel && i.thread_ts == root)
        });
        if left && self.view.search.is_none() {
            return match after {
                Some(key) => tx.focus_when_shown(key, true),
                None => self.focus_rest(self.pane(Slot::Channel), tx),
            };
        }
        let button = self.working_button(pane);
        tx.focus_when_shown(button.unwrap_or_else(|| card_key(&channel, &root)), true);
    }

    /// The box's card left the list's sight with the focus in it: the text stays, and the focus
    /// goes to a card that is drawn.
    fn card_box_unmounted(&mut self, pane: Pane, tx: &mut Tx) {
        if !self.has_box(pane) || self.in_card_box().is_none() {
            return;
        }
        let Some((channel, root)) = self.card_thread(pane) else {
            return;
        };
        if let Some(e) = self.composers.get_mut(&composer_key(&channel, Some(&root))) {
            e.focused = false;
        }
        self.conv_ui_mut(pane).composer_within = None;
        let shown = &self.conv_ui(pane).shown_cards;
        let own = item_key(&channel, &root);
        let next = self.view.view.as_ref().and_then(|d| d.threads());
        let next = next.and_then(|l| {
            let mut items = l.items.iter();
            items.find(|i| {
                let key = item_key(&i.channel, &i.thread_ts);
                key != own && shown.contains(&key)
            })
        });
        match next {
            Some(i) => tx.focus(card_key(&i.channel, &i.thread_ts), true),
            None => tx.blur(),
        }
    }

    /// The closed line of `item`: the start of the thread's draft, or "Reply...". No box state
    /// is made for it.
    fn draft_shown(&self, id: &str) -> String {
        let view = self.view_state();
        match self.composers.get(id) {
            Some(edit) => edit.text.clone(),
            None => view.drafts.get(id).map_or_else(String::new, |d| {
                edit_from_doc(&Doc::from_draft(d), &view.pill_names)
                    .text
                    .clone()
            }),
        }
    }
}

/// What a card has under its rows: the box, the line that opens it, or the bar that stands in
/// for it. `None` while core does not know whether a reply can be written.
pub(super) fn area(s: &State, item: &ThreadItem, pane: Pane, t: &Theme) -> Option<El> {
    let (channel, root) = (&item.channel, &item.thread_ts);
    let boxed = if s.has_box(pane) {
        let target = item.broadcast_target.as_deref();
        composer::card_box(s, t, pane, (&item.broadcast_label, target))
    } else {
        None
    };
    let (kind, rest) = if item.can_reply {
        ("line", line(s, item, pane, t))
    } else {
        match item.composer_bar.as_ref()? {
            ComposerBar::Pending => return None,
            bar => ("bar", inset(join_bar::card(s, bar, pane, t))),
        }
    };
    let team = s.view_state().team_id.clone();
    let open = boxed.is_some();
    // Both are always there, so the height eases from the line to the box as it opens: the
    // list is virtual and only a size that eases in the layout moves what follows.
    let part = |name: &str, shown: bool, content: Option<El>| {
        let key = format!("card-reply-{name}-{channel}-{root}");
        switcher::fold(key, shown, col().w_full().children(content))
    };
    let rest = switcher::fade_through(format!("card-reply-{kind}-{channel}-{root}"), rest);
    let wrap = col()
        .key(area_key(channel, root))
        .w_full()
        .child(part("rest", !open, Some(rest.w_full())))
        .child(part("open", open, boxed));
    Some(if open {
        let wrap = wrap.on_unmount(move |s: &mut State, tx: &mut Tx| {
            if s.view_state().team_id == team {
                s.card_box_unmounted(pane, tx);
            }
        });
        pending_files::drop_target(s, t, pane, wrap)
    } else {
        wrap
    })
}

fn line(s: &State, item: &ThreadItem, pane: Pane, t: &Theme) -> El {
    let id = composer_key(&item.channel, Some(&item.thread_ts));
    let line = item.reply_line(&s.draft_shown(&id));
    let color = if line.draft {
        t.text_body
    } else {
        t.text_tertiary
    };
    let boxed = row()
        .key(line_key(&item.channel, &item.thread_ts))
        .role("button")
        .label(line.label)
        .w_full()
        .h(COMPOSER_BUTTON + 2.0 * COMPOSER_INPUT_PAD_Y)
        .px(COMPOSER_INSET)
        .center_y()
        .radius(COMPOSER_RADIUS)
        .border(HAIRLINE, t.composer_border)
        .fill(t.composer_fill)
        .child(
            text(line.text)
                .font(TextStyle::new(BODY_FONT, 400.0))
                .color(color)
                .truncate()
                .a11y_hidden(),
        );
    let press = move |s: &mut State, tx: &mut Tx| s.open_card_box(pane, tx);
    inset(
        clickable(boxed, t.hover_pane, Some(press))
            .press_on_return()
            .w_full(),
    )
}

/// `what` with the margins of a reply box.
fn inset(what: El) -> El {
    col()
        .w_full()
        .px(COMPOSER_MARGIN)
        .pt(THREAD_COMPOSER_MARGIN_TOP)
        .pb(COMPOSER_MARGIN)
        .child(what)
}
