//! What viewing a conversation marks read ([`OnView`]). Every mark nobody asked for passes
//! [`Model::auto_mark_allowed`], under the lock that marks. "Where I left off" also has the
//! open mark: a second of the opened conversation in sight reads it up to the newest message
//! known at its opening, wherever the list stands. It starts once the rows up to it are loaded.

use crate::display::Display;
use crate::emoji_names::effective_tone;
use crate::model::Model;
use crate::notify_sound::NotifyChoices;
use crate::quick_reactions::OneClick;
use crate::read_state::Wish;
use crate::source::SlackSource;
use crate::sync::{Ctx, VIEWED_DELAY, send_wishes};
use crate::top_slots::TopSlot;
use crate::view::ts_num;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Where a viewed conversation starts, and whether viewing it marks it read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnView {
    /// At the first unread message; read after a second.
    LeftOff,
    /// At the newest message; read once that was in view for a second.
    #[default]
    Newest,
    /// At the newest message; only the user marks it read.
    NewestUnread,
}

/// The settings a workspace's sync follows, beside how labels are written ([`Display`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    pub on_view: OnView,
    pub one_click: OneClick,
    /// The skin tone chosen here (1 is none); `None` is the account's.
    pub skin_tone: Option<u8>,
    pub notifications: NotifyChoices,
    /// Items the sidebar's top group leaves out.
    pub hidden_top: Vec<TopSlot>,
    /// Nobody typing shows.
    pub hide_typing: bool,
}

/// The settings a core starts with ([`crate::Settings::prefs`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prefs {
    pub display: Display,
    pub choices: Choices,
    /// No message box of this workspace is on screen yet (a start in the background, or another
    /// workspace is the active one): none shows until [`crate::FilesCommand::WindowOpened`].
    pub no_window: bool,
}

impl From<Display> for Prefs {
    fn from(display: Display) -> Self {
        Prefs {
            display,
            ..Prefs::default()
        }
    }
}

/// The mark an opened conversation waits for ([`OnView::LeftOff`]).
pub(crate) struct OpenMark {
    channel: String,
    /// The newest message known at the opening: it never reads further.
    ts: String,
    /// The mentions up to it.
    mentions: u32,
    /// The rows reach `ts`, or the latest page is in. Until then no second runs.
    shown: bool,
}

impl Model {
    /// The skin tone new emoji take.
    pub(crate) fn tone(&self) -> Option<u8> {
        effective_tone(self.choices.skin_tone, self.skin_tone)
    }

    /// Whether `channel` may be marked read without the user asking.
    pub(crate) fn auto_mark_allowed(&self, channel: &str) -> bool {
        self.choices.on_view != OnView::NewestUnread && !self.auto_read_held(channel)
    }

    /// [`crate::Command::SetChoices`]: ends the waiting marks a new choice of what viewing
    /// does refuses. A mark already queued stays. Returns whether what shows changed.
    pub(crate) fn set_choices(&mut self, choices: Choices) -> bool {
        if self.choices == choices {
            return false;
        }
        let shows = (&self.choices.one_click, self.choices.skin_tone)
            != (&choices.one_click, choices.skin_tone)
            || self.choices.hidden_top != choices.hidden_top
            || self.choices.hide_typing != choices.hide_typing;
        let same_view = self.choices.on_view == choices.on_view;
        self.choices = choices;
        if same_view {
            return shows;
        }
        let on_view = self.choices.on_view;
        // The app reports again under the new choice: the mark waits anew.
        self.choices_gen += 1;
        for c in self.conversations_mut() {
            c.pending_mark = None;
            if on_view != OnView::LeftOff {
                c.open_mark = None;
            }
            if on_view == OnView::NewestUnread {
                c.viewed = None;
            }
        }
        shows
    }

    /// No automatic mark waits for `channel` any more.
    pub(crate) fn drop_mark(&mut self, channel: &str) {
        self.reads.owed.remove(channel);
        for c in self.conversations_mut() {
            c.pending_mark.take_if(|p| p.0 == channel);
            c.open_mark.take_if(|o| o.channel == channel);
        }
    }

    /// The conversation just opened as a click opens it: its open mark waits. Returns the
    /// timer to start.
    pub(crate) fn wait_open_mark(&mut self) -> Option<u64> {
        if self.choices.on_view != OnView::LeftOff {
            return None;
        }
        let channel = self.open.selected.clone()?;
        let ts = self.read_target(&channel, None)?;
        let mentions = self.convs.iter().find(|c| c.id == channel)?.mentions;
        // Cached rows that end before it: the page with the rest may not come.
        let newest = self.open.messages.last().map(|m| ts_num(&m.ts));
        let shown = newest.is_some_and(|n| n >= ts_num(&ts));
        self.open.open_mark = Some(OpenMark {
            channel,
            ts,
            mentions,
            shown,
        });
        self.time_open_mark()
    }

    /// The open conversation's latest page is among the rows (`loaded`), or did not come: then
    /// opening reads nothing. Returns the timer to start.
    pub(crate) fn open_mark_page(&mut self, loaded: bool) -> Option<u64> {
        if !loaded {
            self.open.open_mark = None;
        }
        let rows = !self.open.messages.is_empty();
        let mark = self.open.open_mark.as_mut().filter(|o| rows && !o.shown)?;
        mark.shown = true;
        self.time_open_mark()
    }

    /// [`crate::Command::ConversationSeen`]. Returns the timer to start: the whole second
    /// again when it comes back in sight, also when its window comes to the front
    /// ([`Model::time_open_mark`]).
    pub(crate) fn set_seen(&mut self, channel: Option<String>) -> Option<u64> {
        if self.open.seen == channel {
            return None;
        }
        self.open.seen = channel;
        self.time_open_mark()
    }

    /// What the window in front, about to leave, showed read here before its mark went out: the
    /// conversation and its newest message. Not after a lost link, when some may be missed.
    pub(crate) fn read_unmarked(&self) -> Option<(String, String)> {
        let (channel, _) = self.open.viewed.as_ref()?;
        let ts = &self.open.messages.last()?.ts;
        let conv = self.convs.iter().find(|c| c.id == *channel)?;
        let read = !conv.unread && conv.mentions == 0;
        let whole = self.open.gap.is_none() && self.open.missed.is_none();
        (read
            && whole
            && self.in_sight(channel)
            && self.shows_latest(channel)
            && self.auto_mark_allowed(channel)
            && self.needs_mark(channel, ts))
        .then(|| (channel.clone(), ts.clone()))
    }

    /// The app reported `ts` of the open `channel` in view. When the sidebar already shows it
    /// read, Slack is owed the mark, wherever the user is once its second is over.
    pub(crate) fn owe_mark(&mut self, channel: &str, ts: &str) {
        let conv = self.convs.iter().find(|c| c.id == channel);
        if !conv.is_some_and(|c| !c.unread && c.mentions == 0) {
            return;
        }
        // After a lost link some before `ts` may be missed.
        if self.open.gap.is_none() && self.open.missed.is_none() {
            self.reads.owed.insert(channel.to_string(), ts.to_string());
        }
    }

    /// The second of the report of `ts` is over and its window no longer waits: marks up to it
    /// when still owed. What came since stays unread. Returns whether the drain must start;
    /// `None`: nothing to mark.
    pub(crate) fn pay_mark(&mut self, channel: &str, ts: &str) -> Option<bool> {
        if self.reads.owed.get(channel)? != ts {
            return None;
        }
        self.reads.owed.remove(channel);
        let c = self.convs.iter().find(|c| c.id == channel)?;
        let (unread, mentions) = (c.unread, c.mentions);
        let cursor = c.last_read.as_deref().map(ts_num);
        // At `ts` or past it: marked already.
        if cursor >= Some(ts_num(ts)) || !self.auto_mark_allowed(channel) {
            return None;
        }
        self.auto_marking(channel, ts);
        self.mark(channel, ts)?;
        let c = self.convs.iter_mut().find(|c| c.id == channel)?;
        (c.unread, c.mentions) = (unread, mentions);
        Some(self.wish(channel, Wish::Read))
    }

    /// [`Model::pay_mark`] for all that is owed, before its second is over (the app quits).
    /// Returns whether the drain must start.
    pub(crate) fn pay_all_marks(&mut self) -> bool {
        let mut start = false;
        for (channel, ts) in self.reads.owed.clone() {
            start |= self.pay_mark(&channel, &ts) == Some(true);
        }
        start
    }

    /// The window of the open conversation is no longer the one in front: no mark waits out its
    /// second, and missed messages count as not seen. Returns whether there were any.
    pub(crate) fn leave_front(&mut self) -> bool {
        self.open.pending_mark = None;
        self.open.open_timer = self.seqs.next();
        self.start_missed()
    }

    /// The messages of `channel` show in this window, and it is the one in front.
    pub(crate) fn in_sight(&self, channel: &str) -> bool {
        self.in_front(&self.open) && self.shown_conversation() == Some(channel)
    }

    /// Ends the running timer; a new one when the open mark's rows are in sight.
    pub(crate) fn time_open_mark(&mut self) -> Option<u64> {
        self.open.open_timer = self.seqs.next();
        let mark = self.open.open_mark.as_ref().filter(|o| o.shown)?;
        let seen = self.open.seen.as_ref() == Some(&mark.channel);
        (seen && self.in_front(&self.open)).then_some(self.open.open_timer)
    }

    /// The second is over: marks read up to the open mark's target. What came after it stays
    /// unread. Returns whether the drain must start; `None`: nothing changed.
    fn open_mark_due(&mut self, timer: u64) -> Option<bool> {
        if self.open.open_timer != timer {
            return None;
        }
        let OpenMark {
            channel,
            ts,
            mentions,
            ..
        } = self.open.open_mark.take()?;
        if !self.auto_mark_allowed(&channel)
            || !self.in_sight(&channel)
            || !self.needs_mark(&channel, &ts)
        {
            return None;
        }
        let c = self.convs.iter().find(|c| c.id == channel)?;
        let newer = self.newer_unread(&channel, &ts);
        let to = ts_num(&ts);
        // Read this far on another device, or further.
        if let Some(r) = c.last_read.as_deref().map(ts_num)
            && (r > to || r == to && newer)
        {
            return None;
        }
        let left = c.mentions.saturating_sub(mentions);
        self.auto_marking(&channel, &ts);
        self.mark(&channel, &ts);
        if newer && let Some(c) = self.convs.iter_mut().find(|c| c.id == channel) {
            (c.unread, c.mentions) = (true, left);
        }
        Some(self.wish(&channel, Wish::Read))
    }

    /// Whether someone else's message after `ts` is known in the open `channel`.
    fn newer_unread(&self, channel: &str, ts: &str) -> bool {
        let me = self.self_id.as_deref();
        let after = |t: &str| ts_num(t) > ts_num(ts);
        let latest = self.convs.iter().find(|c| c.id == channel);
        let latest = latest.and_then(|c| c.latest_ts.as_deref());
        let mut rows = self.open.messages.iter().rev().take_while(|m| after(&m.ts));
        let own = |t: &str| {
            let mut rows = self.open.messages.iter().rev();
            me.is_some() && rows.any(|m| m.ts == t && m.user.as_deref() == me)
        };
        rows.any(|m| me.is_none() || m.user.as_deref() != me)
            || latest.is_some_and(|l| after(l) && !own(l))
    }
}

/// Starts the second of an open mark ([`Model::wait_open_mark`], [`Model::set_seen`]).
pub(crate) fn start_timer<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, timer: Option<u64>) {
    let Some(timer) = timer else {
        return;
    };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        tokio::time::sleep(VIEWED_DELAY).await;
        let start = ctx.model.lock().unwrap().open_mark_due(timer);
        if let Some(start) = start {
            ctx.publish();
            send_wishes(&ctx, start);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A change of an emoji choice publishes, and leaves the waiting marks alone.
    #[test]
    fn an_emoji_choice_keeps_the_waiting_mark() {
        let mut m = Model {
            open: crate::model::OpenConv {
                pending_mark: Some(("C1".into(), "1.000000".into())),
                ..Default::default()
            },
            ..Default::default()
        };
        let tone = Choices {
            skin_tone: Some(3),
            ..Choices::default()
        };
        assert!(m.set_choices(tone.clone()), "the view changed");
        assert_eq!((m.choices_gen, m.open.pending_mark.is_some()), (0, true));
        assert!(!m.set_choices(tone));
    }

    /// Who is typing leaves the view while the line is off, and comes back.
    #[test]
    fn typing_shows_only_while_on() {
        let mut m = Model::default();
        m.typing.push(crate::typing::Typing {
            channel: "C1".into(),
            thread_ts: None,
            user: "U1".into(),
            until: tokio::time::Instant::now() + crate::typing::TYPING_SHOWN,
        });
        let line = |m: &mut Model| m.view(chrono_tz::Tz::UTC).typing_line("C1", None);
        assert!(line(&mut m).is_some());
        let saved = crate::Settings {
            show_typing: false,
            ..Default::default()
        };
        let off = Choices {
            hide_typing: saved.choices().hide_typing,
            ..Choices::default()
        };
        assert!(m.set_choices(off), "the view changed");
        assert_eq!(line(&mut m), None);
        assert!(m.set_choices(Choices::default()), "and back");
        assert!(line(&mut m).is_some());
    }
}
