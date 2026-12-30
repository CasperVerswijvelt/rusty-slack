//! A card of the Threads view as a [`Pane`] of its own: its thread, what [`State::pane_info`]
//! says of it, and the keyboard over the rows of the list. The message actions are the lists'.

use super::THREADS_SCOPE;
use super::thread_reply::area_key;
use crate::ui::{Pane, PaneInfo, Slot, State};
use rune::{Key, Tx};
use slack_core::clip::card_clip_shown;
use slack_core::shortcuts::MessageAction;
use slack_core::{
    ClipKey, Command, SendState, ThreadItem, ThreadList, ViewData, ViewState, composer_key,
};

/// Rows a page key moves over.
const PAGE: usize = 10;

/// Key of the virtual row of a thread's card.
pub(super) fn item_key(channel: &str, root: &str) -> String {
    format!("thread-item-{channel}-{root}")
}

/// Key of the card itself, the Tab stop.
pub(super) fn card_key(channel: &str, root: &str) -> String {
    format!("thread-card-{channel}-{root}")
}

fn item_in<'a>(cards: &[(String, String)], v: &'a ViewState, id: u32) -> Option<&'a ThreadItem> {
    let (channel, root) = cards.get(id as usize)?;
    let items = &v.view.as_ref()?.threads()?.items;
    items
        .iter()
        .find(|i| i.channel == *channel && i.thread_ts == *root)
}

fn info_of(item: &ThreadItem) -> PaneInfo<'_> {
    PaneInfo {
        channel: &item.channel,
        id: composer_key(&item.channel, Some(&item.thread_ts)),
        thread_ts: Some(&item.thread_ts),
        rows: &item.rows,
        last_own_ts: item.last_own_ts.as_deref(),
        list_key: THREADS_SCOPE.to_string(),
    }
}

/// [`State::slot_info`] for a caller that holds other parts of the state: `cards` is a copy of
/// the list the card slots are numbers into.
pub(in crate::ui) fn info_in<'a>(
    cards: &[(String, String)],
    v: &'a ViewState,
    slot: Slot,
) -> Option<PaneInfo<'a>> {
    match slot {
        Slot::Card(id) => item_in(cards, v, id).map(info_of),
        Slot::Channel | Slot::Thread => crate::ui::pane_info_in(&v.open, slot),
    }
}

/// The rows the arrows go through, top to bottom: (item, ts).
fn rows(list: &ThreadList) -> Vec<(&ThreadItem, &str)> {
    let of = |i| {
        let sent = |m: &&std::sync::Arc<slack_core::MessageRow>| m.send_state == SendState::Sent;
        let item: &ThreadItem = i;
        item.rows
            .iter()
            .filter(sent)
            .map(move |m| (item, m.ts.as_str()))
    };
    list.items.iter().flat_map(of).collect()
}

impl State {
    /// The pane of the card of thread `root` of `channel`.
    pub(in crate::ui) fn card_pane(&self, channel: &str, root: &str) -> Pane {
        let mut cards = self.cards.borrow_mut();
        let known = cards.iter().position(|(c, r)| c == channel && r == root);
        let id = known.unwrap_or_else(|| {
            cards.push((channel.to_string(), root.to_string()));
            cards.len() - 1
        });
        self.pane(Slot::Card(id as u32))
    }

    /// The listed thread of card `id` in the view `v`.
    pub(in crate::ui) fn card_item<'a>(&self, v: &'a ViewState, id: u32) -> Option<&'a ThreadItem> {
        item_in(&self.cards.borrow(), v, id)
    }

    pub(in crate::ui) fn card_info<'a>(&self, v: &'a ViewState, id: u32) -> Option<PaneInfo<'a>> {
        Some(info_of(self.card_item(v, id)?))
    }

    /// Where to scroll for row `ts` of a card, also while its card is not drawn.
    pub(in crate::ui) fn card_target(
        &self,
        channel: &str,
        root: &str,
        ts: &str,
    ) -> (String, String) {
        let row = format!("{}/card-{ts}", item_key(channel, root));
        (THREADS_SCOPE.to_string(), row)
    }

    /// Whether the card of thread `root` with the clip `key` is off the list. `None` while the
    /// list has not said which cards show.
    pub(in crate::ui) fn card_clip_away(
        &self,
        pane: Pane,
        root: &str,
        key: &ClipKey,
    ) -> Option<bool> {
        let view = &self.win_ui(pane.win).view;
        let list = view.view.as_ref().and_then(|d| d.threads());
        let held = list.is_some_and(|l| card_clip_shown(&l.items, root, key));
        if !held || view.search.is_some() || self.new_msg.is_some() || self.pane_full() {
            return Some(true);
        }
        let shown = &self.conv_ui(pane).shown_cards;
        (!shown.is_empty()).then(|| !shown.contains(&item_key(&key.channel, root)))
    }

    /// The list of the Threads view shows the cards `range`. True when the clip bar flips.
    pub(super) fn cards_shown(&mut self, pane: Pane, range: std::ops::Range<usize>) -> bool {
        let view = &self.win_ui(pane.win).view;
        let Some(list) = view.view.as_ref().and_then(|d| d.threads()) else {
            return false;
        };
        let keys = list.items.iter().enumerate();
        let keys = keys.filter(|(i, _)| range.contains(i));
        let keys = keys.map(|(_, i)| item_key(&i.channel, &i.thread_ts));
        self.conv_ui_mut(pane).shown_cards = keys.collect();
        self.check_clip_away()
    }

    /// Gives row `ts` of card `pane` the focus where it is, with no scroll.
    pub(in crate::ui) fn focus_card_row(&mut self, pane: Pane, ts: &str) {
        if !pane.is_card() || self.message_in(pane, ts).is_none() {
            return;
        }
        if let Some(id) = self.pane_info(pane).map(|p| p.id) {
            self.conv_ui_mut(pane).msg_focus = Some((pane, id, ts.to_string()));
        }
    }

    /// The keys that move, on a card's row: over every card. False for any other action.
    pub(in crate::ui) fn card_move(
        &mut self,
        action: MessageAction,
        pane: Pane,
        ts: &str,
        tx: &mut Tx,
    ) -> bool {
        use MessageAction as A;
        let step: fn(usize) -> usize = match action {
            A::Previous => |at| at.saturating_sub(1),
            A::Next => |at| at + 1,
            A::First => |_| 0,
            A::Last => |_| usize::MAX,
            A::PageUp => |at| at.saturating_sub(PAGE),
            A::PageDown => |at| at + PAGE,
            // A card has no days.
            A::PreviousDay | A::NextDay => return true,
            _ => return false,
        };
        let Some(data) = self.view.view.clone() else {
            return true;
        };
        let Some(list) = data.threads() else {
            return true;
        };
        let Some((channel, root)) =
            (self.pane_info(pane)).and_then(|p| Some((p.channel.to_string(), p.thread_ts?.into())))
        else {
            return true;
        };
        let root: String = root;
        let all = rows(list);
        let here =
            |(i, t): &(&ThreadItem, &str)| i.channel == channel && i.thread_ts == root && *t == ts;
        if let Some(at) = all.iter().position(here) {
            self.focus_listed(all[step(at).min(all.len() - 1)], tx);
        }
        true
    }

    fn focus_listed(&mut self, (item, ts): (&ThreadItem, &str), tx: &mut Tx) {
        let pane = self.card_pane(&item.channel, &item.thread_ts);
        // The view draws no message box: one that left with the focus still says it has it.
        self.composers.values_mut().for_each(|c| c.focused = false);
        self.focus_message(pane, ts, tx);
    }

    /// Esc on a card's row: the card has the focus again.
    pub(in crate::ui) fn leave_card_row(&mut self, pane: Pane, tx: &mut Tx) {
        let key = self
            .pane_info(pane)
            .and_then(|p| Some(card_key(p.channel, p.thread_ts?)));
        self.conv_ui_mut(pane).msg_focus = None;
        if let Some(key) = key {
            tx.focus(key, true);
        }
    }

    /// Up, Down, Enter and Esc in the Threads view. False: the focused row's or the card's.
    pub(super) fn threads_view_key(&mut self, key: &Key, data: &ViewData, tx: &mut Tx) -> bool {
        let row = match self.focused(self.pane(Slot::Channel)) {
            // A message beside the list, in the thread pane, keeps its keys.
            Some((pane, _)) if !pane.is_card() => return false,
            row => row.map(|(pane, _)| pane),
        };
        let on_control = tx.focus_visible() && tx.focused().is_some();
        if let Some(pane) = self.in_card_box() {
            // Esc from a control of the box; the other keys are the box's, and so is the Esc
            // that closes its field's suggestions.
            let suggests = self.composer_of(pane).is_some_and(|c| c.focused)
                && self
                    .pane_info(pane)
                    .is_some_and(|p| self.ac_showing().is_some_and(|(id, _)| id == p.id));
            if *key == Key::Escape && !suggests {
                self.leave_card_box(pane, tx);
                return true;
            }
            return false;
        }
        match key {
            // A row's Esc leaves it.
            Key::Escape => row.is_none(),
            Key::Enter => {
                let Some(pane) = row.filter(|_| !on_control) else {
                    return false;
                };
                let thread = (self.pane_info(pane))
                    .and_then(|p| Some((p.channel.to_string(), p.thread_ts?.to_string())));
                if let Some((channel, ts)) = thread {
                    self.command(Command::OpenThreadFromView { channel, ts });
                }
                true
            }
            // From a card, its reply line or an empty part of it, or from nothing: into the
            // rows. Elsewhere the arrows are what has the focus's.
            Key::Up | Key::Down if row.is_none() => {
                let Some(list) = data.threads() else {
                    return false;
                };
                let path = tx.focused_path().map(str::to_string);
                let within = |p: &str, key: &str| p.split('/').any(|s| s == key);
                // A ring outside the list says whose arrows these are.
                let outside = |p: &str| !within(p, THREADS_SCOPE) && tx.focus_visible();
                if path.as_deref().is_some_and(outside) {
                    return false;
                }
                let card = path.as_deref().and_then(|path| {
                    list.items.iter().enumerate().find_map(|(n, i)| {
                        // Below the rows: the reply line and what stands for it.
                        let below = within(path, &area_key(&i.channel, &i.thread_ts));
                        within(path, &item_key(&i.channel, &i.thread_ts)).then_some((n, below))
                    })
                });
                let all = rows(list);
                let first_of = |n: usize| {
                    let item = list.items.get(n)?;
                    all.iter().position(|(i, _)| std::ptr::eq(*i, item))
                };
                let up = *key == Key::Up;
                let to = match card {
                    // The last row above: of the card before, or of this one.
                    Some((n, below)) if up => {
                        first_of(n + usize::from(below)).map(|at| at.saturating_sub(1))
                    }
                    Some((n, below)) => first_of(n + usize::from(below)),
                    None => Some(0),
                };
                let to = match to {
                    // Below the last card: its last row.
                    None if card.is_some() && up => all.len().checked_sub(1),
                    to => to,
                };
                let Some(&to) = to.and_then(|at| all.get(at)).as_ref() else {
                    return false;
                };
                self.focus_listed(*to, tx);
                true
            }
            _ => false,
        }
    }
}
